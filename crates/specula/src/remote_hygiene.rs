//! Remote-session hygiene: host-path scrubbing and opaque read-only artifact handles
//! (docs/design/CLOUD_SWARMS.md, Step 8).
//!
//! Remote agents should never learn the host machine's filesystem layout (Windows drive paths,
//! `/home/...`, temp dirs, workspace roots) from tool answers or error messages, and captures
//! produced for remote sessions are returned as opaque handles (`art_<16-hex>`) readable via
//! `artifact_read` rather than host paths.
//!
//! Relative project paths (`assets/models/wall.json`) and world entity paths
//! (`/slab/stones/ward_01`) are preserved intact.

use specula_core::Json;
use std::collections::{BTreeMap, VecDeque};
use std::fmt::Write as _;
use std::path::PathBuf;
use std::sync::{Arc, Mutex, MutexGuard};

/// Replacement token substituted for host filesystem paths in remote answers.
pub const REDACTED_HOST_PATH: &str = "<host-path>";

/// Maximum opaque artifacts held in [`ArtifactRegistry`].
pub const MAX_ARTIFACTS: usize = 64;

/// Maximum total byte payload held across all artifacts (32 MiB).
pub const MAX_ARTIFACT_TOTAL_BYTES: usize = 32 * 1024 * 1024;

/// Unix absolute root prefixes that unmistakably belong to a host filesystem (never world entity
/// paths like `/slab/stones/ward_01` or `/world/door`).
const UNIX_HOST_ROOTS: &[&str] = &[
    "/home/",
    "/Users/",
    "/tmp/",
    "/var/",
    "/etc/",
    "/opt/",
    "/root/",
    "/usr/",
    "/mnt/",
    "/srv/",
    "/proc/",
    "/sys/",
    "/private/",
    "/Volumes/",
];

/// Scrubs configured host roots and any remaining absolute host filesystem paths from `text`,
/// replacing them with `<host-path>`.
///
/// Relative project asset paths (`assets/models/wall.json`) and world entity paths
/// (`/slab/stones/ward_01`) are preserved untouched.
pub fn scrub_host_paths(text: &str, roots: &[PathBuf]) -> String {
    let mut out = text.to_owned();
    // 1. Replace explicit configured roots first (longest first so child roots match before parents),
    //    checking both native separators and forward/back slash variants.
    let mut patterns: Vec<String> = Vec::new();
    for root in roots {
        let s = root.to_string_lossy();
        let trimmed = s.trim_end_matches(['\\', '/']);
        if trimmed.is_empty() {
            continue;
        }
        patterns.push(trimmed.to_owned());
        let fwd = trimmed.replace('\\', "/");
        if fwd != trimmed {
            patterns.push(fwd);
        }
        let bwd = trimmed.replace('/', "\\");
        if bwd != trimmed {
            patterns.push(bwd);
        }
        // Also strip \\?\ verbatim prefix variant on Windows.
        if let Some(stripped) = trimmed.strip_prefix(r"\\?\") {
            patterns.push(stripped.to_owned());
            let fwd2 = stripped.replace('\\', "/");
            if fwd2 != stripped {
                patterns.push(fwd2);
            }
        }
    }
    patterns.sort_by(|a, b| b.len().cmp(&a.len()).then_with(|| a.cmp(b)));
    patterns.dedup();
    for pat in &patterns {
        if pat.len() < 3 {
            continue;
        }
        out = replace_path_prefix_runs(&out, pat);
    }

    // 2. Scrub any remaining absolute Windows paths (C:\..., D:/..., \\?\C:\...), UNC paths
    //    (\\host\share\...), and known Unix host roots (/home/..., /Users/..., /tmp/..., etc.).
    scrub_generic_absolute_paths(&out)
}

/// Replaces occurrences of `prefix` together with any trailing path continuation characters up to
/// whitespace or JSON/prose delimiters with `<host-path>`.
fn replace_path_prefix_runs(input: &str, prefix: &str) -> String {
    let mut out = String::with_capacity(input.len());
    let mut rest = input;
    while let Some(idx) = find_ascii_ci(rest, prefix) {
        out.push_str(&rest[..idx]);
        let after = &rest[idx + prefix.len()..];
        let ext_len = after.bytes().take_while(|&b| is_path_cont(b)).count();
        out.push_str(REDACTED_HOST_PATH);
        rest = &after[ext_len..];
    }
    out.push_str(rest);
    out
}

