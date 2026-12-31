//! Lean 3D Diagnostic Localization & Token-Budgeted Envelope (`diagnostic`).
//!
//! Shared across `specula-sight` passes so every geometric or optical failure localizes directly
//! to `1e-4 m`-rounded 3D world coordinates, signed violation deltas, optional pixel/view/loop
//! tags, and mesh vertex IDs (`<= 180 B` compact JSON per [`SightHotspot`]).
//! Strictly deterministic (`specula_core::dmath`, `BTreeMap`, `#![forbid(unsafe_code)]`).

use std::collections::BTreeMap;

use specula_core::{dmath, Json};

/// Maximum vertex IDs retained per [`SightHotspot`] (edge endpoints or one triangle).
pub const MAX_HOTSPOT_VERTS: usize = 3;

/// Coordinate space in which a Sight pass evaluated geometry.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub enum MeasureSpace { Rest, #[default] Posed, World }

impl MeasureSpace {
    #[inline]
    pub const fn as_str(self) -> &'static str {
        match self { Self::Rest => "rest", Self::Posed => "posed", Self::World => "world" }
    }

    pub fn parse(s: &str) -> Option<Self> {
        match s.trim().to_ascii_lowercase().as_str() {
            "rest" => Some(Self::Rest), "posed" => Some(Self::Posed), "world" => Some(Self::World), _ => None,
        }
    }
}

/// Verbosity tier controlling hotspot count (`1 / 3 / 16`) and default image inclusion.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub enum ResponseMode { Triage, #[default] Compact, Full }

impl ResponseMode {
    #[inline]
    pub const fn as_str(self) -> &'static str {
        match self { Self::Triage => "triage", Self::Compact => "compact", Self::Full => "full" }
    }

    pub fn parse(s: &str) -> Option<Self> {
        match s.trim().to_ascii_lowercase().as_str() {
            "triage" => Some(Self::Triage), "compact" => Some(Self::Compact), "full" => Some(Self::Full), _ => None,
        }
    }

    #[inline]
    pub const fn hotspot_cap(self) -> usize {
        match self { Self::Triage => 1, Self::Compact => 3, Self::Full => 16 }
    }

    #[inline]
    pub const fn default_include_image(self) -> bool { matches!(self, Self::Full) }
}

/// Lean localized diagnostic hotspot (`<= 180 B` compact JSON; no prose `delta_meaning` or
/// speculative `suggested_knob`).
#[derive(Clone, Debug, Default, PartialEq)]
pub struct SightHotspot {
    pub gate: String,
    pub delta: f32,
    pub unit: &'static str,
    pub pos: [f32; 3],
    pub px: Option<[u32; 2]>,
    pub view: Option<String>,
    pub part: String,
    pub loop_tag: Option<String>,
    pub verts: Vec<u32>,
}

impl SightHotspot {
    pub fn new(gate: impl Into<String>, delta: f32, unit: &'static str, pos: [f32; 3], part: impl Into<String>) -> Self {
        Self {
            gate: gate.into(),
            delta: if delta.is_finite() { delta } else { 0.0 },
            unit,
            pos: sanitize_pos(pos),
            px: None,
            view: None,
            part: part.into(),
            loop_tag: None,
            verts: Vec::new(),
        }
    }

    pub fn with_px(mut self, px: [u32; 2]) -> Self { self.px = Some(px); self }

    pub fn with_view(mut self, view: impl Into<String>) -> Self {
        let v = view.into();
        if !v.is_empty() { self.view = Some(v); }
        self
    }

    pub fn with_loop_tag(mut self, tag: impl Into<String>) -> Self {
        let t = tag.into();
        if !t.is_empty() { self.loop_tag = Some(t); }
        self
    }

    pub fn with_verts(mut self, mut verts: Vec<u32>) -> Self {
        verts.truncate(MAX_HOTSPOT_VERTS);
        self.verts = verts;
        self
    }

