//! Per-token deterministic token-bucket rate limiter and quota tracker (docs/design/CLOUD_SWARMS.md).
//!
//! Enforced on connection threads before dispatching into the engine queue so a flooding token
//! is turned away cheaply without occupying engine-thread slots. Memory is bounded by
//! [`MAX_IDENTITIES`]: when full, the oldest idle identity (`in_flight == 0`) is evicted.

use specula_core::Json;
use specula_protocol::RateLimits;
use std::collections::BTreeMap;
use std::sync::{Arc, Mutex, MutexGuard};
use std::time::Instant;

/// Maximum tracked token identities in memory.
pub const MAX_IDENTITIES: usize = 1024;

/// What kind of work a tool call performs for per-minute quota buckets.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct CallCost {
    /// Request payload size in bytes.
    pub request_bytes: u64,
    /// True for GPU / image capture tools (`sight_*`, `studio_sheet`, `window_view`, ...).
    pub is_capture: bool,
    /// True for mutating world/project write tools.
    pub is_write: bool,
}

/// Structured refusal returned when a per-token rate limit or quota is exceeded.
#[derive(Clone, Debug, PartialEq)]
pub struct RateLimitError {
    pub limit: &'static str,
    pub retry_after_s: f64,
    pub message: String,
}

impl RateLimitError {
    /// Formats as `{ "error": "rate_limited", "limit": ..., "retry_after_s": ..., "message": ... }`.
    pub fn to_json(&self) -> Json {
        let retry = (self.retry_after_s.max(0.0) * 1000.0).round() / 1000.0;
        Json::obj([
            ("error", Json::from("rate_limited")),
            ("limit", Json::from(self.limit)),
            ("retry_after_s", Json::from(retry)),
            ("message", Json::from(self.message.as_str())),
        ])
    }
}

/// Deterministic floating-point token bucket.
#[derive(Clone, Debug)]
struct Bucket {
    tokens: f64,
    capacity: f64,
    rate_per_sec: f64,
    last_s: f64,
}

impl Bucket {
    fn new(capacity: f64, rate_per_sec: f64, now_s: f64) -> Bucket {
        Bucket { tokens: capacity, capacity, rate_per_sec, last_s: now_s }
    }

    fn reconfigure(&mut self, capacity: f64, rate_per_sec: f64, now_s: f64) {
        self.refill(now_s);
        if (self.capacity - capacity).abs() > f64::EPSILON || (self.rate_per_sec - rate_per_sec).abs() > f64::EPSILON {
            self.capacity = capacity;
            self.rate_per_sec = rate_per_sec;
            if self.tokens > capacity {
                self.tokens = capacity;
            }
        }
    }

    fn refill(&mut self, now_s: f64) {
        let dt = (now_s - self.last_s).max(0.0);
        self.last_s = now_s;
        if dt > 0.0 && self.rate_per_sec > 0.0 {
            self.tokens = (self.tokens + dt * self.rate_per_sec).min(self.capacity);
        }
    }

    fn check(&mut self, cost: f64, now_s: f64) -> Result<(), f64> {
        self.refill(now_s);
        if cost > self.capacity {
            let wait = if self.rate_per_sec > 0.0 {
                ((cost - self.tokens.max(0.0)) / self.rate_per_sec).max(0.01)
            } else {
                60.0
            };
            return Err(wait);
        }
        if self.tokens >= cost {
            Ok(())
        } else if self.rate_per_sec > 0.0 {
            Err(((cost - self.tokens) / self.rate_per_sec).max(0.01))
        } else {
            Err(60.0)
        }
    }

    fn take(&mut self, cost: f64, now_s: f64) {
        self.refill(now_s);
        self.tokens = (self.tokens - cost).max(0.0);
    }

    fn take_debt(&mut self, cost: f64, now_s: f64) {
        self.refill(now_s);
        self.tokens = (self.tokens - cost).max(-self.capacity);
    }
}

#[derive(Clone, Debug)]
struct Entry {
    calls: Bucket,
    bytes: Bucket,
    captures: Bucket,
    writes: Bucket,
    in_flight: u32,
    disk_bytes_used: u64,
    last_seen_s: f64,
}