fn find_ascii_ci(haystack: &str, needle: &str) -> Option<usize> {
    let hb = haystack.as_bytes();
    let nb = needle.as_bytes();
    if nb.is_empty() || nb.len() > hb.len() {
        return None;
    }
    for i in 0..=hb.len() - nb.len() {
        if hb[i..i + nb.len()].eq_ignore_ascii_case(nb) {
            return Some(i);
        }
    }
    None
}

fn is_path_cont(b: u8) -> bool {
    !b.is_ascii_whitespace()
        && !matches!(b, b'"' | b'\'' | b',' | b';' | b')' | b']' | b'}' | b'<' | b'>' | b'`')
}

fn is_boundary_before(bytes: &[u8], i: usize) -> bool {
    if i == 0 {
        return true;
    }
    let prev = bytes[i - 1];
    prev.is_ascii_whitespace()
        || matches!(prev, b'"' | b'\'' | b'(' | b'[' | b'{' | b':' | b'=' | b',' | b';' | b'`')
}

fn scrub_generic_absolute_paths(input: &str) -> String {
    let bytes = input.as_bytes();
    let mut out = String::with_capacity(input.len());
    let mut i = 0;
    while i < bytes.len() {
        // UNC or Windows verbatim prefix: \\host\share... or \\?\C:\...
        if i + 2 < bytes.len()
            && bytes[i] == b'\\'
            && bytes[i + 1] == b'\\'
            && is_boundary_before(bytes, i)
            && (bytes[i + 2].is_ascii_alphanumeric() || matches!(bytes[i + 2], b'?' | b'.'))
        {
            let mut j = i + 2;
            while j < bytes.len() && is_path_cont(bytes[j]) {
                j += 1;
            }
            // Must contain another backslash to look like a UNC/verbatim path (not escaped JSON \\n).
            if bytes[i + 2..j].contains(&b'\\') {
                out.push_str(REDACTED_HOST_PATH);
                i = j;
                continue;
            }
        }
        // Forward-slash UNC path: //host/share... (never URLs preceded by ':' like https://...).
        if i + 2 < bytes.len()
            && bytes[i] == b'/'
            && bytes[i + 1] == b'/'
            && (i == 0 || bytes[i - 1] != b':')
            && is_boundary_before(bytes, i)
            && (bytes[i + 2].is_ascii_alphanumeric() || matches!(bytes[i + 2], b'?' | b'.'))
        {
            let mut j = i + 2;
            while j < bytes.len() && is_path_cont(bytes[j]) {
                j += 1;
            }
            if bytes[i + 2..j].contains(&b'/') {
                out.push_str(REDACTED_HOST_PATH);
                i = j;
                continue;
            }
        }
        // Windows drive letter path: C:\... or D:/...
        if i + 2 < bytes.len()
            && bytes[i].is_ascii_alphabetic()
            && bytes[i + 1] == b':'
            && (bytes[i + 2] == b'\\' || bytes[i + 2] == b'/')
            && is_boundary_before(bytes, i)
        {
            let mut j = i + 3;
            while j < bytes.len() && is_path_cont(bytes[j]) {
                j += 1;
            }
            out.push_str(REDACTED_HOST_PATH);
            i = j;
            continue;
        }
        // Known Unix host root prefixes (/home/..., /Users/..., /tmp/..., /var/..., /etc/...).
        if bytes[i] == b'/' && is_boundary_before(bytes, i) {
            let tail = &input[i..];
            if let Some(root) = UNIX_HOST_ROOTS.iter().find(|&&r| tail.starts_with(r)) {
                let mut j = i + root.len();
                while j < bytes.len() && is_path_cont(bytes[j]) {
                    j += 1;
                }
                out.push_str(REDACTED_HOST_PATH);
                i = j;
                continue;
            }
        }
        // Advance by one UTF-8 character.
        let ch = input[i..].chars().next().expect("valid utf-8 boundary");
        out.push(ch);
        i += ch.len_utf8();
    }
    out
}