    /// Serializes to compact [`Json`] (`pos` rounded to `1e-4 m`, omitting empty optional fields).
    pub fn to_json(&self) -> Json {
        let rp = round_pos_1e4(self.pos);
        let mut f: Vec<(&str, Json)> = Vec::with_capacity(9);
        f.push(("gate", Json::from(self.gate.as_str())));
        f.push(("delta", Json::from(round_clean(self.delta, 1000.0))));
        f.push(("unit", Json::from(self.unit)));
        f.push(("pos", Json::arr([Json::from(rp[0]), Json::from(rp[1]), Json::from(rp[2])])));
        if let Some(px) = self.px { f.push(("px", Json::arr([Json::from(px[0]), Json::from(px[1])]))); }
        if let Some(ref v) = self.view { if !v.is_empty() { f.push(("view", Json::from(v.as_str()))); } }
        if !self.part.is_empty() { f.push(("part", Json::from(self.part.as_str()))); }
        if let Some(ref t) = self.loop_tag { if !t.is_empty() { f.push(("loop_tag", Json::from(t.as_str()))); } }
        if !self.verts.is_empty() {
            let n = self.verts.len().min(MAX_HOTSPOT_VERTS);
            f.push(("verts", Json::arr(self.verts[..n].iter().map(|&v| Json::from(v)))));
        }
        Json::obj(f)
    }
}

/// Token-budgeted diagnostic envelope capping hotspots at `K=1` (`Triage`), `K=3` (`Compact`),
/// or `K=16` (`Full`) and tagging the evaluation coordinate space.
#[derive(Clone, Debug, Default, PartialEq)]
pub struct SightDiagnosticEnvelope {
    pub pass: String,
    pub passed: bool,
    pub space: MeasureSpace,
    pub sel_space: Option<MeasureSpace>,
    pub margins: BTreeMap<String, f32>,
    pub hotspots: Vec<SightHotspot>,
    pub image_path: Option<String>,
    pub failures: Vec<String>,
}

impl SightDiagnosticEnvelope {
    pub fn new(pass: impl Into<String>, passed: bool, space: MeasureSpace) -> Self {
        Self { pass: pass.into(), passed, space, ..Default::default() }
    }

    pub fn with_sel_space(mut self, sel: MeasureSpace) -> Self {
        if sel != self.space { self.sel_space = Some(sel); }
        self
    }

    pub fn with_margin(mut self, key: impl Into<String>, value: f32) -> Self {
        if value.is_finite() { self.margins.insert(key.into(), value); }
        self
    }

    pub fn with_hotspots(mut self, mut hotspots: Vec<SightHotspot>) -> Self {
        sort_hotspots(&mut hotspots, ResponseMode::Full.hotspot_cap());
        self.hotspots = hotspots;
        self
    }

    pub fn with_image_path(mut self, path: impl Into<String>) -> Self {
        let p = path.into();
        if !p.is_empty() { self.image_path = Some(p); }
        self
    }

    pub fn with_failures(mut self, failures: Vec<String>) -> Self { self.failures = failures; self }

    pub fn capped_hotspots(&self, mode: ResponseMode) -> &[SightHotspot] {
        &self.hotspots[..mode.hotspot_cap().min(self.hotspots.len())]
    }

    pub fn to_json(&self, mode: ResponseMode) -> Json {
        let mut f: Vec<(&str, Json)> = Vec::with_capacity(8);
        f.push(("pass", Json::from(self.pass.as_str())));
        f.push(("passed", Json::from(self.passed)));
        f.push(("space", Json::from(self.space.as_str())));
        if let Some(ss) = self.sel_space { if ss != self.space { f.push(("sel_space", Json::from(ss.as_str()))); } }
        if mode != ResponseMode::Triage && !self.margins.is_empty() {
            let ms: Vec<(&str, Json)> = self.margins.iter().map(|(k, &v)| (k.as_str(), Json::from(round_clean(v, 1000.0)))).collect();
            f.push(("margins", Json::obj(ms)));
        }
        let capped = self.capped_hotspots(mode);
        if !capped.is_empty() { f.push(("hotspots", Json::arr(capped.iter().map(SightHotspot::to_json)))); }
        if let Some(ref img) = self.image_path { f.push(("image_path", Json::from(img.as_str()))); }
        if !self.failures.is_empty() {
            let fcap = match mode { ResponseMode::Triage => 1, ResponseMode::Compact => 3, ResponseMode::Full => self.failures.len() };
            f.push(("failures", Json::arr(self.failures.iter().take(fcap).map(|s| Json::from(s.as_str())))));
        }
        Json::obj(f)
    }
}

