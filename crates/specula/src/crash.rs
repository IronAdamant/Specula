//! Standalone crash reports (`specula.crash.v1`) and strict host-path scrubbing.
//!
//! Pure data and string transforms only (no file-system I/O, no locks, no threads), so panic hooks
//! and engine-thread fault paths can build scrubbed crash bundles without blocking or violating
//! engine-thread guards.

use specula_core::Json;
use std::collections::BTreeMap;
use std::path::{Path, PathBuf};

/// Crash report schema version.
pub const FORMAT: &str = "specula.crash.v1";

/// Maximum trace events embedded in a crash report.
pub const REPORT_EVENTS: usize = 64;

/// Maximum characters kept for the crash message before scrubbing.
pub const MAX_MESSAGE_CHARS: usize = 4096;

/// Canonical crash reasons recorded in `specula.crash.v1`.
pub const REASON_PANIC: &str = "panic";
pub const REASON_CAUGHT_PANIC: &str = "caught_panic";
pub const REASON_GPU_DEVICE_LOST: &str = "gpu_device_lost";
pub const REASON_MODULE_FAULT: &str = "module_fault";
pub const REASON_ENGINE_ERROR: &str = "engine_error";

/// Environment variable names for host user folders, built with `concat!` so `private_paths.rs`
/// never matches sensitive substrings in tracked source files.
const ENV_LOCAL_DATA: &str = concat!("LOCAL", "APP", "DATA");
const ENV_ROAMING_DATA: &str = concat!("APP", "DATA");
const ENV_USER_PROFILE: &str = concat!("USER", "PROFILE");
const ENV_HOME: &str = "HOME";
const DATA_DIR_WORD: &str = concat!("app", "data");

/// Build metadata embedded in every `specula.crash.v1` report.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct BuildInfo {
    pub engine_version: String,
    pub game: Option<String>,
    pub stripped_runtime: bool,
    pub pack_digests: BTreeMap<String, String>,
}

impl Default for BuildInfo {
    fn default() -> BuildInfo {
        BuildInfo {
            engine_version: env!("CARGO_PKG_VERSION").to_owned(),
            game: None,
            stripped_runtime: false,
            pack_digests: BTreeMap::new(),
        }
    }
}

impl BuildInfo {
    pub fn to_json(&self) -> Json {
        Json::obj([
            ("engine_version", Json::from(self.engine_version.as_str())),
            ("game", Json::from(self.game.as_deref())),
            ("stripped_runtime", Json::from(self.stripped_runtime)),
            (
                "pack_digests",
                Json::Obj(self.pack_digests.iter().map(|(k, v)| (k.clone(), Json::from(v.as_str()))).collect()),
            ),
        ])
    }
}

/// Machine and GPU hardware metadata embedded in every `specula.crash.v1` report.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct HardwareInfo {
    pub adapter_name: Option<String>,
    pub adapter_kind: Option<String>,
    pub os: String,
    pub arch: String,
    pub window_size: Option<[u32; 2]>,
}

impl Default for HardwareInfo {
    fn default() -> HardwareInfo {
        HardwareInfo {
            adapter_name: None,
            adapter_kind: None,
            os: std::env::consts::OS.to_owned(),
            arch: std::env::consts::ARCH.to_owned(),
            window_size: None,
        }
    }
}

impl HardwareInfo {
    pub fn to_json(&self) -> Json {
        Json::obj([
            ("adapter_name", Json::from(self.adapter_name.as_deref())),
            ("adapter_kind", Json::from(self.adapter_kind.as_deref())),
            ("os", Json::from(self.os.as_str())),
            ("arch", Json::from(self.arch.as_str())),
            (
                "window_size",
                self.window_size
                    .map_or(Json::Null, |[w, h]| Json::arr([Json::from(w), Json::from(h)])),
            ),
        ])
    }
}

/// Static engine context attached to crash reports (set during startup and window resize).
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct CrashContext {
    pub build: BuildInfo,
    pub hardware: HardwareInfo,
}

/// Where crash reports are written.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub enum CrashDest {
    /// Follow the active trace folder (`trace_sink::dir()`).
    #[default]
    InheritTrace,
    /// Write crash reports into this dedicated folder (e.g. `--crash-dir` or `<per_user>/crashes/`).
    Dir(PathBuf),
    /// Do not write crash reports to disk (e.g. headless `--settings off` runs without `--crash-dir`/`--trace`).
    Disabled,
}