impl Entry {
    fn new(limits: &RateLimits, now_s: f64) -> Entry {
        let calls_cap = f64::from(limits.calls_per_sec.max(1));
        let bytes_cap = (limits.bytes_per_min as f64).max(1.0);
        let cap_cap = f64::from(limits.captures_per_min.max(1));
        let write_cap = f64::from(limits.write_ops_per_min.max(1));
        Entry {
            calls: Bucket::new(calls_cap, calls_cap, now_s),
            bytes: Bucket::new(bytes_cap, bytes_cap / 60.0, now_s),
            captures: Bucket::new(cap_cap, cap_cap / 60.0, now_s),
            writes: Bucket::new(write_cap, write_cap / 60.0, now_s),
            in_flight: 0,
            disk_bytes_used: 0,
            last_seen_s: now_s,
        }
    }

    fn sync_limits(&mut self, limits: &RateLimits, now_s: f64) {
        if limits.calls_per_sec > 0 {
            let v = f64::from(limits.calls_per_sec);
            self.calls.reconfigure(v, v, now_s);
        }
        if limits.bytes_per_min > 0 {
            let v = limits.bytes_per_min as f64;
            self.bytes.reconfigure(v, v / 60.0, now_s);
        }
        if limits.captures_per_min > 0 {
            let v = f64::from(limits.captures_per_min);
            self.captures.reconfigure(v, v / 60.0, now_s);
        }
        if limits.write_ops_per_min > 0 {
            let v = f64::from(limits.write_ops_per_min);
            self.writes.reconfigure(v, v / 60.0, now_s);
        }
        self.last_seen_s = now_s;
    }
}

struct Inner {
    epoch: Instant,
    identities: BTreeMap<String, Entry>,
}

impl Inner {
    fn evict_if_full(&mut self, incoming: &str) {
        if self.identities.len() < MAX_IDENTITIES || self.identities.contains_key(incoming) {
            return;
        }
        // Prefer evicting the oldest idle identity (`in_flight == 0`); if all are busy, drop oldest.
        let victim = self
            .identities
            .iter()
            .filter(|(_, e)| e.in_flight == 0)
            .min_by(|a, b| a.1.last_seen_s.total_cmp(&b.1.last_seen_s))
            .or_else(|| {
                self.identities
                    .iter()
                    .min_by(|a, b| a.1.last_seen_s.total_cmp(&b.1.last_seen_s))
            })
            .map(|(k, _)| k.clone());
        if let Some(k) = victim {
            self.identities.remove(&k);
        }
    }
}

/// Thread-safe, bounded per-token rate limiter and quota store.
#[derive(Clone)]
pub struct RateLimiter {
    inner: Arc<Mutex<Inner>>,
}

impl Default for RateLimiter {
    fn default() -> RateLimiter {
        RateLimiter::new()
    }
}

/// RAII guard that releases an identity's `in_flight` slot when dropped (even on panic).
pub struct InFlightGuard {
    limiter: RateLimiter,
    identity: String,
    active: bool,
}

impl Drop for InFlightGuard {
    fn drop(&mut self) {
        if self.active {
            let mut inner = self.limiter.lock();
            if let Some(entry) = inner.identities.get_mut(&self.identity) {
                entry.in_flight = entry.in_flight.saturating_sub(1);
            }
        }
    }
}

impl RateLimiter {
    pub fn new() -> RateLimiter {
        RateLimiter {
            inner: Arc::new(Mutex::new(Inner {
                epoch: Instant::now(),
                identities: BTreeMap::new(),
            })),
        }
    }