/// Deterministically sorts hotspots by `|delta|` descending and truncates to `cap`.
pub fn sort_hotspots(spots: &mut Vec<SightHotspot>, cap: usize) {
    for h in spots.iter_mut() {
        h.verts.truncate(MAX_HOTSPOT_VERTS);
        h.pos = sanitize_pos(h.pos);
        if !h.delta.is_finite() { h.delta = 0.0; }
    }
    spots.sort_by(|a, b| {
        b.delta.abs().total_cmp(&a.delta.abs())
            .then_with(|| a.gate.cmp(&b.gate))
            .then_with(|| a.part.cmp(&b.part))
            .then_with(|| a.pos[0].total_cmp(&b.pos[0]))
            .then_with(|| a.pos[1].total_cmp(&b.pos[1]))
            .then_with(|| a.pos[2].total_cmp(&b.pos[2]))
    });
    spots.truncate(cap);
}

/// Serializes a slice of hotspots capped according to `mode`.
pub fn hotspots_to_json(spots: &[SightHotspot], mode: ResponseMode) -> Json {
    Json::arr(spots[..mode.hotspot_cap().min(spots.len())].iter().map(SightHotspot::to_json))
}

/// Rounds a 3D world position in metres to `1e-4 m` (`0.1 mm`) precision without `-0.0`.
#[inline]
pub fn round_pos_1e4(pos: [f32; 3]) -> [f64; 3] {
    [round_clean(pos[0], 10_000.0), round_clean(pos[1], 10_000.0), round_clean(pos[2], 10_000.0)]
}

#[inline]
fn sanitize_pos(p: [f32; 3]) -> [f32; 3] {
    [if p[0].is_finite() { p[0] } else { 0.0 }, if p[1].is_finite() { p[1] } else { 0.0 }, if p[2].is_finite() { p[2] } else { 0.0 }]
}

#[inline]
fn round_clean(v: f32, scale: f64) -> f64 {
    if !v.is_finite() || scale == 0.0 { return 0.0; }
    let r = dmath::round_f64(f64::from(v) * scale) / scale;
    if r == 0.0 { 0.0 } else { r }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn lean_hotspot_within_180_bytes_and_envelope_caps() {
        let h = SightHotspot::new("cone_leak", 7.0, "px", [0.012345, 1.65124, -0.00001], "upper_lip")
            .with_px([128, 96]).with_view("Y-15_P0").with_loop_tag("face.eyelid_lower").with_verts(vec![12, 45, 78, 99]);
        assert_eq!(h.verts.len(), 3);
        let s = h.to_json().to_string();
        assert!(s.len() <= 180, "SightHotspot exceeded 180 B ({} B): {s}", s.len());
        assert!(s.contains("0.0123") && !s.contains("-0.0") && !s.contains("suggested_knob"));

        let spots: Vec<SightHotspot> = (0..20).map(|i| {
            SightHotspot::new("seam_step", (i as f32 + 1.0) * 0.25, "mm", [0.01, 1.60, 0.09], "lip")
                .with_px([64 + i, 32]).with_view("Y-15_P0").with_verts(vec![i, i + 1])
        }).collect();
        let env = SightDiagnosticEnvelope::new("seam_cone", false, MeasureSpace::Posed)
            .with_sel_space(MeasureSpace::Rest).with_margin("rim_gap_mm", 1.42)
            .with_hotspots(spots).with_image_path("out/seam.png").with_failures(vec!["cone_leak".into()]);
        assert_eq!((env.capped_hotspots(ResponseMode::Triage).len(), env.capped_hotspots(ResponseMode::Compact).len(), env.capped_hotspots(ResponseMode::Full).len()), (1, 3, 16));
        assert!(env.to_json(ResponseMode::Triage).to_string().len() < 350);
        assert!(env.to_json(ResponseMode::Compact).to_string().len() < 1200);
        assert!(!ResponseMode::Triage.default_include_image() && !ResponseMode::Compact.default_include_image() && ResponseMode::Full.default_include_image());
    }
}