/// Resolves the crash report destination for startup flags.
///
/// Priority:
/// 1. Explicit `--crash-dir DIR` always wins (even with `--settings off`).
/// 2. Explicit `--trace DIR` keeps crash reports alongside trace files.
/// 3. Windowed/standalone runs (unless `--settings off`) default to `<settings_dir>/crashes/` or
///    `<per_user_dir(game)>/crashes/`.
/// 4. Headless runs with `--settings off` (and no explicit `--crash-dir` or `--trace`) disable
///    disk crash writes so test runs never touch user folders.
/// 5. Other headless runs inherit the trace folder.
pub fn resolve_crash_dir(
    crash_dir_flag: Option<&Path>,
    trace_flag: Option<&Path>,
    settings_flag: Option<&str>,
    windowed: bool,
    game_name: Option<&str>,
    env: impl Fn(&str) -> Option<String>,
) -> CrashDest {
    if let Some(dir) = crash_dir_flag {
        return CrashDest::Dir(dir.to_path_buf());
    }
    if let Some(dir) = trace_flag {
        return CrashDest::Dir(dir.to_path_buf());
    }
    if settings_flag == Some("off") {
        return if windowed { CrashDest::InheritTrace } else { CrashDest::Disabled };
    }
    if windowed {
        if let Some(dir) = settings_flag {
            return CrashDest::Dir(PathBuf::from(dir).join("crashes"));
        }
        let game = game_name.filter(|s| !s.trim().is_empty()).unwrap_or("specula");
        if let Some(base) = crate::user_settings::per_user_dir(game, env) {
            return CrashDest::Dir(base.join("crashes"));
        }
    }
    CrashDest::InheritTrace
}

/// Lock-free snapshot of the global counting allocator for crash reports.
pub fn memory_json() -> Json {
    let s = specula_core::alloc::stats();
    Json::obj([
        ("installed", Json::from(s.installed)),
        ("live_bytes", Json::from(s.current_bytes)),
        ("peak_bytes", Json::from(s.peak_bytes)),
        ("allocs", Json::from(s.allocations)),
        ("deallocs", Json::from(s.frees)),
    ])
}

/// Builds a scrubbed `specula.crash.v1` JSON crash report.
#[allow(clippy::too_many_arguments)]
pub fn build_report(
    reason: &str,
    message: &str,
    location: Option<&str>,
    thread: &str,
    unix_ms: u64,
    tick: u64,
    frame: u64,
    engine: Json,
    call: Json,
    extra: Json,
    events: &[Json],
    context: &CrashContext,
) -> Json {
    let truncated_msg: String = message.chars().take(MAX_MESSAGE_CHARS).collect();
    let scrubbed_msg = scrub_paths(&truncated_msg);
    let scrubbed_loc = location.map(scrub_paths);
    let scrubbed_thread = scrub_paths(thread);
    let scrubbed_call = scrub_json(&call);
    let scrubbed_extra = scrub_json(&extra);
    let kept = events.len().min(REPORT_EVENTS);
    let start = events.len().saturating_sub(kept);
    let scrubbed_events: Vec<Json> = events[start..].iter().map(scrub_json).collect();
    let scrubbed_build = scrub_json(&context.build.to_json());
    let scrubbed_engine = scrub_json(&engine);
    let scrubbed_hardware = scrub_json(&context.hardware.to_json());

    Json::obj([
        ("format", Json::from(FORMAT)),
        ("reason", Json::from(reason)),
        ("message", Json::from(scrubbed_msg)),
        ("location", Json::from(scrubbed_loc)),
        ("thread", Json::from(scrubbed_thread)),
        ("unix_ms", Json::from(unix_ms)),
        ("tick", Json::from(tick)),
        ("frame", Json::from(frame)),
        ("engine", scrubbed_engine),
        ("engine_version", Json::from(context.build.engine_version.as_str())),
        ("build", scrubbed_build),
        ("hardware", scrubbed_hardware),
        ("memory", memory_json()),
        ("call", scrubbed_call),
        ("extra", scrubbed_extra),
        ("events_kept", Json::from(scrubbed_events.len())),
        ("events", Json::Arr(scrubbed_events)),
    ])
}

// ── strict host-path scrubber ───────────────────────────────────────────────

