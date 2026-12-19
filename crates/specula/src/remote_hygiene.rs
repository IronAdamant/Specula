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

/// Maximum opaque artifacts held per tenant identity (`token:<id>` or `session:<id>`).
pub const MAX_PER_OWNER: usize = 16;

/// Maximum total byte payload held per tenant identity (8 MiB).
pub const MAX_BYTES_PER_OWNER: usize = 8 * 1024 * 1024;

/// Unix absolute root prefixes that unmistakably belong to a host filesystem (never world entity
/// paths like `/slab/stones/ward_01` or `/world/door`). Matched ASCII case-insensitively.
const UNIX_HOST_ROOTS: &[&str] = &[
    "/users/",
    "/home/",
    "/tmp/",
    "/var/",
    "/etc/",
    "/library/",
    "/applications/",
    "/system/",
    "/run/",
    "/nix/",
    "/opt/",
    "/root/",
    "/usr/",
    "/mnt/",
    "/srv/",
    "/proc/",
    "/sys/",
    "/private/",
    "/volumes/",
    "/app/",
    "/workspace/",
    "/data/",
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

/// Replaces occurrences of `prefix` (and an optional immediately-preceding `file:///` / `file://`
/// scheme) together with any trailing path continuation characters — including spaces inside
/// directory/file names — with `<host-path>`.
fn replace_path_prefix_runs(input: &str, prefix: &str) -> String {
    let mut out = String::with_capacity(input.len());
    let mut rest = input;
    while let Some(idx) = find_ascii_ci(rest, prefix) {
        // Pull back across an immediately preceding `file:///` or `file://` URI scheme using
        // raw byte slices so multi-byte UTF-8 characters before the path never panic on slicing.
        let mut match_start = idx;
        let rest_bytes = rest.as_bytes();
        if match_start >= 8 && rest_bytes[match_start - 8..match_start].eq_ignore_ascii_case(b"file:///") {
            match_start -= 8;
        } else if match_start >= 7 && rest_bytes[match_start - 7..match_start].eq_ignore_ascii_case(b"file://") {
            match_start -= 7;
        }
        out.push_str(&rest[..match_start]);
        let end = scan_path_end(rest.as_bytes(), idx + prefix.len(), match_start);
        out.push_str(REDACTED_HOST_PATH);
        rest = &rest[end..];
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

fn starts_with_ascii_ci(haystack: &[u8], prefix: &[u8]) -> bool {
    haystack.len() >= prefix.len() && haystack[..prefix.len()].eq_ignore_ascii_case(prefix)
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
        || matches!(
            prev,
            b'"' | b'\'' | b'(' | b'[' | b'{' | b':' | b'=' | b',' | b';' | b'`' | b'@' | b'-' | b'<' | b'>'
        )
}

/// Returns true when `i` immediately follows a single-letter CLI flag glued to an absolute path
/// (e.g. `-ID:\work\inc`, `-L/app/lib`), so compiler/linker diagnostics cannot leak paths.
fn is_flag_path_prefix(bytes: &[u8], i: usize) -> bool {
    i >= 2
        && bytes[i - 2] == b'-'
        && bytes[i - 1].is_ascii_alphabetic()
        && is_boundary_before(bytes, i - 2)
}

/// Prose connector words that separate paths or start prose after a path (never treated as a
/// space-containing path continuation unless quoted).
fn is_prose_stopword(tok: &[u8]) -> bool {
    const WORDS: &[&[u8]] = &[
        b"and", b"or", b"to", b"from", b"with", b"for", b"in", b"at", b"on", b"of", b"by",
        b"is", b"are", b"was", b"were", b"has", b"had", b"not", b"no", b"uses", b"using",
        b"failed", b"cannot", b"could", b"did", b"does", b"will", b"would", b"while", b"when",
        b"where", b"into", b"onto", b"as", b"than", b"that", b"this", b"the",
    ];
    WORDS.iter().any(|w| tok.eq_ignore_ascii_case(w))
}

fn starts_new_path_root(bytes: &[u8]) -> bool {
    if bytes.len() >= 3 && bytes[0].is_ascii_alphabetic() && bytes[1] == b':' && matches!(bytes[2], b'\\' | b'/') {
        return true;
    }
    if bytes.len() >= 2 && ((bytes[0] == b'\\' && bytes[1] == b'\\') || (bytes[0] == b'/' && bytes[1] == b'/')) {
        return true;
    }
    if starts_with_ascii_ci(bytes, b"file://") {
        return true;
    }
    bytes.first() == Some(&b'/') && UNIX_HOST_ROOTS.iter().any(|r| starts_with_ascii_ci(bytes, r.as_bytes()))
}

fn has_file_extension(tok: &[u8]) -> bool {
    let Some(dot) = tok.iter().rposition(|&b| b == b'.') else {
        return false;
    };
    let ext = &tok[dot + 1..];
    dot > 0 && (1..=6).contains(&ext.len()) && ext.iter().all(u8::is_ascii_alphanumeric)
}

/// Advances from `start` to the end of the path beginning at `match_start`, continuing through
/// spaces inside directory or file names (such as `D:\My Projects\My Docs\shot.png` or
/// quoted paths) without swallowing adjacent prose (`... and D:\...`).
fn scan_path_end(bytes: &[u8], start: usize, match_start: usize) -> usize {
    let mut j = start;
    while j < bytes.len() && is_path_cont(bytes[j]) {
        j += 1;
    }
    // Quoted path (`"D:\My Projects\my file"`): continue through spaces until the matching
    // closing quote (or newline/carriage-return), as long as no prose-connected second root appears.
    if match_start > 0 && matches!(bytes[match_start - 1], b'"' | b'\'' | b'`') {
        let quote = bytes[match_start - 1];
        let mut k = j;
        while k < bytes.len() && bytes[k] != quote && bytes[k] != b'\n' && bytes[k] != b'\r' {
            if bytes[k] == b' ' {
                let mut ns = k;
                while ns < bytes.len() && bytes[ns] == b' ' {
                    ns += 1;
                }
                let mut ne = ns;
                while ne < bytes.len() && is_path_cont(bytes[ne]) && bytes[ne] != quote {
                    ne += 1;
                }
                let next_tok = &bytes[ns..ne];
                if next_tok.is_empty() || starts_new_path_root(next_tok) {
                    break;
                }
                if is_prose_stopword(next_tok) {
                    // Stop if the prose word is followed by another path root.
                    let mut after = ne;
                    while after < bytes.len() && bytes[after] == b' ' {
                        after += 1;
                    }
                    if starts_new_path_root(&bytes[after..]) {
                        break;
                    }
                }
                k = ne;
            } else {
                k += 1;
            }
        }
        return k;
    }
    // Unquoted path: consume space-separated continuations when lookahead reaches another path
    // separator (`\` or `/`) or a final filename with extension. Stopwords inside spaced directory
    // names (e.g. `C:\Games\Legend of Zelda\shot.png`) are allowed through ONLY when the current
    // segment does not already end on a file extension and the path's own separator appears later
    // in the lookahead window without crossing a new path root.
    let uses_backslash = bytes[match_start..j].contains(&b'\\');
    loop {
        if j >= bytes.len() || bytes[j] != b' ' {
            break;
        }
        // Check whether the current tail segment already ends with a file extension (e.g. `shot.png`).
        let tail_start = bytes[match_start..j]
            .iter()
            .rposition(|&b| b == b'\\' || b == b'/' || b == b' ')
            .map_or(match_start, |p| match_start + p + 1);
        let tail_has_ext = has_file_extension(&bytes[tail_start..j]);

        let mut probe = j;
        let mut matched_end: Option<usize> = None;
        let mut saw_stopword = false;
        for step in 0..6 {
            while probe < bytes.len() && bytes[probe] == b' ' {
                probe += 1;
            }
            if probe >= bytes.len() || !is_path_cont(bytes[probe]) {
                break;
            }
            let tok_start = probe;
            while probe < bytes.len() && is_path_cont(bytes[probe]) {
                probe += 1;
            }
            let tok = &bytes[tok_start..probe];
            if starts_new_path_root(tok) {
                break;
            }
            if is_prose_stopword(tok) {
                if tail_has_ext {
                    break;
                }
                saw_stopword = true;
                continue;
            }
            let has_matching_sep = if uses_backslash {
                tok.contains(&b'\\')
            } else {
                tok.contains(&b'/') || tok.contains(&b'\\')
            };
            if has_matching_sep {
                matched_end = Some(probe);
                break;
            }
            if !saw_stopword && (tok.contains(&b'\\') || tok.contains(&b'/')) {
                matched_end = Some(probe);
                break;
            }
            if !saw_stopword && step == 0 && has_file_extension(tok) {
                matched_end = Some(probe);
                break;
            }
        }
        match matched_end {
            Some(next_j) => j = next_j,
            None => break,
        }
    }
    j
}

fn scrub_generic_absolute_paths(input: &str) -> String {
    let bytes = input.as_bytes();
    let mut out = String::with_capacity(input.len());
    let mut i = 0;
    while i < bytes.len() {
        // file:// URI (e.g. file:///D:/work/..., file:///tmp/..., file://host/share/...)
        if is_boundary_before(bytes, i) && starts_with_ascii_ci(&bytes[i..], b"file://") {
            let j = scan_path_end(bytes, i + 7, i);
            out.push_str(REDACTED_HOST_PATH);
            i = j;
            continue;
        }
        // UNC or Windows verbatim prefix: \\host\share... or \\?\C:\...
        if i + 2 < bytes.len()
            && bytes[i] == b'\\'
            && bytes[i + 1] == b'\\'
            && is_boundary_before(bytes, i)
            && (bytes[i + 2].is_ascii_alphanumeric() || matches!(bytes[i + 2], b'?' | b'.'))
        {
            let j = scan_path_end(bytes, i + 2, i);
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
            let j = scan_path_end(bytes, i + 2, i);
            if bytes[i + 2..j].contains(&b'/') {
                out.push_str(REDACTED_HOST_PATH);
                i = j;
                continue;
            }
        }
        // Windows drive letter path: C:\... or D:/... (including glued CLI flags like -IC:\...).
        if i + 2 < bytes.len()
            && bytes[i].is_ascii_alphabetic()
            && bytes[i + 1] == b':'
            && (bytes[i + 2] == b'\\' || bytes[i + 2] == b'/')
            && (is_boundary_before(bytes, i) || is_flag_path_prefix(bytes, i))
        {
            let j = scan_path_end(bytes, i + 3, i);
            out.push_str(REDACTED_HOST_PATH);
            i = j;
            continue;
        }
        // Known Unix host root prefixes (/home/..., /Users/..., /tmp/..., /var/..., /etc/..., etc.),
        // matched case-insensitively.
        if bytes[i] == b'/' && (is_boundary_before(bytes, i) || is_flag_path_prefix(bytes, i)) {
            let tail = &bytes[i..];
            if let Some(root) = UNIX_HOST_ROOTS.iter().find(|&&r| starts_with_ascii_ci(tail, r.as_bytes())) {
                let j = scan_path_end(bytes, i + root.len(), i);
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

/// Recursively scrubs host filesystem paths from every object key and string value inside `val`.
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
            for (k, v) in pairs {
                let scrubbed_k = scrub_host_paths(k, roots);
                if scrubbed_k != *k {
                    *k = scrubbed_k;
                }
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
    pub owner_key: String,
    pub mime_type: String,
    pub label: String,
    pub data: Vec<u8>,
}

#[derive(Default)]
struct RegistryInner {
    map: BTreeMap<String, Artifact>,
    order: VecDeque<String>,
    total_bytes: usize,
    owner_counts: BTreeMap<String, usize>,
    owner_bytes: BTreeMap<String, usize>,
    fallback_seq: u64,
}

impl RegistryInner {
    fn remove_handle(&mut self, handle: &str) {
        if let Some(removed) = self.map.remove(handle) {
            self.total_bytes = self.total_bytes.saturating_sub(removed.data.len());
            if let Some(cnt) = self.owner_counts.get_mut(&removed.owner_key) {
                *cnt = cnt.saturating_sub(1);
                if *cnt == 0 {
                    self.owner_counts.remove(&removed.owner_key);
                }
            }
            if let Some(bytes) = self.owner_bytes.get_mut(&removed.owner_key) {
                *bytes = bytes.saturating_sub(removed.data.len());
                if *bytes == 0 {
                    self.owner_bytes.remove(&removed.owner_key);
                }
            }
        }
        if let Some(pos) = self.order.iter().position(|h| h == handle) {
            self.order.remove(pos);
        }
    }

    fn evict_oldest_of(&mut self, owner_key: &str) -> bool {
        let target = self
            .order
            .iter()
            .find(|h| self.map.get(h.as_str()).is_some_and(|a| a.owner_key == owner_key))
            .cloned();
        if let Some(h) = target {
            self.remove_handle(&h);
            true
        } else {
            false
        }
    }
}

/// Bounded in-memory registry mapping opaque handles (`art_<16-hex>`) to read-only capture/export
/// payloads scoped to the owning tenant (`token:<id>` or `session:<id>`) so remote agents can
/// fetch their own bytes via `artifact_read` without seeing host paths or another tenant's data.
#[derive(Clone)]
pub struct ArtifactRegistry {
    inner: Arc<Mutex<RegistryInner>>,
    max_handles: usize,
    max_total_bytes: usize,
    max_per_owner: usize,
    max_bytes_per_owner: usize,
}

impl Default for ArtifactRegistry {
    fn default() -> ArtifactRegistry {
        ArtifactRegistry::new()
    }
}

impl ArtifactRegistry {
    pub fn new() -> ArtifactRegistry {
        ArtifactRegistry::with_owner_limits(
            MAX_ARTIFACTS,
            MAX_ARTIFACT_TOTAL_BYTES,
            MAX_PER_OWNER,
            MAX_BYTES_PER_OWNER,
        )
    }

    pub fn with_limits(max_handles: usize, max_total_bytes: usize) -> ArtifactRegistry {
        ArtifactRegistry::with_owner_limits(
            max_handles,
            max_total_bytes,
            max_handles.clamp(1, MAX_PER_OWNER),
            max_total_bytes.clamp(1, MAX_BYTES_PER_OWNER),
        )
    }

    pub fn with_owner_limits(
        max_handles: usize,
        max_total_bytes: usize,
        max_per_owner: usize,
        max_bytes_per_owner: usize,
    ) -> ArtifactRegistry {
        ArtifactRegistry {
            inner: Arc::new(Mutex::new(RegistryInner::default())),
            max_handles: max_handles.max(1),
            max_total_bytes: max_total_bytes.max(1),
            max_per_owner: max_per_owner.max(1),
            max_bytes_per_owner: max_bytes_per_owner.max(1),
        }
    }

    fn lock(&self) -> MutexGuard<'_, RegistryInner> {
        self.inner.lock().unwrap_or_else(|e| e.into_inner())
    }

    /// Stores `data` bound to `owner_key` under a fresh opaque `art_<16-hex>` handle, enforcing
    /// both per-owner (`MAX_PER_OWNER`, `MAX_BYTES_PER_OWNER`) and global (`MAX_ARTIFACTS`,
    /// `MAX_ARTIFACT_TOTAL_BYTES`) LRU eviction caps.
    pub fn put_for(
        &self,
        owner_key: impl Into<String>,
        mime_type: impl Into<String>,
        label: impl Into<String>,
        data: Vec<u8>,
    ) -> Result<String, String> {
        let cap = self.max_bytes_per_owner.min(self.max_total_bytes);
        if data.len() > cap {
            return Err(format!(
                "artifact of {} bytes exceeds the {cap}-byte artifact store ceiling",
                data.len(),
            ));
        }
        let owner_key = owner_key.into();
        let mut inner = self.lock();
        let handle = next_handle(&mut inner);
        // Evict oldest entries belonging to this owner first to enforce per-owner quotas without
        // penalizing other tenants.
        while inner.owner_counts.get(&owner_key).copied().unwrap_or(0) >= self.max_per_owner
            || inner
                .owner_bytes
                .get(&owner_key)
                .copied()
                .unwrap_or(0)
                .saturating_add(data.len())
                > self.max_bytes_per_owner
        {
            if !inner.evict_oldest_of(&owner_key) {
                break;
            }
        }
        // Enforce global ceilings.
        while inner.map.len() >= self.max_handles
            || inner.total_bytes.saturating_add(data.len()) > self.max_total_bytes
        {
            let Some(oldest) = inner.order.front().cloned() else { break };
            inner.remove_handle(&oldest);
        }
        let len = data.len();
        inner.total_bytes = inner.total_bytes.saturating_add(len);
        *inner.owner_counts.entry(owner_key.clone()).or_insert(0) += 1;
        *inner.owner_bytes.entry(owner_key.clone()).or_insert(0) += len;
        inner.order.push_back(handle.clone());
        inner.map.insert(
            handle.clone(),
            Artifact {
                handle: handle.clone(),
                owner_key,
                mime_type: mime_type.into(),
                label: label.into(),
                data,
            },
        );
        Ok(handle)
    }

    /// Reads an artifact by opaque handle ONLY if it belongs to `owner_key`, updating LRU order.
    pub fn get_for(&self, owner_key: &str, handle: &str) -> Option<Artifact> {
        let mut inner = self.lock();
        let art = inner.map.get(handle)?;
        if art.owner_key != owner_key {
            return None;
        }
        let art = art.clone();
        if let Some(pos) = inner.order.iter().position(|h| h == handle) {
            inner.order.remove(pos);
            inner.order.push_back(handle.to_owned());
        }
        Some(art)
    }

    /// Convenience wrapper storing under the default owner bucket (tests / single-tenant callers).
    pub fn put(
        &self,
        mime_type: impl Into<String>,
        label: impl Into<String>,
        data: Vec<u8>,
    ) -> Result<String, String> {
        self.put_for("default", mime_type, label, data)
    }

    /// Convenience wrapper reading from the default owner bucket.
    pub fn get(&self, handle: &str) -> Option<Artifact> {
        self.get_for("default", handle)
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

    pub fn owner_len(&self, owner_key: &str) -> usize {
        self.lock().owner_counts.get(owner_key).copied().unwrap_or(0)
    }

    pub fn owner_bytes(&self, owner_key: &str) -> usize {
        self.lock().owner_bytes.get(owner_key).copied().unwrap_or(0)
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

    #[test]
    fn scrubs_file_uris_spaces_case_insensitive_unix_roots_and_json_keys() {
        let roots = vec![PathBuf::from(r"C:\Users\Alice Smith\My Project")]; // private-scan: allow
        let input = r#"file:///C:/Users/Alice Smith/My Project/captures/shot.png and FILE:///home/alice/secret.txt and c:\users\alice smith\my project\a.json and /USERS/bob/key and /Library/Caches/x and /Applications/App/bin and /System/Library/Core and /run/user/1000/sock and /nix/store/abc-pkg; keep /slab/stones/ward_01"#; // private-scan: allow
        let scrubbed = scrub_host_paths(input, &roots);
        assert!(!scrubbed.contains("file://") && !scrubbed.contains("FILE://"), "{scrubbed}");
        assert!(!scrubbed.contains("Alice") && !scrubbed.contains("Smith"), "{scrubbed}");
        assert!(!scrubbed.contains("alice") && !scrubbed.contains("bob"), "{scrubbed}");
        assert!(!scrubbed.contains("/Library/") && !scrubbed.contains("/Applications/") && !scrubbed.contains("/System/") && !scrubbed.contains("/run/") && !scrubbed.contains("/nix/"), "{scrubbed}");
        assert!(scrubbed.contains("/slab/stones/ward_01"), "{scrubbed}");

        let mut j = Json::obj([
            (r"C:\Users\Alice Smith\My Project\file.png", Json::from("file:///home/alice/x.json")), // private-scan: allow
            ("entity", Json::from("/courtyard/gate")),
        ]);
        scrub_json(&mut j, &roots);
        let serialized = j.to_string();
        assert!(!serialized.contains("Alice") && !serialized.contains("file://") && !serialized.contains("alice"), "{serialized}");
        assert!(serialized.contains("/courtyard/gate"), "{serialized}");
    }

    #[test]
    fn artifact_registry_isolates_tenants_and_enforces_per_owner_caps() {
        let reg = ArtifactRegistry::with_owner_limits(6, 100, 2, 40);
        let a1 = reg.put_for("token:aaa", "image/png", "a1", vec![1u8; 20]).unwrap();
        let a2 = reg.put_for("token:aaa", "image/png", "a2", vec![2u8; 20]).unwrap();
        let b1 = reg.put_for("token:bbb", "image/png", "b1", vec![3u8; 20]).unwrap();

        // Cross-tenant access returns None.
        assert!(reg.get_for("token:bbb", &a1).is_none());
        assert!(reg.get_for("token:aaa", &b1).is_none());
        assert_eq!(reg.get_for("token:aaa", &a1).unwrap().data, vec![1u8; 20]);

        // Third artifact for token:aaa evicts token:aaa's oldest (a2, since a1 was touched),
        // without touching token:bbb's artifact.
        let a3 = reg.put_for("token:aaa", "image/png", "a3", vec![4u8; 20]).unwrap();
        assert_eq!(reg.owner_len("token:aaa"), 2);
        assert_eq!(reg.owner_bytes("token:aaa"), 40);
        assert!(reg.get_for("token:aaa", &a2).is_none());
        assert!(reg.get_for("token:aaa", &a1).is_some());
        assert!(reg.get_for("token:aaa", &a3).is_some());
        assert!(reg.get_for("token:bbb", &b1).is_some());
    }

    #[test]
    fn scrubs_multibyte_utf8_prefix_without_char_boundary_panic() {
        let roots = vec![PathBuf::from(r"C:\Proj")];
        // 9 bytes of multi-byte UTF-8 before C:\Proj so match_start - 8 and match_start - 7
        // both land inside a 2-byte UTF-8 character (`é`).
        let input = "éaéééC:\\Proj\\a.txt";
        let scrubbed = scrub_host_paths(input, &roots);
        assert_eq!(scrubbed, format!("éaééé{REDACTED_HOST_PATH}"));

        let uri_input = "éaéééfile:///C:\\Proj\\a.txt";
        let scrubbed_uri = scrub_host_paths(uri_input, &roots);
        assert_eq!(scrubbed_uri, format!("éaééé{REDACTED_HOST_PATH}"));
    }

    #[test]
    fn scrubs_boundary_punctuation_stopwords_in_spaced_paths_and_extra_unix_roots() {
        let roots = vec![PathBuf::from(r"D:\CustomRoot")];
        // `@`, `-`, `<`, `>`, `=` and glued `-I` flags before paths must scrub cleanly.
        let input = r#"@C:\Users\alice\argfile.txt --manifest-path=C:\Users\alice\Cargo.toml <C:\Users\alice\in.txt> -C:\Users\alice\dash.txt -IC:\Users\alice\inc @D:\CustomRoot\x.json"#; // private-scan: allow
        let scrubbed = scrub_host_paths(input, &roots);
        assert!(!scrubbed.contains("alice"), "{scrubbed}");
        assert!(!scrubbed.contains("CustomRoot"), "{scrubbed}");
        assert!(!scrubbed.contains("argfile"), "{scrubbed}");

        // Stopwords inside spaced directory names must not leak the remainder of the path,
        // while adjacent prose after a completed file path is preserved.
        let spaced = r#"Failed reading C:\Games\Legend of Zelda\shot.png and D:\Other\out.png in assets/models/wall.json"#;
        let scrubbed_spaced = scrub_host_paths(spaced, &[]);
        assert!(!scrubbed_spaced.contains("Zelda"), "{scrubbed_spaced}");
        assert!(!scrubbed_spaced.contains("Other"), "{scrubbed_spaced}");
        assert!(scrubbed_spaced.contains("and <host-path> in assets/models/wall.json"), "{scrubbed_spaced}");

        // Additional Unix host roots (`/app/`, `/workspace/`, `/data/`) are scrubbed.
        let unix = "err in /app/secret.toml and /workspace/proj/x.rs and /data/db.bin; keep /world/hero";
        let scrubbed_unix = scrub_host_paths(unix, &[]);
        assert!(!scrubbed_unix.contains("/app/") && !scrubbed_unix.contains("/workspace/") && !scrubbed_unix.contains("/data/"), "{scrubbed_unix}");
        assert!(scrubbed_unix.contains("/world/hero"), "{scrubbed_unix}");
    }
}