    fn lock(&self) -> MutexGuard<'_, Inner> {
        self.inner.lock().unwrap_or_else(|e| e.into_inner())
    }

    fn now_s(&self) -> f64 {
        self.lock().epoch.elapsed().as_secs_f64()
    }

    /// Checks and acquires per-token limits at the current monotonic clock time.
    pub fn acquire(
        &self,
        identity: &str,
        limits: &RateLimits,
        cost: CallCost,
    ) -> Result<InFlightGuard, RateLimitError> {
        let now_s = self.now_s();
        self.acquire_at(identity, limits, cost, now_s)
    }

    /// Deterministic variant of [`RateLimiter::acquire`] with an explicit timestamp in seconds.
    pub fn acquire_at(
        &self,
        identity: &str,
        limits: &RateLimits,
        cost: CallCost,
        now_s: f64,
    ) -> Result<InFlightGuard, RateLimitError> {
        if limits.is_unlimited() {
            return Ok(InFlightGuard {
                limiter: self.clone(),
                identity: identity.to_owned(),
                active: false,
            });
        }
        let mut inner = self.lock();
        inner.evict_if_full(identity);
        let entry = inner
            .identities
            .entry(identity.to_owned())
            .or_insert_with(|| Entry::new(limits, now_s));
        entry.sync_limits(limits, now_s);

        // 1. Concurrency cap (`max_in_flight`).
        if limits.max_in_flight > 0 && entry.in_flight >= limits.max_in_flight {
            return Err(RateLimitError {
                limit: "max_in_flight",
                retry_after_s: 0.25,
                message: format!(
                    "token already has {} in-flight call(s) (limit: {}); wait for an active call to finish",
                    entry.in_flight, limits.max_in_flight
                ),
            });
        }
        // 2. Calls per second.
        if limits.calls_per_sec > 0 {
            if let Err(retry) = entry.calls.check(1.0, now_s) {
                return Err(RateLimitError {
                    limit: "calls_per_sec",
                    retry_after_s: retry,
                    message: format!(
                        "token exceeded {} call(s)/sec limit; retry after {:.2} s",
                        limits.calls_per_sec, retry
                    ),
                });
            }
        }
        // 3. Payload bytes per minute (request side checked up front).
        if limits.bytes_per_min > 0 && cost.request_bytes > 0 {
            if let Err(retry) = entry.bytes.check(cost.request_bytes as f64, now_s) {
                return Err(RateLimitError {
                    limit: "bytes_per_min",
                    retry_after_s: retry,
                    message: format!(
                        "token exceeded {} bytes/min payload budget; retry after {:.2} s",
                        limits.bytes_per_min, retry
                    ),
                });
            }
        }
        // 4. Captures per minute.
        if limits.captures_per_min > 0 && cost.is_capture {
            if let Err(retry) = entry.captures.check(1.0, now_s) {
                return Err(RateLimitError {
                    limit: "captures_per_min",
                    retry_after_s: retry,
                    message: format!(
                        "token exceeded {} capture(s)/min limit; retry after {:.2} s",
                        limits.captures_per_min, retry
                    ),
                });
            }
        }
        // 5. Write ops per minute.
        if limits.write_ops_per_min > 0 && cost.is_write {
            if let Err(retry) = entry.writes.check(1.0, now_s) {
                return Err(RateLimitError {
                    limit: "write_ops_per_min",
                    retry_after_s: retry,
                    message: format!(
                        "token exceeded {} write op(s)/min limit; retry after {:.2} s",
                        limits.write_ops_per_min, retry
                    ),
                });
            }
        }

        // All checks passed: commit deductions atomically.
        if limits.calls_per_sec > 0 {
            entry.calls.take(1.0, now_s);
        }
        if limits.bytes_per_min > 0 && cost.request_bytes > 0 {
            entry.bytes.take(cost.request_bytes as f64, now_s);
        }
        if limits.captures_per_min > 0 && cost.is_capture {
            entry.captures.take(1.0, now_s);
        }
        if limits.write_ops_per_min > 0 && cost.is_write {
            entry.writes.take(1.0, now_s);
        }
        entry.in_flight += 1;
        Ok(InFlightGuard {
            limiter: self.clone(),
            identity: identity.to_owned(),
            active: true,
        })
    }

    /// Charges response bytes to the token's `bytes_per_min` bucket after a call finishes.
    pub fn record_response_bytes(&self, identity: &str, limits: &RateLimits, bytes: u64) {
        if limits.bytes_per_min == 0 || bytes == 0 {
            return;
        }
        let now_s = self.now_s();
        self.record_response_bytes_at(identity, limits, bytes, now_s);
    }

    pub fn record_response_bytes_at(&self, identity: &str, limits: &RateLimits, bytes: u64, now_s: f64) {
        if limits.bytes_per_min == 0 || bytes == 0 {
            return;
        }
        let mut inner = self.lock();
        if let Some(entry) = inner.identities.get_mut(identity) {
            entry.sync_limits(limits, now_s);
            entry.bytes.take_debt(bytes as f64, now_s);
        }
    }

    /// Records post-call disk/artifact bytes written by `identity` against `limits.disk_quota_mb`.
    pub fn record_disk_bytes(&self, identity: &str, limits: &RateLimits, bytes: u64) {
        if limits.disk_quota_mb == 0 || bytes == 0 {
            return;
        }
        let now_s = self.now_s();
        let mut inner = self.lock();
        inner.evict_if_full(identity);
        let entry = inner
            .identities
            .entry(identity.to_owned())
            .or_insert_with(|| Entry::new(limits, now_s));
        entry.last_seen_s = now_s;
        entry.disk_bytes_used = entry.disk_bytes_used.saturating_add(bytes);
    }

    /// Checks and records cumulative disk/artifact bytes written by `identity` against
    /// `limits.disk_quota_mb` (`0` = unlimited).
    pub fn charge_disk_bytes(&self, identity: &str, limits: &RateLimits, bytes: u64) -> Result<u64, RateLimitError> {
        let now_s = self.now_s();
        self.charge_disk_bytes_at(identity, limits, bytes, now_s)
    }

    pub fn charge_disk_bytes_at(
        &self,
        identity: &str,
        limits: &RateLimits,
        bytes: u64,
        now_s: f64,
    ) -> Result<u64, RateLimitError> {
        if limits.disk_quota_mb == 0 {
            return Ok(0);
        }
        let quota_bytes = limits.disk_quota_mb.saturating_mul(1024 * 1024);
        let mut inner = self.lock();
        inner.evict_if_full(identity);
        let entry = inner
            .identities
            .entry(identity.to_owned())
            .or_insert_with(|| Entry::new(limits, now_s));
        entry.last_seen_s = now_s;
        let next = entry.disk_bytes_used.saturating_add(bytes);
        if next > quota_bytes {
            return Err(RateLimitError {
                limit: "disk_quota_mb",
                retry_after_s: 60.0,
                message: format!(
                    "token disk quota exceeded ({} bytes used + {} requested > {} MiB quota)",
                    entry.disk_bytes_used, bytes, limits.disk_quota_mb
                ),
            });
        }
        entry.disk_bytes_used = next;
        Ok(next)
    }

    /// Number of identities currently tracked (always `<= MAX_IDENTITIES`).
    pub fn tracked_identities(&self) -> usize {
        self.lock().identities.len()
    }
}

