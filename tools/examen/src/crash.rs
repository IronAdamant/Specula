//! Agent-actionable crash bundle triage (`examen crash-triage <file|dir>`).
//!
//! Reads a `specula.crash.v1` report (or the newest crash report in a directory), validates its
//! schema, classifies the probable subsystem (`gpu`, `module`, `world`, `ui`, `audio`, `pack`,
//! `engine`), summarizes heap pressure and the last 10 trace events, checks for any leaked host
//! paths, and prints structured triage JSON to stdout.

use crate::cli;
use specula_core::Json;
use std::path::{Path, PathBuf};

/// Expected crash report format identifier.
pub const FORMAT: &str = "specula.crash.v1";

/// Valid crash reasons emitted by the engine.
const KNOWN_REASONS: [&str; 5] = ["panic", "caught_panic", "gpu_device_lost", "module_fault", "engine_error"];

/// Maximum recent trace events included in the triage summary.
const SUMMARY_EVENTS: usize = 10;

/// Heap pressure thresholds (bytes).
const LIVE_ELEVATED_BYTES: u64 = 256 << 20;
const PEAK_ELEVATED_BYTES: u64 = 512 << 20;
const LIVE_HIGH_BYTES: u64 = 1024 << 20;
const PEAK_HIGH_BYTES: u64 = 2048 << 20;

const USAGE: &str = "\
usage: examen crash-triage <file|dir>

Validates a specula.crash.v1 crash report (or the newest report in a directory),
classifies the probable subsystem, summarizes heap pressure and the last 10 events,
checks for leaked host paths, and prints structured triage JSON.
";

#[derive(Clone, Debug, PartialEq)]
pub struct Triage {
    pub source: Option<String>,
    pub schema_valid: bool,
    pub schema_issues: Vec<String>,
    pub format: Option<String>,
    pub reason: String,
    pub message: String,
    pub location: Option<String>,
    pub thread: String,
    pub unix_ms: u64,
    pub tick: u64,
    pub frame: u64,
    pub subsystem: &'static str,
    pub confidence: &'static str,
    pub evidence: Vec<String>,
    pub build: Json,
    pub hardware: Json,
    pub heap: Json,
    pub events_total: usize,
    pub last_events: Vec<Json>,
    pub host_paths_clean: bool,
    pub host_path_leaks: Vec<Json>,
    pub next_actions: Vec<String>,
}

impl Triage {
    pub fn to_json(&self) -> Json {
        Json::obj([
            ("format", Json::from("specula.crash_triage.v1")),
            ("source", Json::from(self.source.as_deref())),
            ("schema_valid", Json::from(self.schema_valid)),
            ("schema_issues", Json::arr(self.schema_issues.iter().map(|s| Json::from(s.as_str())))),
            ("report_format", Json::from(self.format.as_deref())),
            ("reason", Json::from(self.reason.as_str())),
            ("subsystem", Json::from(self.subsystem)),
            ("confidence", Json::from(self.confidence)),
            ("evidence", Json::arr(self.evidence.iter().map(|s| Json::from(s.as_str())))),
            ("message", Json::from(self.message.as_str())),
            ("location", Json::from(self.location.as_deref())),
            ("thread", Json::from(self.thread.as_str())),
            ("unix_ms", Json::from(self.unix_ms)),
            ("tick", Json::from(self.tick)),
            ("frame", Json::from(self.frame)),
            ("build", self.build.clone()),
            ("hardware", self.hardware.clone()),
            ("heap", self.heap.clone()),
            ("events_total", Json::from(self.events_total)),
            ("last_events", Json::Arr(self.last_events.clone())),
            ("host_paths_clean", Json::from(self.host_paths_clean)),
            ("host_path_leaks", Json::Arr(self.host_path_leaks.clone())),
            ("next_actions", Json::arr(self.next_actions.iter().map(|s| Json::from(s.as_str())))),
        ])
    }
}

/// CLI entrypoint: `examen crash-triage <file|dir>`.
pub fn main(mut args: cli::Args) -> i32 {
    if args.flag("--help") || args.flag("-h") {
        print!("{USAGE}");
        return 0;
    }
    let rest = args.rest();
    if rest.len() != 1 || rest[0].starts_with('-') {
        println!("{USAGE}");
        return 2;
    }
    let path = Path::new(&rest[0]);
    match triage_path(path) {
        Ok(triage) => {
            println!("{}", triage.to_json().to_pretty());
            if triage.schema_valid { 0 } else { 1 }
        }
        Err(why) => {
            let err = Json::obj([
                ("format", Json::from("specula.crash_triage.v1")),
                ("error", Json::from(why.as_str())),
            ]);
            println!("{}", err.to_pretty());
            1
        }
    }
}