/// Recursively scrubs host filesystem paths from every string value inside `val`.
pub fn scrub_json(val: &mut Json, roots: &[PathBuf]) {
    match val {
        Json::Str(s) => {
            let scrubbed = scrub_host_paths(s, roots);
            if scrubbed != *s {
                *s = scrubbed;
            }
        }
        Json::Arr(items) => {
            for item in items {
                scrub_json(item, roots);
            }
        }
        Json::Obj(pairs) => {
            for (_, v) in pairs {
                scrub_json(v, roots);
            }
        }
        Json::Null | Json::Bool(_) | Json::Num(_) => {}
    }
}

/// One stored read-only artifact payload addressed by an opaque handle (`art_<16-hex>`).
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Artifact {
    pub handle: String,
    pub mime_type: String,
    pub label: String,
    pub data: Vec<u8>,
}

#[derive(Default)]
struct RegistryInner {
    map: BTreeMap<String, Artifact>,
    order: VecDeque<String>,
    total_bytes: usize,
    fallback_seq: u64,
}

/// Bounded in-memory registry mapping opaque handles (`art_<16-hex>`) to read-only capture/export
/// payloads so remote agents can fetch bytes via `artifact_read` without ever seeing host paths.
#[derive(Clone, Default)]
pub struct ArtifactRegistry {
    inner: Arc<Mutex<RegistryInner>>,
    max_handles: usize,
    max_total_bytes: usize,
}

impl ArtifactRegistry {
    pub fn new() -> ArtifactRegistry {
        ArtifactRegistry::with_limits(MAX_ARTIFACTS, MAX_ARTIFACT_TOTAL_BYTES)
    }

    pub fn with_limits(max_handles: usize, max_total_bytes: usize) -> ArtifactRegistry {
        ArtifactRegistry {
            inner: Arc::new(Mutex::new(RegistryInner::default())),
            max_handles: max_handles.max(1),
            max_total_bytes: max_total_bytes.max(1),
        }
    }

    fn lock(&self) -> MutexGuard<'_, RegistryInner> {
        self.inner.lock().unwrap_or_else(|e| e.into_inner())
    }

    /// Stores `data` under a fresh opaque `art_<16-hex>` handle, evicting oldest entries if
    /// needed to stay within handle and total-byte caps. Returns `Err` if a single artifact
    /// exceeds the registry's total byte cap.
    pub fn put(
        &self,
        mime_type: impl Into<String>,
        label: impl Into<String>,
        data: Vec<u8>,
    ) -> Result<String, String> {
        if data.len() > self.max_total_bytes {
            return Err(format!(
                "artifact of {} bytes exceeds the {}-byte artifact store ceiling",
                data.len(),
                self.max_total_bytes
            ));
        }
        let mut inner = self.lock();
        let handle = next_handle(&mut inner);
        while inner.map.len() >= self.max_handles
            || inner.total_bytes.saturating_add(data.len()) > self.max_total_bytes
        {
            let Some(oldest) = inner.order.pop_front() else { break };
            if let Some(removed) = inner.map.remove(&oldest) {
                inner.total_bytes = inner.total_bytes.saturating_sub(removed.data.len());
            }
        }
        inner.total_bytes = inner.total_bytes.saturating_add(data.len());
        inner.order.push_back(handle.clone());
        inner.map.insert(
            handle.clone(),
            Artifact {
                handle: handle.clone(),
                mime_type: mime_type.into(),
                label: label.into(),
                data,
            },
        );
        Ok(handle)
    }

    /// Reads an artifact by opaque handle, moving it to the back of the LRU order.
    pub fn get(&self, handle: &str) -> Option<Artifact> {
        let mut inner = self.lock();
        let art = inner.map.get(handle)?.clone();
        if let Some(pos) = inner.order.iter().position(|h| h == handle) {
            inner.order.remove(pos);
            inner.order.push_back(handle.to_owned());
        }
        Some(art)
    }

    pub fn len(&self) -> usize {
        self.lock().map.len()
    }

    pub fn is_empty(&self) -> bool {
        self.len() == 0
    }

    pub fn total_bytes(&self) -> usize {
        self.lock().total_bytes
    }
}