/// Minimum bytes charged per disk-writing tool call so small commands (e.g. `world_save {}`)
/// still count honestly against `disk_quota_mb`.
pub const MIN_DISK_WRITE_CHARGE: u64 = 4096;

/// Whether `tool` counts as a GPU/image capture for `captures_per_min`.
pub fn is_capture_tool(tool: &str) -> bool {
    tool.starts_with("sight_")
        || matches!(
            tool,
            "window_view"
                | "studio_stage"
                | "studio_sheet"
                | "studio_lineup"
                | "studio_compare"
                | "studio_check"
                | "review_capture"
                | "anim_filmstrip"
                | "vfx_preview"
                | "ui_frame"
                | "timeline_preview"
                | "sprite_bake"
                | "perf_light"
                | "gallery_create"
                | "gallery_round"
                | "gi_bake"
                | "asset_sight"
        )
}

/// Whether `tool` writes persistent/capture/export files on disk for `disk_quota_mb`.
pub fn is_disk_write_tool(tool: &str) -> bool {
    tool.starts_with("procgen_")
        || crate::ledger::is_disk_write_tool(tool)
        || matches!(
            tool,
            "world_save"
                | "save_write"
                | "project_write"
                | "project_patch"
                | "project_upload"
                | "model_export"
                | "perf_capture"
                | "desync_trace"
                | "lex_export"
                | "sprite_bake"
                | "asset_sight"
                | "asset_export_ir"
                | "exemplar_take"
                | "sight_aov"
                | "sight_seam_cone"
                | "sight_contour"
                | "sight_lod_diff"
                | "sight_temporal"
        )
}