/// Resolves a crash report file or picks the newest report inside a directory.
pub fn resolve_report_path(path: &Path) -> Result<PathBuf, String> {
    if path.is_file() {
        return Ok(path.to_path_buf());
    }
    if !path.is_dir() {
        return Err(format!("crash path does not exist: {}", path.display()));
    }
    let mut crashes: Vec<((u8, u64, u32), PathBuf)> = Vec::new();
    let entries = std::fs::read_dir(path).map_err(|e| format!("cannot read {}: {e}", path.display()))?;
    for entry in entries.flatten() {
        let p = entry.path();
        if !p.is_file() {
            continue;
        }
        let Some(name) = p.file_name().and_then(|n| n.to_str()) else { continue };
        if !name.ends_with(".json") {
            continue;
        }
        let key = if let Some(stem) = name.strip_prefix("crash-").and_then(|s| s.strip_suffix(".json")) {
            let (ms, n) = parse_stamp(stem);
            (2, ms, n)
        } else if let Some(stem) = name.strip_prefix("caught-").and_then(|s| s.strip_suffix(".json")) {
            let (ms, n) = parse_stamp(stem);
            (1, ms, n)
        } else {
            let mtime = entry
                .metadata()
                .ok()
                .and_then(|m| m.modified().ok())
                .and_then(|t| t.duration_since(std::time::UNIX_EPOCH).ok())
                .map_or(0, |d| d.as_millis() as u64);
            (0, mtime, 0)
        };
        crashes.push((key, p));
    }
    crashes.sort_by(|a, b| b.0.cmp(&a.0).then_with(|| b.1.cmp(&a.1)));
    crashes
        .into_iter()
        .next()
        .map(|(_, p)| p)
        .ok_or_else(|| format!("no crash JSON files found in {}", path.display()))
}

fn parse_stamp(stem: &str) -> (u64, u32) {
    match stem.split_once('-') {
        Some((ms, n)) => (ms.parse().unwrap_or(0), n.parse().unwrap_or(0)),
        None => (stem.parse().unwrap_or(0), 0),
    }
}

/// Reads and triages a crash JSON file or the newest report in a directory.
pub fn triage_path(path: &Path) -> Result<Triage, String> {
    let report_path = resolve_report_path(path)?;
    let text = std::fs::read_to_string(&report_path).map_err(|e| format!("failed to read {}: {e}", report_path.display()))?;
    let json = Json::parse(&text).map_err(|e| format!("invalid JSON in {}: {e}", report_path.display()))?;
    let name = report_path.file_name().map(|n| n.to_string_lossy().into_owned());
    triage_report(&json, name.as_deref())
}

/// Triages a parsed `specula.crash.v1` JSON report.
pub fn triage_report(report: &Json, source: Option<&str>) -> Result<Triage, String> {
    if !matches!(report, Json::Obj(_)) {
        return Err("crash report root must be a JSON object".into());
    }
    let schema_issues = validate_schema(report);
    let schema_valid = schema_issues.is_empty();
    let format = report.get("format").and_then(Json::as_str).map(str::to_owned);
    let reason = report.get("reason").and_then(Json::as_str).unwrap_or("unknown").to_owned();
    let message = report.get("message").and_then(Json::as_str).unwrap_or("").to_owned();
    let location = report.get("location").and_then(Json::as_str).map(str::to_owned);
    let thread = report.get("thread").and_then(Json::as_str).unwrap_or("unnamed").to_owned();
    let unix_ms = report.get("unix_ms").and_then(Json::as_u64).unwrap_or(0);
    let tick = report.get("tick").and_then(Json::as_u64).unwrap_or(0);
    let frame = report.get("frame").and_then(Json::as_u64).unwrap_or(0);
    let build = report.get("build").cloned().unwrap_or(Json::Null);
    let hardware = report.get("hardware").cloned().unwrap_or(Json::Null);
    let heap = summarize_memory(report);
    let (events_total, last_events) = summarize_events(report);
    let (subsystem, confidence, evidence) = classify_subsystem(report, &reason, &message, location.as_deref(), &thread);
    let mut host_path_leaks = Vec::new();
    scan_json_for_host_paths(report, "$", &mut host_path_leaks);
    let host_paths_clean = host_path_leaks.is_empty();
    let next_actions = recommend_actions(subsystem, &reason, &heap, host_paths_clean, schema_valid);

    Ok(Triage {
        source: source.map(str::to_owned),
        schema_valid,
        schema_issues,
        format,
        reason,
        message,
        location,
        thread,
        unix_ms,
        tick,
        frame,
        subsystem,
        confidence,
        evidence,
        build,
        hardware,
        heap,
        events_total,
        last_events,
        host_paths_clean,
        host_path_leaks,
        next_actions,
    })
}