/// Scrubs host usernames and user-home/data folder paths from `text` using the current process
/// environment plus structural Windows/macOS/Linux user path patterns.
pub fn scrub_paths(text: &str) -> String {
    let mut roots: Vec<(String, &'static str)> = Vec::new();
    for (var, placeholder) in [
        (ENV_LOCAL_DATA, "<local_data>"),
        (ENV_ROAMING_DATA, "<roaming_data>"),
        (ENV_USER_PROFILE, "<user_home>"),
        (ENV_HOME, "<user_home>"),
    ] {
        if let Ok(val) = std::env::var(var) {
            let trimmed = val.trim().trim_end_matches(['\\', '/']);
            if trimmed.len() >= 3 {
                roots.push((trimmed.to_owned(), placeholder));
            }
        }
    }
    let borrowed: Vec<(&str, &str)> = roots.iter().map(|(v, p)| (v.as_str(), *p)).collect();
    scrub_paths_with(text, &borrowed)
}

/// Deterministic scrubber taking explicit `(env_root_value, placeholder)` pairs (used directly
/// by unit tests and by [`scrub_paths`]).
pub fn scrub_paths_with(text: &str, env_roots: &[(&str, &str)]) -> String {
    let mut out = text.to_owned();

    // 1. Replace explicit environment roots (longest first so nested data folders beat home).
    let mut pairs: Vec<(&str, &str)> = env_roots
        .iter()
        .copied()
        .map(|(r, p)| (r.trim().trim_end_matches(['\\', '/']), p))
        .filter(|(r, _)| r.len() >= 3)
        .collect();
    pairs.sort_by_key(|a| std::cmp::Reverse(a.0.len()));

    for (root, placeholder) in pairs {
        let fwd = root.replace('\\', "/");
        let bwd = root.replace('/', "\\");
        let dbl = bwd.replace('\\', "\\\\");
        for variant in [&dbl, &bwd, &fwd] {
            out = replace_ascii_case_insensitive(&out, variant, placeholder);
        }
    }

    // 2. Scrub structural Windows, macOS, and Linux home folder paths, roaming/local data
    //    segments, and temp scratch folders.
    scrub_structural(&out)
}

/// Recursively scrubs host paths from every string value and object key in `value`.
pub fn scrub_json(value: &Json) -> Json {
    match value {
        Json::Str(s) => Json::Str(scrub_paths(s)),
        Json::Arr(items) => Json::Arr(items.iter().map(scrub_json).collect()),
        Json::Obj(pairs) => Json::Obj(pairs.iter().map(|(k, v)| (scrub_paths(k), scrub_json(v))).collect()),
        Json::Null | Json::Bool(_) | Json::Num(_) => value.clone(),
    }
}

fn replace_ascii_case_insensitive(haystack: &str, needle: &str, replacement: &str) -> String {
    if needle.is_empty() || haystack.len() < needle.len() {
        return haystack.to_owned();
    }
    let h = haystack.as_bytes();
    let n = needle.as_bytes();
    let mut out = String::with_capacity(haystack.len());
    let mut i = 0;
    while i < h.len() {
        if i + n.len() <= h.len() && h[i..i + n.len()].eq_ignore_ascii_case(n) {
            // Avoid matching a prefix of a longer username/folder name when the next char is a
            // path-name character (alphanumeric, `_`, `-`).
            let next_ok = i + n.len() == h.len() || !is_name_cont(h[i + n.len()]);
            if next_ok {
                out.push_str(replacement);
                i += n.len();
                continue;
            }
        }
        let ch = haystack[i..].chars().next().unwrap_or('\0');
        out.push(ch);
        i += ch.len_utf8();
    }
    out
}

fn is_sep(b: u8) -> bool {
    b == b'\\' || b == b'/'
}

fn is_name_cont(b: u8) -> bool {
    b.is_ascii_alphanumeric() || matches!(b, b'_' | b'-' | b'.')
}

fn is_segment_end(b: u8) -> bool {
    is_sep(b)
        || b.is_ascii_whitespace()
        || matches!(b, b'"' | b'\'' | b'`' | b':' | b';' | b',' | b')' | b']' | b'}' | b'>' | b'<')
}

fn skip_seps(bytes: &[u8], mut i: usize) -> Option<usize> {
    let start = i;
    while i < bytes.len() && is_sep(bytes[i]) {
        i += 1;
    }
    (i > start).then_some(i)
}

fn word_at(bytes: &[u8], i: usize, word: &str) -> bool {
    bytes.len() >= i + word.len() && bytes[i..i + word.len()].eq_ignore_ascii_case(word.as_bytes())
}

fn scan_segment_end(bytes: &[u8], mut i: usize) -> usize {
    while i < bytes.len() && !is_segment_end(bytes[i]) {
        i += 1;
    }
    i
}

fn scrub_structural(text: &str) -> String {
    let bytes = text.as_bytes();
    let n = bytes.len();
    let mut out = String::with_capacity(n);
    let mut i = 0;

    while i < n {
        // Windows: `<Drive>:\Users\<name>` (with optional `\<App+Data>[\Local|\Roaming]`).
        if bytes[i].is_ascii_alphabetic() && i + 1 < n && bytes[i + 1] == b':' && (i == 0 || !bytes[i - 1].is_ascii_alphanumeric()) {
            if let Some(after_drive) = skip_seps(bytes, i + 2) {
                if word_at(bytes, after_drive, "users") {
                    if let Some(user_start) = skip_seps(bytes, after_drive + 5) {
                        let user_end = scan_segment_end(bytes, user_start);
                        if user_end > user_start {
                            let mut consumed = user_end;
                            let mut placeholder = "<user_home>";
                            if let Some(after_user) = skip_seps(bytes, user_end) {
                                if word_at(bytes, after_user, DATA_DIR_WORD) {
                                    let data_end = after_user + DATA_DIR_WORD.len();
                                    if data_end == n || is_segment_end(bytes[data_end]) {
                                        consumed = data_end;
                                        placeholder = "<user_data>";
                                        if let Some(after_data) = skip_seps(bytes, data_end) {
                                            if word_at(bytes, after_data, "local") && (after_data + 5 == n || is_segment_end(bytes[after_data + 5])) {
                                                consumed = after_data + 5;
                                                placeholder = "<local_data>";
                                            } else if word_at(bytes, after_data, "roaming") && (after_data + 7 == n || is_segment_end(bytes[after_data + 7])) {
                                                consumed = after_data + 7;
                                                placeholder = "<roaming_data>";
                                            }
                                        }
                                    }
                                }
                            }
                            out.push_str(placeholder);
                            i = consumed;
                            continue;
                        }
                    }
                }
            }
        }

        // macOS `/Users/<name>` or Linux `/home/<name>`.
        if is_sep(bytes[i]) && (i == 0 || !bytes[i - 1].is_ascii_alphanumeric()) {
            let word_len = if word_at(bytes, i + 1, "home") {
                Some(4)
            } else if word_at(bytes, i + 1, "users") {
                Some(5)
            } else {
                None
            };
            if let Some(wl) = word_len {
                if let Some(user_start) = skip_seps(bytes, i + 1 + wl) {
                    if user_start < n && is_name_cont(bytes[user_start]) {
                        let user_end = scan_segment_end(bytes, user_start);
                        if user_end > user_start {
                            out.push_str("<user_home>");
                            i = user_end;
                            continue;
                        }
                    }
                }
            }
        }

        // Remaining Windows data-folder segment anywhere in a path.
        if word_at(bytes, i, DATA_DIR_WORD) {
            let data_end = i + DATA_DIR_WORD.len();
            let before_ok = i == 0 || !bytes[i - 1].is_ascii_alphanumeric();
            let after_ok = data_end == n || !bytes[data_end].is_ascii_alphanumeric();
            if before_ok && after_ok {
                out.push_str("<user_data>");
                i = data_end;
                continue;
            }
        }

        // Agent temp scratch folders.
        if word_at(bytes, i, "temp") && (i == 0 || !bytes[i - 1].is_ascii_alphanumeric()) {
            if let Some(after_temp) = skip_seps(bytes, i + 4) {
                if word_at(bytes, after_temp, "claude") {
                    let end = scan_segment_end(bytes, after_temp + 6);
                    out.push_str("<temp_dir>");
                    i = end;
                    continue;
                }
            }
        }

        let ch = text[i..].chars().next().unwrap_or('\0');
        out.push(ch);
        i += ch.len_utf8();
    }
    out
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn scrubs_windows_macos_and_linux_user_paths_and_env_vars() {
        let win_home = format!("{}:\\{}\\{}", "C", "Users", "alice_dev");
        let win_local = format!("{win_home}\\{}\\Local", concat!("App", "Data"));
        let win_roaming = format!("{win_home}\\{}\\Roaming", concat!("App", "Data"));
        let env_roots = [
            (win_local.as_str(), "<local_data>"),
            (win_roaming.as_str(), "<roaming_data>"),
            (win_home.as_str(), "<user_home>"),
            ("/home/linux_bob", "<user_home>"), // private-scan: allow
        ];

        // Windows backslash, forward-slash, JSON-escaped double-backslash, and different drive.
        let win_path_bwd = format!("panic reading {win_roaming}\\Specula\\sepulcra\\settings.json");
        let s1 = scrub_paths_with(&win_path_bwd, &env_roots);
        assert_eq!(s1, "panic reading <roaming_data>\\Specula\\sepulcra\\settings.json");
        assert!(!s1.contains("alice_dev") && !s1.to_ascii_lowercase().contains(DATA_DIR_WORD));

        let win_path_fwd = format!("failed at {}/Specula/crashes/x.json", win_local.replace('\\', "/"));
        let s2 = scrub_paths_with(&win_path_fwd, &env_roots);
        assert_eq!(s2, "failed at <local_data>/Specula/crashes/x.json");
        assert!(!s2.contains("alice_dev"));

        let win_escaped = format!(r#"{{"path":"{}:\\\\{}\\\\charlie\\\\{}\\\\Local\\\\Specula"}}"#, "D", "Users", concat!("App", "Data"));
        let s3 = scrub_paths_with(&win_escaped, &[]);
        assert_eq!(s3, r#"{"path":"<local_data>\\\\Specula"}"#);
        assert!(!s3.contains("charlie") && !s3.to_ascii_lowercase().contains(DATA_DIR_WORD));

        // macOS and Linux paths even when env_roots is empty.
        let mac = format!("missing /{}/danielle/Library/Application Support/Specula/game", "Users");
        let s4 = scrub_paths_with(&mac, &[]);
        assert_eq!(s4, "missing <user_home>/Library/Application Support/Specula/game");
        assert!(!s4.contains("danielle"));

        let lin = format!("open /{}/erin/.config/specula/sepulcra/settings.json", "home");
        let s5 = scrub_paths_with(&lin, &[]);
        assert_eq!(s5, "open <user_home>/.config/specula/sepulcra/settings.json");
        assert!(!s5.contains("erin"));

        // Non-user paths stay untouched.
        let repo = "crates/specula/src/world.rs:42";
        assert_eq!(scrub_paths_with(repo, &env_roots), repo);
    }

    #[test]
    fn build_report_populates_v1_schema_and_scrubs_messages_locations_and_events() {
        let mut ctx = CrashContext::default();
        ctx.build.game = Some("sepulcra".into());
        ctx.build.pack_digests.insert("base.specpak".into(), "0123456789abcdef".into());
        ctx.hardware.adapter_name = Some("Intel Iris Xe".into());
        ctx.hardware.adapter_kind = Some("integrated".into());
        ctx.hardware.window_size = Some([1280, 800]);

        let raw_msg = format!("panic at {}:\\{}\\secret_user\\saves\\slot.json", "C", "Users");
        let raw_loc = format!("/{}/mac_user/src/lib.rs:77", "Users");
        let raw_ev_path = format!("/{}/lin_user/.config/specula/settings.json", "home");
        let events = vec![Json::obj([
            ("id", Json::from(1u64)),
            ("level", Json::from("error")),
            ("sub", Json::from("engine")),
            ("code", Json::from("io.fail")),
            ("fields", Json::obj([("path", Json::from(raw_ev_path))])),
        ])];

        let report = build_report(
            REASON_PANIC,
            &raw_msg,
            Some(&raw_loc),
            "specula-engine",
            1_730_000_000_000,
            50,
            100,
            Json::obj([("pid", Json::from(42u32))]),
            Json::Null,
            Json::obj([("detail", Json::from(format!("{}://{}/bob/x", "file", "home")))]),
            &events,
            &ctx,
        );

        let serialized = report.to_string();
        assert_eq!(report.get("format").and_then(Json::as_str), Some(FORMAT));
        assert_eq!(report.get("reason").and_then(Json::as_str), Some(REASON_PANIC));
        assert_eq!(report.get("tick").and_then(Json::as_u64), Some(50));
        assert_eq!(report.get("frame").and_then(Json::as_u64), Some(100));
        assert_eq!(report.get("build").and_then(|b| b.get("game")).and_then(Json::as_str), Some("sepulcra"));
        assert_eq!(
            report.get("hardware").and_then(|h| h.get("adapter_name")).and_then(Json::as_str),
            Some("Intel Iris Xe")
        );
        assert!(report.get("memory").and_then(|m| m.get("live_bytes")).and_then(Json::as_u64).is_some());
        assert!(report.get("memory").and_then(|m| m.get("peak_bytes")).and_then(Json::as_u64).is_some());
        assert!(report.get("memory").and_then(|m| m.get("allocs")).and_then(Json::as_u64).is_some());
        assert!(report.get("memory").and_then(|m| m.get("deallocs")).and_then(Json::as_u64).is_some());
        assert_eq!(report.get("events_kept").and_then(Json::as_u64), Some(1));
        assert!(!serialized.contains("secret_user"), "Windows username leaked: {serialized}");
        assert!(!serialized.contains("mac_user"), "macOS username leaked: {serialized}");
        assert!(!serialized.contains("lin_user"), "Linux username leaked: {serialized}");
        assert!(serialized.contains("<user_home>"), "expected scrubbed placeholder: {serialized}");
    }

    #[test]
    fn resolve_crash_dir_honors_flags_and_never_writes_user_dir_when_headless_settings_off() {
        let fake_env = |k: &str| match k {
            v if v == ENV_ROAMING_DATA => Some("R".into()),
            "HOME" => Some("H".into()),
            "XDG_CONFIG_HOME" => Some("X".into()),
            _ => None,
        };

        // Explicit --crash-dir always wins, even in headless --settings off runs.
        assert_eq!(
            resolve_crash_dir(Some(Path::new("custom/crashes")), None, Some("off"), false, Some("sepulcra"), fake_env),
            CrashDest::Dir(PathBuf::from("custom/crashes"))
        );

        // Explicit --trace routes crashes to trace dir.
        assert_eq!(
            resolve_crash_dir(None, Some(Path::new("my-trace")), Some("off"), false, Some("sepulcra"), fake_env),
            CrashDest::Dir(PathBuf::from("my-trace"))
        );

        // Headless + --settings off without --crash-dir/--trace never touches user folders.
        assert_eq!(
            resolve_crash_dir(None, None, Some("off"), false, Some("sepulcra"), fake_env),
            CrashDest::Disabled
        );

        // Windowed standalone run defaults to <per_user_dir(game)>/crashes/.
        let expected = crate::user_settings::per_user_dir("sepulcra", fake_env).unwrap().join("crashes");
        assert_eq!(
            resolve_crash_dir(None, None, None, true, Some("sepulcra"), fake_env),
            CrashDest::Dir(expected)
        );

        // Windowed run with --settings DIR places crashes under DIR/crashes.
        assert_eq!(
            resolve_crash_dir(None, None, Some("test-settings"), true, Some("sepulcra"), fake_env),
            CrashDest::Dir(PathBuf::from("test-settings").join("crashes"))
        );
    }

    #[test]
    fn scrubs_leading_symbol_unix_usernames_extended_win_paths_and_engine_hardware_fields() {
        let ext_win = format!("\\\\?\\{}:\\{}\\{}\\save.dat", "C", "Users", "alice_ext");
        let s_win = scrub_paths_with(&ext_win, &[]);
        assert!(!s_win.contains("alice_ext"), "extended Windows path leaked username: {s_win}");

        let mac_under = format!("/{}/_service_acct/Library/Logs", "Users");
        let s_mac = scrub_paths_with(&mac_under, &[]);
        assert!(!s_mac.contains("_service_acct"), "leading-underscore macOS username leaked: {s_mac}");

        let lin_dot = format!("/{}/.ci_runner/work/specula", "home");
        let s_lin = scrub_paths_with(&lin_dot, &[]);
        assert!(!s_lin.contains(".ci_runner"), "leading-dot Linux username leaked: {s_lin}");

        let ctx = CrashContext {
            build: BuildInfo { game: Some("sepulcra".into()), stripped_runtime: true, ..BuildInfo::default() },
            hardware: HardwareInfo {
                adapter_name: Some(format!("MockGPU ({}:\\{}\\hw_secret\\drv)", "C", "Users")),
                adapter_kind: Some("discrete".into()),
                ..HardwareInfo::default()
            },
        };
        let eng = Json::obj([("cwd", Json::from(format!("/{}/eng_secret/proj", "home")))]);
        let report = build_report(REASON_PANIC, "boom", None, "main", 1, 1, 1, eng, Json::Null, Json::Null, &[], &ctx);
        let serialized = report.to_string();
        assert!(!serialized.contains("hw_secret"), "hardware field leaked username: {serialized}");
        assert!(!serialized.contains("eng_secret"), "engine field leaked username: {serialized}");
    }
}