fn next_handle(inner: &mut RegistryInner) -> String {
    for _ in 0..8 {
        if let Ok(raw) = specula_sys::random::bytes::<8>() {
            let mut h = String::with_capacity(20);
            h.push_str("art_");
            for b in raw {
                let _ = write!(h, "{b:02x}");
            }
            if !inner.map.contains_key(&h) {
                return h;
            }
        }
    }
    inner.fallback_seq = inner.fallback_seq.wrapping_add(1);
    format!("art_{:016x}", inner.fallback_seq)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn scrubs_windows_unix_unc_and_roots_while_preserving_world_and_relative_paths() {
        let roots = vec![
            PathBuf::from(r"D:\Workspace\SpeculaDemo"),
            PathBuf::from("/workspace/my-game"),
        ];
        // private-scan: allow (synthetic path patterns testing host-path redaction)
        let input = r#"Failed reading D:\Workspace\SpeculaDemo\assets\wall.json and C:\Users\alice\AppData\Local\Temp\cap.png and \\fileserver\share\secret.txt and //fileserver/share/secret2.txt and /home/alice/.ssh/id_rsa and /tmp/specula-123/out.png; world entity /slab/stones/ward_01 uses assets/models/wall.json"#; // private-scan: allow
        let scrubbed = scrub_host_paths(input, &roots);
        assert!(!scrubbed.contains("SpeculaDemo"), "{scrubbed}");
        assert!(!scrubbed.contains("Users"), "{scrubbed}");
        assert!(!scrubbed.contains("fileserver"), "{scrubbed}");
        assert!(!scrubbed.contains("/home/alice"), "{scrubbed}"); // private-scan: allow
        assert!(!scrubbed.contains("/tmp/specula"), "{scrubbed}");
        assert!(scrubbed.contains("<host-path>"), "{scrubbed}");
        assert!(scrubbed.contains("/slab/stones/ward_01"), "world entity path must survive: {scrubbed}");
        assert!(scrubbed.contains("assets/models/wall.json"), "relative asset path must survive: {scrubbed}");
    }

    #[test]
    fn scrubs_json_recursively() {
        let roots = vec![PathBuf::from(r"C:\Proj")];
        let mut j = Json::obj([
            ("file", Json::from(r"C:\Proj\captures\shot.png")),
            ("entity", Json::from("/world/hero")),
            ("nested", Json::arr([Json::from("/var/log/syslog"), Json::from("assets/hero.json")])),
        ]);
        scrub_json(&mut j, &roots);
        assert_eq!(j.get("file").and_then(Json::as_str), Some("<host-path>"));
        assert_eq!(j.get("entity").and_then(Json::as_str), Some("/world/hero"));
        let nested = j.get("nested").and_then(Json::as_array).unwrap();
        assert_eq!(nested[0].as_str(), Some("<host-path>"));
        assert_eq!(nested[1].as_str(), Some("assets/hero.json"));
    }

    #[test]
    fn artifact_registry_bounds_count_and_bytes_with_lru() {
        let reg = ArtifactRegistry::with_limits(3, 100);
        let h1 = reg.put("image/png", "shot1", vec![1u8; 40]).unwrap();
        assert!(h1.starts_with("art_") && h1.len() == 20, "{h1}");
        let h2 = reg.put("image/png", "shot2", vec![2u8; 40]).unwrap();
        // Touch h1 so h2 becomes least recently used.
        assert_eq!(reg.get(&h1).unwrap().data, vec![1u8; 40]);
        // Adding 40 bytes pushes total over 100 -> evicts LRU (h2), keeps h1.
        let h3 = reg.put("image/png", "shot3", vec![3u8; 40]).unwrap();
        assert!(reg.get(&h2).is_none());
        assert!(reg.get(&h1).is_some());
        assert!(reg.get(&h3).is_some());
        assert!(reg.total_bytes() <= 100);
        assert!(reg.len() <= 3);
        // Oversized single artifact refused.
        assert!(reg.put("application/octet-stream", "huge", vec![0u8; 101]).is_err());
    }
}