fn validate_schema(report: &Json) -> Vec<String> {
    let mut issues = Vec::new();
    match report.get("format").and_then(Json::as_str) {
        Some(FORMAT) => {}
        Some(other) => issues.push(format!("unexpected format '{other}' (expected '{FORMAT}')")),
        None => issues.push(format!("missing 'format' (expected '{FORMAT}')")),
    }
    match report.get("reason").and_then(Json::as_str) {
        Some(r) if KNOWN_REASONS.contains(&r) => {}
        Some(other) => issues.push(format!("unknown reason '{other}' (expected one of: {})", KNOWN_REASONS.join(", "))),
        None => issues.push("missing string field 'reason'".into()),
    }
    for key in ["message", "thread"] {
        if report.get(key).and_then(Json::as_str).is_none() {
            issues.push(format!("missing string field '{key}'"));
        }
    }
    for key in ["unix_ms", "tick", "frame"] {
        if report.get(key).and_then(Json::as_u64).is_none() {
            issues.push(format!("missing integer field '{key}'"));
        }
    }
    match report.get("build") {
        Some(Json::Obj(_)) => {
            if report.get("build").and_then(|b| b.get("engine_version")).and_then(Json::as_str).is_none() {
                issues.push("missing string field 'build.engine_version'".into());
            }
        }
        _ => issues.push("missing object field 'build'".into()),
    }
    match report.get("hardware") {
        Some(Json::Obj(_)) => {
            for k in ["os", "arch"] {
                if report.get("hardware").and_then(|h| h.get(k)).and_then(Json::as_str).is_none() {
                    issues.push(format!("missing string field 'hardware.{k}'"));
                }
            }
        }
        _ => issues.push("missing object field 'hardware'".into()),
    }
    match report.get("memory") {
        Some(Json::Obj(_)) => {
            for k in ["live_bytes", "peak_bytes", "allocs", "deallocs"] {
                if report.get("memory").and_then(|m| m.get(k)).and_then(Json::as_u64).is_none() {
                    issues.push(format!("missing integer field 'memory.{k}'"));
                }
            }
        }
        _ => issues.push("missing object field 'memory'".into()),
    }
    if report.get("events").and_then(Json::as_array).is_none() {
        issues.push("missing array field 'events'".into());
    }
    issues
}

fn summarize_memory(report: &Json) -> Json {
    let mem = report.get("memory");
    let installed = mem.and_then(|m| m.get("installed")).and_then(Json::as_bool).unwrap_or(false);
    let live_bytes = mem.and_then(|m| m.get("live_bytes")).and_then(Json::as_u64).unwrap_or(0);
    let peak_bytes = mem.and_then(|m| m.get("peak_bytes")).and_then(Json::as_u64).unwrap_or(0);
    let allocs = mem.and_then(|m| m.get("allocs")).and_then(Json::as_u64).unwrap_or(0);
    let deallocs = mem.and_then(|m| m.get("deallocs")).and_then(Json::as_u64).unwrap_or(0);
    let outstanding_allocs = allocs.saturating_sub(deallocs);
    let pressure = if !installed && live_bytes == 0 && peak_bytes == 0 {
        "unknown"
    } else if live_bytes >= LIVE_HIGH_BYTES || peak_bytes >= PEAK_HIGH_BYTES {
        "high"
    } else if live_bytes >= LIVE_ELEVATED_BYTES || peak_bytes >= PEAK_ELEVATED_BYTES {
        "elevated"
    } else {
        "normal"
    };
    let mb = |b: u64| ((b as f64 / (1024.0 * 1024.0)) * 100.0).round() / 100.0;
    Json::obj([
        ("installed", Json::from(installed)),
        ("pressure", Json::from(pressure)),
        ("live_bytes", Json::from(live_bytes)),
        ("peak_bytes", Json::from(peak_bytes)),
        ("live_mb", Json::from(mb(live_bytes))),
        ("peak_mb", Json::from(mb(peak_bytes))),
        ("allocs", Json::from(allocs)),
        ("deallocs", Json::from(deallocs)),
        ("outstanding_allocs", Json::from(outstanding_allocs)),
    ])
}