/// Whether `tool` with `args` writes persistent/capture/export files on disk for `disk_quota_mb`
/// (including `playtest_run` carrying `record`, `path`, or `replay`, `sight_stream` open/sync/diff,
/// and `sight_measure` with `mode == "spec_check"`).
pub fn is_disk_write_call(tool: &str, args: &Json) -> bool {
    is_disk_write_tool(tool)
        || (tool == "playtest_run"
            && ["record", "path", "replay"]
                .iter()
                .any(|k| args.get(k).is_some_and(|v| !v.is_null())))
        || (tool == "sight_stream"
            && matches!(args.get("action").and_then(Json::as_str), Some("open" | "sync" | "diff")))
        || (tool == "sight_measure"
            && args.get("mode").and_then(Json::as_str) == Some("spec_check"))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn enforces_calls_per_sec_and_refills_deterministically() {
        let rl = RateLimiter::new();
        let limits = RateLimits { calls_per_sec: 2, ..Default::default() };
        let g1 = rl.acquire_at("tok-1", &limits, CallCost::default(), 0.0).unwrap();
        let g2 = rl.acquire_at("tok-1", &limits, CallCost::default(), 0.0).unwrap();
        drop((g1, g2));
        let err = rl.acquire_at("tok-1", &limits, CallCost::default(), 0.0).err().unwrap();
        assert_eq!(err.limit, "calls_per_sec");
        assert!(err.retry_after_s > 0.0);
        let j = err.to_json();
        assert_eq!(j.get("error").and_then(Json::as_str), Some("rate_limited"));
        assert_eq!(j.get("limit").and_then(Json::as_str), Some("calls_per_sec"));

        // Half a second later at 2 calls/sec -> 1 token refilled.
        let g3 = rl.acquire_at("tok-1", &limits, CallCost::default(), 0.5).unwrap();
        drop(g3);
        assert!(rl.acquire_at("tok-1", &limits, CallCost::default(), 0.5).is_err());
    }

    #[test]
    fn enforces_in_flight_concurrency_and_releases_on_drop() {
        let rl = RateLimiter::new();
        let limits = RateLimits { max_in_flight: 2, ..Default::default() };
        let g1 = rl.acquire_at("tok-a", &limits, CallCost::default(), 1.0).unwrap();
        let g2 = rl.acquire_at("tok-a", &limits, CallCost::default(), 1.0).unwrap();
        let err = rl.acquire_at("tok-a", &limits, CallCost::default(), 1.0).err().unwrap();
        assert_eq!(err.limit, "max_in_flight");
        drop(g1);
        let g3 = rl.acquire_at("tok-a", &limits, CallCost::default(), 1.0).unwrap();
        drop((g2, g3));
    }

    #[test]
    fn enforces_bytes_captures_writes_and_disk_quotas() {
        let rl = RateLimiter::new();
        let limits = RateLimits {
            bytes_per_min: 1000,
            captures_per_min: 2,
            write_ops_per_min: 1,
            disk_quota_mb: 1,
            ..Default::default()
        };
        // Write ops per minute = 1.
        let g = rl.acquire_at("tok-q", &limits, CallCost { request_bytes: 100, is_capture: false, is_write: true }, 0.0).unwrap();
        drop(g);
        let err = rl.acquire_at("tok-q", &limits, CallCost { request_bytes: 100, is_capture: false, is_write: true }, 0.0).err().unwrap();
        assert_eq!(err.limit, "write_ops_per_min");

        // Captures per minute = 2.
        for _ in 0..2 {
            let g = rl.acquire_at("tok-q", &limits, CallCost { request_bytes: 50, is_capture: true, is_write: false }, 0.0).unwrap();
            drop(g);
        }
        let err = rl.acquire_at("tok-q", &limits, CallCost { request_bytes: 50, is_capture: true, is_write: false }, 0.0).err().unwrap();
        assert_eq!(err.limit, "captures_per_min");

        // Bytes per minute = 1000 (200 already spent; charge 800 response bytes -> 0 left).
        rl.record_response_bytes_at("tok-q", &limits, 800, 0.0);
        let err = rl.acquire_at("tok-q", &limits, CallCost { request_bytes: 50, is_capture: false, is_write: false }, 0.0).err().unwrap();
        assert_eq!(err.limit, "bytes_per_min");

        // Disk quota = 1 MiB.
        assert!(rl.charge_disk_bytes_at("tok-q", &limits, 600 * 1024, 0.0).is_ok());
        let err = rl.charge_disk_bytes_at("tok-q", &limits, 600 * 1024, 0.0).unwrap_err();
        assert_eq!(err.limit, "disk_quota_mb");
    }

    #[test]
    fn identity_map_remains_bounded() {
        let rl = RateLimiter::new();
        let limits = RateLimits { calls_per_sec: 10, ..Default::default() };
        for i in 0..(MAX_IDENTITIES + 100) {
            let g = rl.acquire_at(&format!("tok-{i}"), &limits, CallCost::default(), i as f64).unwrap();
            drop(g);
        }
        assert_eq!(rl.tracked_identities(), MAX_IDENTITIES);
    }

    #[test]
    fn bytes_per_min_rejects_oversized_request_and_tracks_response_debt() {
        let rl = RateLimiter::new();
        let limits = RateLimits { bytes_per_min: 1000, ..Default::default() };

        // A single request larger than the entire per-minute quota is immediately refused.
        let err = rl
            .acquire_at(
                "tok-big",
                &limits,
                CallCost { request_bytes: 1500, is_capture: false, is_write: false },
                0.0,
            )
            .err()
            .unwrap();
        assert_eq!(err.limit, "bytes_per_min");

        // An oversized response pushes the bucket into negative debt (capped at -capacity),
        // pausing subsequent calls proportionally until the debt refills.
        let g = rl
            .acquire_at(
                "tok-debt",
                &limits,
                CallCost { request_bytes: 100, is_capture: false, is_write: false },
                0.0,
            )
            .unwrap();
        drop(g);
        // Remaining = 900; response of 1900 pushes tokens to -1000 (-capacity).
        rl.record_response_bytes_at("tok-debt", &limits, 1900, 0.0);
        // After 30 seconds (half a minute = 500 bytes refilled), tokens = -500 -> still refused!
        let err = rl
            .acquire_at(
                "tok-debt",
                &limits,
                CallCost { request_bytes: 10, is_capture: false, is_write: false },
                30.0,
            )
            .err()
            .unwrap();
        assert_eq!(err.limit, "bytes_per_min");
        assert!(err.retry_after_s >= 30.0, "retry_after_s={}", err.retry_after_s);
        // After 61 seconds (1016.67 bytes refilled -> tokens = +16.67), a 10-byte call succeeds.
        let g2 = rl
            .acquire_at(
                "tok-debt",
                &limits,
                CallCost { request_bytes: 10, is_capture: false, is_write: false },
                61.0,
            )
            .unwrap();
        drop(g2);
    }

    #[test]
    fn expanded_capture_and_disk_write_tool_classification() {
        for cap in [
            "ui_frame",
            "timeline_preview",
            "sprite_bake",
            "perf_light",
            "studio_stage",
            "studio_lineup",
            "studio_check",
            "gallery_create",
            "gallery_round",
            "gi_bake",
        ] {
            assert!(is_capture_tool(cap), "{cap} must count as a capture tool");
        }
        for dw in [
            "world_save",
            "save_write",
            "project_write",
            "project_upload",
            "model_export",
            "perf_capture",
            "desync_trace",
            "lex_export",
            "sprite_bake",
            "procgen_texture",
            "procgen_terrain",
            "sight_aov",
            "sight_seam_cone",
            "sight_contour",
            "sight_lod_diff",
            "sight_temporal",
        ] {
            assert!(is_disk_write_tool(dw), "{dw} must count as a disk write tool");
        }
        assert!(is_capture_tool("sight_temporal"));
        assert!(is_disk_write_call("sight_stream", &Json::parse(r#"{"action":"diff"}"#).unwrap()));
        assert!(!is_disk_write_call("sight_stream", &Json::parse(r#"{"action":"consensus"}"#).unwrap()));
        assert!(is_disk_write_call("sight_measure", &Json::parse(r#"{"mode":"spec_check"}"#).unwrap()));
        assert!(!is_disk_write_call("sight_measure", &Json::parse(r#"{"mode":"contact_graph"}"#).unwrap()));
    }
}