fn summarize_events(report: &Json) -> (usize, Vec<Json>) {
    let Some(events) = report.get("events").and_then(Json::as_array) else {
        return (0, Vec::new());
    };
    let total = events.len();
    let start = total.saturating_sub(SUMMARY_EVENTS);
    let summary = events[start..]
        .iter()
        .map(|e| {
            let mut row = Json::obj([
                ("id", e.get("id").cloned().unwrap_or(Json::Null)),
                ("level", e.get("level").cloned().unwrap_or(Json::Null)),
                ("sub", e.get("sub").cloned().unwrap_or(Json::Null)),
                ("code", e.get("code").cloned().unwrap_or(Json::Null)),
                ("t_ms", e.get("t_ms").cloned().unwrap_or(Json::Null)),
            ]);
            if let Some(fields) = e.get("fields") {
                if !matches!(fields, Json::Null) {
                    row.set("fields", fields.clone());
                }
            }
            row
        })
        .collect();
    (total, summary)
}

fn classify_subsystem(report: &Json, reason: &str, message: &str, location: Option<&str>, thread: &str) -> (&'static str, &'static str, Vec<String>) {
    let mut evidence = Vec::new();
    if reason == "gpu_device_lost" || reason == "device_lost" {
        evidence.push(format!("crash reason is '{reason}'"));
        return ("gpu", "high", evidence);
    }
    if reason == "module_fault" || reason == "module_panic" {
        evidence.push(format!("crash reason is '{reason}'"));
        if let Some(m) = report.get("extra").and_then(|e| e.get("module")).and_then(Json::as_str) {
            evidence.push(format!("faulting module '{m}'"));
        }
        return ("module", "high", evidence);
    }

    let loc_lc = location.unwrap_or("").to_ascii_lowercase().replace('\\', "/");
    let msg_lc = message.to_ascii_lowercase();
    let thr_lc = thread.to_ascii_lowercase();
    let tool_lc = report
        .get("call")
        .and_then(|c| c.get("tool"))
        .and_then(Json::as_str)
        .unwrap_or("")
        .to_ascii_lowercase();

    let mut scores: [(&'static str, u32); 6] = [
        ("gpu", 0),
        ("module", 0),
        ("world", 0),
        ("ui", 0),
        ("audio", 0),
        ("pack", 0),
    ];

    let mut bump = |sub: &str, pts: u32, why: String| {
        if let Some((_, s)) = scores.iter_mut().find(|(k, _)| *k == sub) {
            *s += pts;
            evidence.push(why);
        }
    };

    // Location path signals (strongest indicator for panics).
    if contains_any(&loc_lc, &["specula-gpu", "vulkan", "swapchain", "renderer", "sight_gpu", "gi.rs", "vfx.rs"]) {
        bump("gpu", 6, format!("location points into GPU code ({loc_lc})"));
    }
    if contains_any(&loc_lc, &["specula-logic", "specula-sdk", "specula/src/logic", "games/"]) {
        bump("module", 6, format!("location points into module/logic code ({loc_lc})"));
    }
    if contains_any(&loc_lc, &["world.rs", "write_policy", "persist.rs", "world_load", "world_save", "journal.rs"]) {
        bump("world", 6, format!("location points into world/persistence code ({loc_lc})"));
    }
    if contains_any(&loc_lc, &["specula-ui", "specula-text", "specula-ludus", "shell.rs", "ui_engine", "review_screen", "gallery_screen"]) {
        bump("ui", 6, format!("location points into UI/shell code ({loc_lc})"));
    }
    if contains_any(&loc_lc, &["specula-audio", "audio_service", "audio_tools", "wasapi", "module_sounds", "timeline_audio"]) {
        bump("audio", 6, format!("location points into audio code ({loc_lc})"));
    }
    if contains_any(&loc_lc, &["specula-pack", "pack.rs", "specpak"]) {
        bump("pack", 6, format!("location points into pack reader code ({loc_lc})"));
    }

    // Message signals.
    if contains_any(&msg_lc, &["vk_", "vulkan", "device lost", "swapchain", "spirv", "shader", "descriptor", "command buffer"]) {
        bump("gpu", 4, "message mentions Vulkan/GPU failure".into());
    }
    if contains_any(&msg_lc, &["module '", "specula_sdk", "abi version", "logic_build", "module panic", "module fault"]) {
        bump("module", 4, "message mentions game logic module fault".into());
    }
    if contains_any(&msg_lc, &["world_hash", "write_policy", "entity id", "world.json", "journal seq", "claim"]) {
        bump("world", 4, "message mentions world/journal/write-policy state".into());
    }
    if contains_any(&msg_lc, &["ui screen", "specula.ui.", "theme.json", "glyph atlas", "layout overflow", "settings.json"]) {
        bump("ui", 4, "message mentions UI/layout/settings state".into());
    }
    if contains_any(&msg_lc, &["wasapi", "audio device", "audio_service", "mixer", "bus gain", "voice pack"]) {
        bump("audio", 4, "message mentions audio/mixer state".into());
    }
    if contains_any(&msg_lc, &[".spak", "pack seal", "specpak", ".pak", "pack digest", "pack manifest", "asset pack", "mount pack"]) {
        bump("pack", 4, "message mentions asset pack loading/verification".into());
    }

    // Thread and active MCP call signals.
    if thr_lc.contains("audio") {
        bump("audio", 3, format!("crashed on audio thread '{thread}'"));
    } else if thr_lc.contains("ui") || thr_lc.contains("window") {
        bump("ui", 2, format!("crashed on UI/window thread '{thread}'"));
    } else if thr_lc.contains("gpu") || thr_lc.contains("pipeline") {
        bump("gpu", 3, format!("crashed on GPU thread '{thread}'"));
    }
    if tool_lc.starts_with("world_") || tool_lc.starts_with("save_") {
        bump("world", 3, format!("active MCP call '{tool_lc}'"));
    } else if tool_lc.starts_with("logic_") {
        bump("module", 3, format!("active MCP call '{tool_lc}'"));
    } else if tool_lc.starts_with("ui_") || tool_lc.starts_with("l10n_") {
        bump("ui", 3, format!("active MCP call '{tool_lc}'"));
    } else if tool_lc.starts_with("audio_") {
        bump("audio", 3, format!("active MCP call '{tool_lc}'"));
    } else if tool_lc.starts_with("gi_") || tool_lc.starts_with("sight_") || tool_lc.starts_with("vfx_") {
        bump("gpu", 2, format!("active MCP call '{tool_lc}'"));
    }

    // Recent error/warn events signals.
    if let Some(events) = report.get("events").and_then(Json::as_array) {
        for ev in events.iter().rev().take(SUMMARY_EVENTS) {
            let level = ev.get("level").and_then(Json::as_str).unwrap_or("");
            if !matches!(level, "error" | "warn") {
                continue;
            }
            let sub = ev.get("sub").and_then(Json::as_str).unwrap_or("");
            let code = ev.get("code").and_then(Json::as_str).unwrap_or("");
            let weight = if level == "error" { 2 } else { 1 };
            match sub {
                "gpu" => bump("gpu", weight, format!("recent {level} event '{code}' on gpu")),
                "logic" => bump("module", weight, format!("recent {level} event '{code}' on logic")),
                "world" | "write_policy" => bump("world", weight, format!("recent {level} event '{code}' on {sub}")),
                _ if code.starts_with("gpu.") => bump("gpu", weight, format!("recent {level} event '{code}'")),
                _ if code.starts_with("module.") => bump("module", weight, format!("recent {level} event '{code}'")),
                _ if code.starts_with("audio.") => bump("audio", weight, format!("recent {level} event '{code}'")),
                _ if code.starts_with("ui.") || code.starts_with("shell.") => bump("ui", weight, format!("recent {level} event '{code}'")),
                _ if code.starts_with("pack.") => bump("pack", weight, format!("recent {level} event '{code}'")),
                _ => {}
            }
        }
    }

    scores.sort_by_key(|a| std::cmp::Reverse(a.1));
    let (best_sub, best_score) = scores[0];
    if best_score == 0 {
        evidence.push(format!("no subsystem-specific signature matched; defaulting to engine (thread '{thread}')"));
        return ("engine", "low", evidence);
    }
    let confidence = if best_score >= 6 {
        "high"
    } else if best_score >= 3 {
        "medium"
    } else {
        "low"
    };
    (best_sub, confidence, evidence)
}

fn contains_any(haystack: &str, needles: &[&str]) -> bool {
    needles.iter().any(|n| haystack.contains(n))
}

fn recommend_actions(subsystem: &str, reason: &str, heap: &Json, host_paths_clean: bool, schema_valid: bool) -> Vec<String> {
    let mut actions = Vec::new();
    if !schema_valid {
        actions.push("Verify the crash writer emits full specula.crash.v1 fields (format, build, hardware, memory, events).".into());
    }
    if !host_paths_clean {
        actions.push("Host path leaked into crash bundle: tighten crash::scrub_paths before sharing this report.".into());
    }
    if heap.get("pressure").and_then(Json::as_str) == Some("high") {
        actions.push("Heap pressure was HIGH at crash time: inspect outstanding_allocs and recent model/texture/audio allocations.".into());
    }
    match subsystem {
        "gpu" => {
            actions.push("Inspect hardware.adapter_name and recent gpu.* trace events; reproduce with Vulkan validation enabled.".into());
            if reason == "gpu_device_lost" {
                actions.push("Check shader/pipeline or swapchain resize immediately preceding device_lost; test at lower quality preset.".into());
            }
        }
        "module" => {
            actions.push("Inspect extra.module, extra.why, and location; reproduce deterministically at the reported tick with specula run.".into());
        }
        "world" => {
            actions.push("Inspect write_policy/world events and verify world persistence/journal invariants at the reported tick.".into());
        }
        "ui" => {
            actions.push("Run ui_check at hardware.window_size (including 1280x800 Deck scale) and inspect shell/UI screen JSON bindings.".into());
        }
        "audio" => {
            actions.push("Inspect audio device/mixer events and reproduce with --audio null to isolate backend vs mixer issues.".into());
        }
        "pack" => {
            actions.push("Verify build.pack_digests against exported .spak files and re-run pack integrity verification.".into());
        }
        _ => {
            actions.push("Inspect location, thread, and the last 10 trace events to isolate the failing engine invariant.".into());
        }
    }
    actions
}

// ── host-path leak scanner ──────────────────────────────────────────────────

fn is_sep(b: u8) -> bool {
    b == b'\\' || b == b'/'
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

/// Returns the first leaked host-path marker found in `text`, if any.
pub fn find_leaked_host_path(text: &str) -> Option<&'static str> {
    let bytes = text.as_bytes();
    let n = bytes.len();
    for i in 0..n {
        if bytes[i].is_ascii_alphabetic() && i + 1 < n && bytes[i + 1] == b':' && (i == 0 || !bytes[i - 1].is_ascii_alphanumeric()) {
            if let Some(j) = skip_seps(bytes, i + 2) {
                if word_at(bytes, j, "users") && skip_seps(bytes, j + 5).is_some() {
                    return Some("windows_user_path");
                }
            }
        }
        if is_sep(bytes[i]) && (word_at(bytes, i + 1, "home") || word_at(bytes, i + 1, "users")) {
            let word_len = if word_at(bytes, i + 1, "home") { 4 } else { 5 };
            if let Some(k) = skip_seps(bytes, i + 1 + word_len) {
                if k < n && (bytes[k].is_ascii_alphanumeric() || matches!(bytes[k], b'_' | b'-' | b'.')) && (i == 0 || !bytes[i - 1].is_ascii_alphanumeric()) {
                    return Some("unix_user_path");
                }
            }
        }
        if word_at(bytes, i, concat!("app", "data")) {
            return Some("windows_data_dir");
        }
        if word_at(bytes, i, "temp") {
            if let Some(j) = skip_seps(bytes, i + 4) {
                if word_at(bytes, j, "claude") {
                    return Some("temp_claude_dir");
                }
            }
        }
    }
    None
}

fn scan_json_for_host_paths(value: &Json, path: &str, out: &mut Vec<Json>) {
    match value {
        Json::Str(s) => {
            if let Some(kind) = find_leaked_host_path(s) {
                out.push(Json::obj([("path", Json::from(path)), ("kind", Json::from(kind))]));
            }
        }
        Json::Arr(items) => {
            for (idx, item) in items.iter().enumerate() {
                scan_json_for_host_paths(item, &format!("{path}[{idx}]"), out);
            }
        }
        Json::Obj(pairs) => {
            for (k, v) in pairs {
                if let Some(kind) = find_leaked_host_path(k) {
                    out.push(Json::obj([("path", Json::from(format!("{path}.<key>"))), ("kind", Json::from(kind))]));
                }
                scan_json_for_host_paths(v, &format!("{path}.{k}"), out);
            }
        }
        Json::Null | Json::Bool(_) | Json::Num(_) => {}
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn sample_report(reason: &str, message: &str, location: Option<&str>, thread: &str, live_bytes: u64, events: Vec<Json>) -> Json {
        Json::obj([
            ("format", Json::from(FORMAT)),
            ("reason", Json::from(reason)),
            ("message", Json::from(message)),
            ("location", Json::from(location)),
            ("thread", Json::from(thread)),
            ("unix_ms", Json::from(1_730_000_000_000u64)),
            ("tick", Json::from(420u64)),
            ("frame", Json::from(840u64)),
            (
                "build",
                Json::obj([
                    ("engine_version", Json::from("0.3.0")),
                    ("game", Json::from("sepulcra")),
                    ("stripped_runtime", Json::from(true)),
                    ("pack_digests", Json::obj([("base.specpak", Json::from("deadbeef"))])),
                ]),
            ),
            (
                "hardware",
                Json::obj([
                    ("adapter_name", Json::from("Intel Iris Xe")),
                    ("adapter_kind", Json::from("integrated")),
                    ("os", Json::from("windows")),
                    ("arch", Json::from("x86_64")),
                    ("window_size", Json::arr([Json::from(1280u32), Json::from(800u32)])),
                ]),
            ),
            (
                "memory",
                Json::obj([
                    ("installed", Json::from(true)),
                    ("live_bytes", Json::from(live_bytes)),
                    ("peak_bytes", Json::from(live_bytes.saturating_mul(2))),
                    ("allocs", Json::from(1000u64)),
                    ("deallocs", Json::from(800u64)),
                ]),
            ),
            ("events", Json::Arr(events)),
        ])
    }

    #[test]
    fn triages_all_subsystems_and_heap_pressure_tiers() {
        let gpu = sample_report("gpu_device_lost", "GPU device lost during present: VK_ERROR_DEVICE_LOST", None, "specula-engine", 64 << 20, vec![]);
        let t = triage_report(&gpu, Some("crash-1.json")).unwrap();
        assert!(t.schema_valid, "{:?}", t.schema_issues);
        assert_eq!((t.subsystem, t.confidence), ("gpu", "high"));
        assert_eq!(t.heap.get("pressure").and_then(Json::as_str), Some("normal"));
        assert!(t.host_paths_clean);

        let module = sample_report("module_fault", "module 'combat': index out of bounds", Some("games/sepulcra/src/lib.rs:99"), "specula-engine", 300 << 20, vec![]);
        let t = triage_report(&module, None).unwrap();
        assert_eq!((t.subsystem, t.confidence), ("module", "high"));
        assert_eq!(t.heap.get("pressure").and_then(Json::as_str), Some("elevated"));

        let world = sample_report("panic", "write_policy rejected invalid entity id", Some("crates/specula/src/world.rs:144"), "specula-engine", 1200 << 20, vec![]);
        let t = triage_report(&world, None).unwrap();
        assert_eq!((t.subsystem, t.confidence), ("world", "high"));
        assert_eq!(t.heap.get("pressure").and_then(Json::as_str), Some("high"));
        assert!(t.next_actions.iter().any(|a| a.contains("Heap pressure")));

        let ui = sample_report("panic", "ui screen layout overflow on settings.json", Some("crates/specula-ui/src/layout.rs:55"), "specula-ui", 16 << 20, vec![]);
        assert_eq!(triage_report(&ui, None).unwrap().subsystem, "ui");

        let audio = sample_report("panic", "wasapi mixer underrun panic", Some("crates/specula-audio/src/mixer.rs:88"), "specula-audio", 16 << 20, vec![]);
        assert_eq!(triage_report(&audio, None).unwrap().subsystem, "audio");

        let pack = sample_report("engine_error", "pack seal mismatch for base.spak", None, "specula-engine", 16 << 20, vec![]);
        let t_pack = triage_report(&pack, None).unwrap();
        assert!(t_pack.schema_valid, "{:?}", t_pack.schema_issues);
        assert_eq!(t_pack.subsystem, "pack");

        let engine = sample_report("panic", "unexpected state invariant", Some("crates/specula/src/schedule.rs:20"), "specula-engine", 16 << 20, vec![]);
        assert_eq!(triage_report(&engine, None).unwrap().subsystem, "engine");
    }

    #[test]
    fn summarizes_last_ten_events_and_detects_leaked_host_paths() {
        let events: Vec<Json> = (1..=25u64)
            .map(|id| {
                Json::obj([
                    ("id", Json::from(id)),
                    ("level", Json::from("info")),
                    ("sub", Json::from("engine")),
                    ("code", Json::from(format!("ev.{id}"))),
                    ("t_ms", Json::from(id as f64)),
                ])
            })
            .collect();
        let leaked_msg = format!("failed opening {}:/{}/alice/saves/slot1.json", "C", "Users");
        let report = sample_report("panic", &leaked_msg, Some("<repo>/crates/specula/src/lib.rs:1"), "specula-engine", 1024, events);
        let t = triage_report(&report, None).unwrap();
        assert_eq!(t.events_total, 25);
        assert_eq!(t.last_events.len(), 10);
        assert_eq!(t.last_events[0].get("id").and_then(Json::as_u64), Some(16));
        assert_eq!(t.last_events[9].get("id").and_then(Json::as_u64), Some(25));
        assert!(!t.host_paths_clean);
        assert_eq!(t.host_path_leaks.len(), 1);
        assert_eq!(t.host_path_leaks[0].get("path").and_then(Json::as_str), Some("$.message"));
        assert_eq!(t.host_path_leaks[0].get("kind").and_then(Json::as_str), Some("windows_user_path"));

        // Unix home (including leading `_`/`.` service accounts) & Windows data folder leaks are detected; scrubbed placeholders are clean.
        let unix_leak = format!("cannot stat /{}/bob/game", "home");
        assert_eq!(find_leaked_host_path(&unix_leak), Some("unix_user_path"));
        let unix_dot_leak = format!("cannot stat /{}/.ci/work", "home");
        assert_eq!(find_leaked_host_path(&unix_dot_leak), Some("unix_user_path"));
        let mac_leak = format!("cannot stat /{}/_service/Library", "Users");
        assert_eq!(find_leaked_host_path(&mac_leak), Some("unix_user_path"));
        let data_leak = format!("<user_home>\\{}\\Roaming\\Specula", concat!("App", "Data"));
        assert_eq!(find_leaked_host_path(&data_leak), Some("windows_data_dir"));
        assert_eq!(find_leaked_host_path("cannot stat <user_home>/saves/slot1.json"), None);
    }

    #[test]
    fn picks_newest_crash_in_directory_and_flags_invalid_schema() {
        let dir = std::env::temp_dir().join(format!("specula-examen-crash-triage-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&dir);
        std::fs::create_dir_all(&dir).unwrap();

        let older = sample_report("panic", "older crash", None, "main", 1024, vec![]);
        let newer = sample_report("gpu_device_lost", "newer gpu crash", None, "main", 2048, vec![]);
        let caught = sample_report("caught_panic", "caught panic", None, "worker", 512, vec![]);
        std::fs::write(dir.join("crash-1700000000001.json"), older.to_string()).unwrap();
        std::fs::write(dir.join("crash-1700000000009.json"), newer.to_string()).unwrap();
        std::fs::write(dir.join("caught-1700000000099.json"), caught.to_string()).unwrap();

        let t = triage_path(&dir).unwrap();
        assert_eq!(t.source.as_deref(), Some("crash-1700000000009.json"));
        assert_eq!(t.subsystem, "gpu");
        assert!(t.schema_valid);

        let bad = Json::obj([("reason", Json::from("panic"))]);
        let t_bad = triage_report(&bad, None).unwrap();
        assert!(!t_bad.schema_valid);
        assert!(!t_bad.schema_issues.is_empty());

        let _ = std::fs::remove_dir_all(&dir);
    }
}
