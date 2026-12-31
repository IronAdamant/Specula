//! Composable zero-GPU CPU [`SightScorecard`] with Anti-Goodhart two-sided enforcement (`S3b`).
//!
//! Pairs smoothness/contact ceilings (`is_form_floor: false`) with domain form-preservation floors
//! (`is_form_floor: true`: `relief_floor`, `foot_proportions`, `anatomy_gates`, crease/volume/relief
//! floors) using continuous signed distances/angles rather than discrete integer counters.
//! Strictly deterministic (`specula_core::dmath`, `BTreeMap`/`BTreeSet`, `#![forbid(unsafe_code)]`,
//! zero `std::time::Instant`).

use std::borrow::Cow;
use std::collections::BTreeSet;

use specula_asset_ir::AssetIR;
use specula_core::{dmath, Json};
use specula_model::homo::opt_sweep::ConstraintGate;
use specula_model::math3;

use crate::diagnostic::{sort_hotspots, ResponseMode, SightHotspot};
use crate::passes::anatomy_gates::{audit_ear_morphology, audit_eyelid_cornea_geo, audit_forehead_brow_fury, EarMorphologyConfig, EyelidCorneaGeoConfig, ForeheadBrowFuryConfig};
use crate::passes::contact_graph::{ExpectedContactRule, ForbiddenPenRule};
use crate::passes::dihedral_fairness::{audit_dihedral_fairness, DihedralFairnessConfig, FairnessMode};
use crate::passes::foot_proportions::{audit_foot_proportions, FootProportionsConfig};
use crate::passes::relief_floor::{audit_relief_floor, ReliefFloorConfig, EXEMPT_CREASE_LOOPS};
use crate::passes::spec_check::SpecSheetV1;

mod parts;
use parts::{eval_contacts, eval_custom, eval_spec};

const MIN_SCALE: f64 = 1.0e-9;

/// Direction of a continuous signed constraint gate.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum GatePolarity { Max, Min }
impl GatePolarity {
    #[inline] pub const fn as_str(self) -> &'static str { match self { Self::Max => "max", Self::Min => "min" } }
    pub fn parse(s: &str) -> Option<Self> { match s.trim().to_ascii_lowercase().as_str() { "max" | "le" | "ceiling" => Some(Self::Max), "min" | "ge" | "floor" => Some(Self::Min), _ => None } }
}

/// Built-in zero-GPU CPU scorecard profiles (every built-in profile bundles paired two-sided
/// ceilings + form floors), plus `Custom` for caller-supplied declarative gates.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub enum ScorecardProfile { HumanHeadFast, HumanBodyFast, CreatureFast, #[default] HardSurfaceFast, FoliagePropFast, Custom }
impl ScorecardProfile {
    #[inline]
    pub const fn as_str(self) -> &'static str {
        match self { Self::HumanHeadFast => "human_head_fast", Self::HumanBodyFast => "human_body_fast", Self::CreatureFast => "creature_fast", Self::HardSurfaceFast => "hard_surface_fast", Self::FoliagePropFast => "foliage_prop_fast", Self::Custom => "custom" }
    }
    pub fn parse(s: &str) -> Option<Self> {
        match s.trim().to_ascii_lowercase().as_str() {
            "human_head_fast" | "humanheadfast" => Some(Self::HumanHeadFast), "human_body_fast" | "humanbodyfast" => Some(Self::HumanBodyFast),
            "creature_fast" | "creaturefast" => Some(Self::CreatureFast), "hard_surface_fast" | "hardsurfacefast" => Some(Self::HardSurfaceFast),
            "foliage_prop_fast" | "foliagepropfast" => Some(Self::FoliagePropFast), "custom" => Some(Self::Custom), _ => None,
        }
    }
}

/// Single continuous signed-margin gate reading emitted by [`SightScorecard::evaluate`].
#[derive(Clone, Debug, PartialEq)]
pub struct GateSample { pub name: String, pub value: f64, pub limit: f64, pub polarity: GatePolarity, pub margin: f64, pub is_form_floor: bool }
impl GateSample {
    pub fn max(name: impl Into<String>, value: f64, limit: f64, scale: f64, is_form_floor: bool) -> Self {
        let margin = if value.is_finite() && limit.is_finite() && scale.is_finite() { (limit - value) / scale.abs().max(MIN_SCALE) } else { f64::NEG_INFINITY };
        Self { name: name.into(), value, limit, polarity: GatePolarity::Max, margin, is_form_floor }
    }
    pub fn min(name: impl Into<String>, value: f64, limit: f64, scale: f64, is_form_floor: bool) -> Self {
        let margin = if value.is_finite() && limit.is_finite() && scale.is_finite() { (value - limit) / scale.abs().max(MIN_SCALE) } else { f64::NEG_INFINITY };
        Self { name: name.into(), value, limit, polarity: GatePolarity::Min, margin, is_form_floor }
    }
    #[inline] pub fn passed(&self) -> bool { self.value.is_finite() && self.limit.is_finite() && self.margin.is_finite() && self.margin >= 0.0 }
    /// Converts into [`ConstraintGate`] preserving raw physical `value` and exact signed margin.
    pub fn to_constraint_gate(&self) -> ConstraintGate {
        let raw = match self.polarity { GatePolarity::Min => self.value - self.limit, GatePolarity::Max => self.limit - self.value };
        let scale = if self.margin.is_finite() && self.margin.abs() > 1e-12 && raw.is_finite() && raw.abs() > 1e-12 { (raw / self.margin).abs().max(MIN_SCALE) } else { 1.0 };
        match self.polarity {
            GatePolarity::Min => ConstraintGate::new(Cow::Owned(self.name.clone()), self.value, Some(self.limit), None, scale),
            GatePolarity::Max => ConstraintGate::new(Cow::Owned(self.name.clone()), self.value, None, Some(self.limit), scale),
        }
    }
    pub fn to_json(&self) -> Json {
        Json::obj([("name", Json::from(self.name.as_str())), ("value", Json::from(rn64(self.value, 1e4))), ("limit", Json::from(rn64(self.limit, 1e4))), ("polarity", Json::from(self.polarity.as_str())), ("margin", Json::from(rn64(self.margin, 1e4))), ("is_form_floor", Json::Bool(self.is_form_floor))])
    }
}

/// Complete deterministic output of [`SightScorecard::evaluate`] (`eval_ms` is deterministic `0`
/// inside pure CPU simulation evaluation; external callers may populate profiling telemetry).
#[derive(Clone, Debug, Default, PartialEq)]
pub struct ScorecardResult { pub passed: bool, pub worst_margin: f64, pub gates: Vec<GateSample>, pub hotspots: Vec<SightHotspot>, pub eval_ms: u32 }
impl ScorecardResult {
    pub fn to_json(&self) -> Json {
        Json::obj([("passed", Json::Bool(self.passed)), ("worst_margin", Json::from(rn64(self.worst_margin, 1e4))), ("gates", Json::arr(self.gates.iter().map(GateSample::to_json))), ("hotspots", Json::arr(self.hotspots.iter().map(SightHotspot::to_json))), ("eval_ms", Json::from(self.eval_ms))])
    }
}

/// Anti-Goodhart validator refusing one-sided smoothness-only (or floor-only / single-polarity /
/// duplicate / empty / non-finite) gate lists before `model_fit` runs.
pub fn validate_two_sided(gates: &[GateSample]) -> Result<(), String> {
    if gates.is_empty() { return Err("anti-Goodhart refusal: scorecard has zero gates; two-sided bounds required".into()); }
    let mut seen = BTreeSet::new();
    for g in gates {
        if g.name.trim().is_empty() || !seen.insert(g.name.as_str()) { return Err(format!("anti-Goodhart refusal: empty or duplicate gate '{}'", g.name)); }
        if !g.value.is_finite() || !g.limit.is_finite() || !g.margin.is_finite() { return Err(format!("anti-Goodhart refusal: gate '{}' produced non-finite value/margin", g.name)); }
    }
    if !gates.iter().any(|g| g.is_form_floor) { return Err("anti-Goodhart refusal: one-sided smoothness/contact-only gate list lacks a form-preservation floor (is_form_floor=true); refusing model_fit".into()); }
    if !gates.iter().any(|g| !g.is_form_floor) { return Err("anti-Goodhart refusal: floor-only gate list lacks a paired smoothness/contact ceiling (is_form_floor=false); two-sided bounds required".into()); }
    if !gates.iter().any(|g| g.polarity == GatePolarity::Min) || !gates.iter().any(|g| g.polarity == GatePolarity::Max) {
        return Err("anti-Goodhart refusal: two-sided scorecard requires opposing Min and Max gate polarities".into());
    }
    Ok(())
}

/// Declarative continuous gate for [`ScorecardProfile::Custom`] or augmenting built-in profiles.
#[derive(Clone, Debug, PartialEq)]
pub enum CustomGateSpec {
    DihedralP95Max { name: String, mode: FairnessMode, limit_deg: f64, scale_deg: f64 },
    SharpEdgeRatioMax { name: String, mode: FairnessMode, limit: f64, scale: f64 },
    ContactGapMax { name: String, part_a: String, part_b: String, limit_mm: f64, scale_mm: f64 },
    ContactPenMax { name: String, part_a: String, part_b: String, limit_mm: f64, scale_mm: f64 },
    PartAxisSpan { name: String, part: String, axis: u8, polarity: GatePolarity, limit_mm: f64, scale_mm: f64, is_form_floor: bool },
    SurfaceReliefMin { name: String, limit_mm: f64, scale_mm: f64 },
}

impl CustomGateSpec {
    pub fn from_json(v: &Json) -> Result<Self, String> {
        let kind = v.get("kind").and_then(Json::as_str).ok_or("custom_gate missing 'kind'")?;
        let nm = v.get("name").and_then(Json::as_str).filter(|s| !s.is_empty()).unwrap_or(kind);
        let num = |k: &str| v.get(k).and_then(Json::as_f64).filter(|x| x.is_finite()).ok_or_else(|| format!("custom_gate '{nm}' missing finite '{k}'"));
        let fmode = match v.get("fairness_mode").and_then(Json::as_str) { Some("hard_surface") => FairnessMode::HardSurface, _ => FairnessMode::Organic };
        let (limit, scale) = (num("limit")?, num("scale").ok());
        match kind {
            "dihedral_p95_max" => Ok(Self::DihedralP95Max { name: nm.into(), mode: fmode, limit_deg: limit, scale_deg: scale.unwrap_or(6.0).max(0.1) }),
            "sharp_edge_ratio_max" => Ok(Self::SharpEdgeRatioMax { name: nm.into(), mode: fmode, limit, scale: scale.unwrap_or(0.02).max(1e-4) }),
            "contact_gap_max" => Ok(Self::ContactGapMax { name: nm.into(), part_a: req_s(v, "part_a")?, part_b: req_s(v, "part_b")?, limit_mm: limit, scale_mm: scale.unwrap_or(2.0).max(0.1) }),
            "contact_pen_max" => Ok(Self::ContactPenMax { name: nm.into(), part_a: req_s(v, "part_a")?, part_b: req_s(v, "part_b")?, limit_mm: limit, scale_mm: scale.unwrap_or(2.0).max(0.1) }),
            "part_axis_span" => {
                let axis = match v.get("axis").and_then(Json::as_str).unwrap_or("y").to_ascii_lowercase().as_str() { "x" => 0, "y" => 1, "z" => 2, o => return Err(format!("custom_gate '{nm}': invalid axis '{o}'")) };
                let polarity = v.get("polarity").and_then(Json::as_str).and_then(GatePolarity::parse).unwrap_or(GatePolarity::Min);
                let is_form_floor = v.get("is_form_floor").and_then(Json::as_bool).unwrap_or(polarity == GatePolarity::Min);
                Ok(Self::PartAxisSpan { name: nm.into(), part: req_s(v, "part")?, axis, polarity, limit_mm: limit, scale_mm: scale.unwrap_or(10.0).max(0.1), is_form_floor })
            }
            "surface_relief_min" => Ok(Self::SurfaceReliefMin { name: nm.into(), limit_mm: limit, scale_mm: scale.unwrap_or(2.0).max(0.1) }),
            other => Err(format!("unknown custom_gate kind '{other}'")),
        }
    }
}

/// Composable zero-GPU CPU scorecard driving fast audits and deterministic `model_fit`.
#[derive(Clone, Debug)]
pub struct SightScorecard {
    pub profile: ScorecardProfile, pub muscle: f32, pub foot_side: String, pub ground_y: Option<f32>,
    pub expected_contacts: Vec<ExpectedContactRule>, pub forbidden_penetrations: Vec<ForbiddenPenRule>,
    pub spec_sheet: Option<SpecSheetV1>, pub custom_gates: Vec<CustomGateSpec>,
}
impl Default for SightScorecard { fn default() -> Self { Self::for_profile(ScorecardProfile::HardSurfaceFast) } }

impl SightScorecard {
    pub fn for_profile(profile: ScorecardProfile) -> Self {
        Self { profile, muscle: 0.75, foot_side: "l".into(), ground_y: None, expected_contacts: Vec::new(), forbidden_penetrations: Vec::new(), spec_sheet: None, custom_gates: Vec::new() }
    }
    pub fn with_muscle(mut self, muscle: f32) -> Self { self.muscle = muscle; self }
    pub fn with_ground_y(mut self, y: f32) -> Self { self.ground_y = Some(y); self }
    pub fn with_spec_sheet(mut self, sheet: SpecSheetV1) -> Self { self.spec_sheet = Some(sheet); self }
    pub fn with_expected_contact(mut self, r: ExpectedContactRule) -> Self { self.expected_contacts.push(r); self }
    pub fn with_forbidden_pen(mut self, r: ForbiddenPenRule) -> Self { self.forbidden_penetrations.push(r); self }
    pub fn with_custom_gate(mut self, g: CustomGateSpec) -> Self { self.custom_gates.push(g); self }

    /// Evaluates all configured gates on CPU with zero GPU usage and deterministic signed margins.
    pub fn evaluate(&self, asset: &AssetIR, posed_pos: &[[f32; 3]]) -> ScorecardResult {
        if posed_pos.is_empty() || asset.geometry.indices.len() < 3 {
            return ScorecardResult { passed: false, worst_margin: f64::NEG_INFINITY, gates: vec![GateSample::min("mesh_non_empty", 0.0, 1.0, 1.0, true)], hotspots: vec![SightHotspot::new("empty_mesh", -1.0, "ratio", [0.0; 3], &asset.id)], eval_ms: 0 };
        }
        let (mut gates, mut spots) = (Vec::new(), Vec::new());
        match self.profile {
            ScorecardProfile::HumanHeadFast => eval_human_head(asset, posed_pos, &mut gates, &mut spots),
            ScorecardProfile::HumanBodyFast => eval_human_body(asset, posed_pos, self.muscle, &self.foot_side, &mut gates, &mut spots),
            ScorecardProfile::CreatureFast => eval_creature(asset, posed_pos, &mut gates, &mut spots),
            ScorecardProfile::HardSurfaceFast => eval_hard_surface(asset, posed_pos, &mut gates, &mut spots),
            ScorecardProfile::FoliagePropFast => eval_foliage_prop(asset, posed_pos, &mut gates, &mut spots),
            ScorecardProfile::Custom => {}
        }
        if !self.expected_contacts.is_empty() || !self.forbidden_penetrations.is_empty() {
            eval_contacts(asset, posed_pos, self.ground_y, &self.expected_contacts, &self.forbidden_penetrations, &mut gates, &mut spots);
        }
        if let Some(ref sheet) = self.spec_sheet { eval_spec(asset, posed_pos, sheet, &mut gates, &mut spots); }
        if !self.custom_gates.is_empty() { eval_custom(asset, posed_pos, self.ground_y, &self.custom_gates, &mut gates, &mut spots); }
        sort_hotspots(&mut spots, ResponseMode::Full.hotspot_cap());
        let worst_margin = if gates.is_empty() { f64::NEG_INFINITY } else { gates.iter().map(|g| g.margin).fold(f64::INFINITY, f64::min) };
        ScorecardResult { passed: !gates.is_empty() && gates.iter().all(GateSample::passed), worst_margin, gates, hotspots: spots, eval_ms: 0 }
    }
}

fn exempt_loops() -> Vec<String> { EXEMPT_CREASE_LOOPS.iter().map(|&s| s.to_owned()).collect() }

#[allow(clippy::too_many_arguments)]
fn push_dihedral(asset: &AssetIR, pos: &[[f32; 3]], cfg: &DihedralFairnessConfig, pfx: &str, p95_s: f64, sh_s: f64, gates: &mut Vec<GateSample>, spots: &mut Vec<SightHotspot>) -> (u64, u64) {
    let dr = audit_dihedral_fairness(asset, pos, None, cfg);
    gates.push(GateSample::max(format!("{pfx}_p95_dihedral_deg"), f64::from(dr.p95_dihedral_deg), f64::from(cfg.max_p95_dihedral_deg), p95_s, false));
    gates.push(GateSample::max(format!("{pfx}_sharp_edge_ratio"), f64::from(dr.sharp_edge_ratio), f64::from(cfg.max_sharp_edge_ratio), sh_s, false));
    for h in dr.hotspots.iter().take(2) { spots.push(SightHotspot::new("dihedral_sharp", h.dihedral_deg - cfg.sharp_dihedral_deg, "deg", h.midpoint, &h.submesh_group)); }
    (dr.manifold_edge_count, dr.authored_crease_edge_count)
}

fn eval_human_head(asset: &AssetIR, pos: &[[f32; 3]], gates: &mut Vec<GateSample>, spots: &mut Vec<SightHotspot>) {
    push_dihedral(asset, pos, &DihedralFairnessConfig { exempt_crease_loops: exempt_loops(), ..Default::default() }, "head", 6.0, 0.02, gates, spots);
    let (fh, eye, ear) = (audit_forehead_brow_fury(asset, pos, None, &ForeheadBrowFuryConfig::default()), audit_eyelid_cornea_geo(asset, pos, &EyelidCorneaGeoConfig::default()), audit_ear_morphology(asset, pos, &EarMorphologyConfig::default()));
    gates.extend([
        GateSample::max("forehead_p95_dihedral_deg", f64::from(fh.forehead_p95_dihedral_deg), 24.0, 6.0, false),
        GateSample::min("brow_overhang_min_mm", f64::from(fh.brow_overhang_over_cornea_mm), 1.8, 1.5, true),
        GateSample::max("brow_overhang_max_mm", f64::from(fh.brow_overhang_over_cornea_mm), 5.5, 1.5, false),
        GateSample::max("pretarsal_wrap_gap_mm", f64::from(eye.pretarsal_wrap_gap_mm), 0.85, 0.5, false),
        GateSample::min("supratarsal_concavity_mm", f64::from(eye.supratarsal_concavity_mm), 1.1, 0.5, true),
        GateSample::min("cornea_dome_apex_mm", f64::from(eye.cornea_dome_apex_mm), 0.6, 0.3, true),
    ]);
    spots.extend(fh.hotspots); spots.extend(eye.hotspots);
    if !ear.failures.iter().any(|f| f == "missing_ear_geometry") {
        gates.extend([
            GateSample::max("ear_aspect_max", f64::from(ear.ear_aspect), 2.05, 0.25, false),
            GateSample::min("ear_concha_depth_mm", f64::from(ear.concha_depth_mm), 6.0, 2.0, true),
            GateSample::min("ear_lobule_hang_mm", f64::from(ear.lobule_hang_below_otobasion_mm), 8.0, 2.0, true),
        ]);
        spots.extend(ear.hotspots);
    }
}

fn eval_human_body(asset: &AssetIR, pos: &[[f32; 3]], muscle: f32, foot_side: &str, gates: &mut Vec<GateSample>, spots: &mut Vec<SightHotspot>) {
    push_dihedral(asset, pos, &DihedralFairnessConfig { exempt_crease_loops: exempt_loops(), ..Default::default() }, "body", 6.0, 0.02, gates, spots);
    let rel = audit_relief_floor(asset, pos, &ReliefFloorConfig { muscle, ..Default::default() });
    if !rel.skipped_low_muscle {
        gates.extend([
            GateSample::min("pec_belly_proj_mm", f64::from(rel.pec_belly_proj_mm), 4.5, 2.0, true),
            GateSample::min("sternal_cleft_depth_mm", f64::from(rel.sternal_cleft_depth_mm), 1.8, 1.0, true),
            GateSample::min("pec_sulcus_depth_mm", f64::from(rel.pec_sulcus_depth_mm), 1.5, 1.0, true),
            GateSample::min("spinal_furrow_depth_mm", f64::from(rel.spinal_furrow_depth_mm), 3.0, 1.5, true),
        ]);
        if rel.biceps_coronal_width_mm > 1.0 && rel.forearm_max_width_mm > 1.0 {
            gates.push(GateSample::min("biceps_to_forearm_ratio", f64::from(rel.biceps_to_forearm_width_ratio), 0.92, 0.10, true));
            gates.push(GateSample::min("elbow_to_biceps_girth_ratio", f64::from(rel.elbow_to_biceps_girth_ratio), 0.78, 0.10, true));
        }
        spots.extend(rel.hotspots);
    } else {
        gates.push(GateSample::min("body_surface_relief_mm", radial_relief_mm(pos), 2.0, 2.0, true));
    }
    let foot = audit_foot_proportions(asset, pos, &FootProportionsConfig { side: foot_side.into(), ..Default::default() });
    if foot.foot_length_mm > 50.0 {
        gates.extend([
            GateSample::min("foot_medial_arch_mm", f64::from(foot.medial_arch_clearance_mm), 12.0, 4.0, true),
            GateSample::max("foot_inter_toe_gap_mm", f64::from(foot.max_inter_toe_gap_mm), 2.2, 1.0, false),
            GateSample::max("foot_dorsal_slope_deg", f64::from(foot.dorsal_ball_to_web_slope_deg), 38.0, 8.0, false),
        ]);
        spots.extend(foot.hotspots);
    }
}

fn eval_creature(asset: &AssetIR, pos: &[[f32; 3]], gates: &mut Vec<GateSample>, spots: &mut Vec<SightHotspot>) {
    push_dihedral(asset, pos, &DihedralFairnessConfig { max_p95_dihedral_deg: 28.0, max_sharp_edge_ratio: 0.06, ..Default::default() }, "creature", 8.0, 0.03, gates, spots);
    let (ext, _) = bbox_extents_mm(pos);
    let (min_e, max_e) = (ext[0].min(ext[1]).min(ext[2]), ext[0].max(ext[1]).max(ext[2]).max(1.0));
    gates.extend([GateSample::min("creature_volume_aspect_ratio", min_e / max_e, 0.05, 0.05, true), GateSample::min("creature_radial_relief_mm", radial_relief_mm(pos), 2.5, 2.5, true)]);
}

fn eval_hard_surface(asset: &AssetIR, pos: &[[f32; 3]], gates: &mut Vec<GateSample>, spots: &mut Vec<SightHotspot>) {
    let cfg = DihedralFairnessConfig { mode: FairnessMode::HardSurface, crease_angle_deg: 30.0, max_p95_dihedral_deg: 22.0, max_sharp_edge_ratio: 0.05, ..Default::default() };
    let (man_e, cr_e) = push_dihedral(asset, pos, &cfg, "patch", 6.0, 0.025, gates, spots);
    let (ext, ctr) = bbox_extents_mm(pos);
    let (min_e, max_e) = (ext[0].min(ext[1]).min(ext[2]), ext[0].max(ext[1]).max(ext[2]).max(1.0));
    gates.extend([
        GateSample::min("min_axis_extent_mm", min_e, 10.0, 10.0, true),
        GateSample::min("volume_aspect_ratio", min_e / max_e, 0.06, 0.06, true),
        GateSample::min("authored_crease_preserve_ratio", cr_e as f64 / (man_e + cr_e).max(1) as f64, 0.01, 0.02, true),
    ]);
    if min_e < 10.0 { spots.push(SightHotspot::new("axis_collapse", (min_e - 10.0) as f32, "mm", ctr, &asset.id)); }
}

fn eval_foliage_prop(asset: &AssetIR, pos: &[[f32; 3]], gates: &mut Vec<GateSample>, spots: &mut Vec<SightHotspot>) {
    push_dihedral(asset, pos, &DihedralFairnessConfig { max_p95_dihedral_deg: 35.0, max_sharp_edge_ratio: 0.12, ..Default::default() }, "foliage", 10.0, 0.05, gates, spots);
    let (ext, ctr) = bbox_extents_mm(pos);
    let spread = ext[0].max(ext[2]) / ext[1].max(1.0);
    gates.extend([
        GateSample::min("canopy_spread_ratio", spread, 0.15, 0.10, true),
        GateSample::min("height_extent_mm", ext[1], 50.0, 50.0, true),
        GateSample::min("foliage_radial_relief_mm", radial_relief_mm(pos), 2.0, 2.0, true),
    ]);
    if spread < 0.15 { spots.push(SightHotspot::new("canopy_narrow", (spread - 0.15) as f32, "ratio", ctr, &asset.id)); }
}

fn bbox_extents_mm(pos: &[[f32; 3]]) -> ([f64; 3], [f32; 3]) {
    let (mut lo, mut hi) = ([f32::INFINITY; 3], [f32::NEG_INFINITY; 3]);
    for &p in pos { if p.iter().all(|c| c.is_finite()) { lo = math3::vmin(lo, p); hi = math3::vmax(hi, p); } }
    if !lo[0].is_finite() { return ([0.0; 3], [0.0; 3]); }
    ([f64::from(hi[0] - lo[0]) * 1000.0, f64::from(hi[1] - lo[1]) * 1000.0, f64::from(hi[2] - lo[2]) * 1000.0], math3::scale(math3::add(lo, hi), 0.5))
}

fn radial_relief_mm(pos: &[[f32; 3]]) -> f64 {
    let (mut sum, mut n) = ([0.0f64; 3], 0usize);
    for &p in pos { if p.iter().all(|c| c.is_finite()) { for k in 0..3 { sum[k] += f64::from(p[k]); } n += 1; } }
    if n < 4 { return 0.0; }
    let c = [sum[0] / n as f64, sum[1] / n as f64, sum[2] / n as f64];
    let mut rs: Vec<f64> = pos.iter().filter(|p| p.iter().all(|v| v.is_finite())).map(|p| { let (dx, dy, dz) = (f64::from(p[0]) - c[0], f64::from(p[1]) - c[1], f64::from(p[2]) - c[2]); (dx * dx + dy * dy + dz * dz).sqrt() * 1000.0 }).collect();
    rs.sort_by(f64::total_cmp);
    (rs[(dmath::round_f64((rs.len() - 1) as f64 * 0.90) as usize).min(rs.len() - 1)] - rs[(dmath::round_f64((rs.len() - 1) as f64 * 0.10) as usize).min(rs.len() - 1)]).max(0.0)
}

fn req_s(v: &Json, k: &str) -> Result<String, String> { v.get(k).and_then(Json::as_str).filter(|s| !s.is_empty()).map(str::to_owned).ok_or_else(|| format!("custom_gate missing '{k}'")) }
#[inline] fn rn64(v: f64, s: f64) -> f64 { if !v.is_finite() || s == 0.0 { 0.0 } else { let r = dmath::round_f64(v * s) / s; if r == 0.0 { 0.0 } else { r } } }

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn anti_goodhart_rejects_one_sided_smoothness_and_accepts_two_sided() {
        assert!(validate_two_sided(&[GateSample::max("p95_dihedral_deg", 14.0, 24.0, 6.0, false), GateSample::max("sharp_edge_ratio", 0.01, 0.04, 0.02, false)]).is_err());
        assert!(validate_two_sided(&[]).is_err() && validate_two_sided(&[GateSample::min("pec_belly_proj_mm", 6.0, 4.5, 2.0, true)]).is_err());
        let two = vec![GateSample::max("p95_dihedral_deg", 18.0, 24.0, 6.0, false), GateSample::min("pec_belly_proj_mm", 6.5, 4.5, 2.0, true)];
        assert!(validate_two_sided(&two).is_ok());
        // Single-polarity cheat (both Max even though one claims is_form_floor=true) must fail.
        assert!(validate_two_sided(&[GateSample::max("a", 10.0, 20.0, 5.0, false), GateSample::max("b", 10.0, 20.0, 5.0, true)]).is_err());
        for g in &two { assert!((g.to_constraint_gate().signed_margin() - g.margin).abs() < 1e-12); }
    }

    #[test]
    fn scorecard_resolves_shared_material_recipe_parts_world_sockets_part_bone_and_rejects_unknown_part() {
        let style = specula_model::Style::parse(r##"{"style":"s","materials":{"steel":{"color":"#808890","roughness":0.4,"metallic":0.8}}}"##).unwrap();
        let recipe = r##"{
          "recipe": 1, "name": "two_boxes_same_mat", "lods": [],
          "rig": { "bones": [
            { "name": "root", "head": [0.0, 0.0, 0.0], "tail": [0.0, 0.2, 0.0] },
            { "name": "top_bone", "parent": "root", "head": [0.0, 0.20, 0.0], "tail": [0.0, 0.40, 0.0] }
          ] },
          "sockets": { "tip_sock": { "bone": "top_bone", "at": [0.0, 0.45, 0.0] } },
          "parts": [
            { "name": "head_block", "material": "steel", "bones": ["root"], "shape": { "op": "box", "size": [0.20, 0.20, 0.20] }, "ops": [{ "op": "move", "by": [0.0, 0.10, 0.0] }] },
            { "name": "blade", "material": "steel", "bones": ["top_bone"], "shape": { "op": "box", "size": [0.10, 0.20, 0.10] }, "ops": [{ "op": "move", "by": [0.0, 0.30, 0.0] }] }
          ]
        }"##;
        let model = specula_model::build(recipe, &specula_model::BuildParams { geometry_only: true, ..specula_model::BuildParams::new(&style) }).unwrap();
        let ir = AssetIR::from_specula_model(&model, None).unwrap();

        // 1. World-space socket (not parent-local 0.25) & `part:blade@bone:top_bone` + `part::head_block`.
        let sheet = crate::passes::spec_check::SpecSheetV1 {
            name: "s".into(),
            rules: vec![
                crate::passes::spec_check::SpecRule { id: "sock_h".into(), label: "sock".into(), kind: crate::passes::spec_check::SpecRuleKind::DistanceMm { a: "landmark:tip_sock".into(), b: "point:0,0,0".into(), target_mm: 450.0, tol_mm: 5.0 } },
                crate::passes::spec_check::SpecRule { id: "pb_span".into(), label: "pb".into(), kind: crate::passes::spec_check::SpecRuleKind::AxisSpanMm { target: "part:blade@bone:top_bone".into(), axis: 0, target_mm: 100.0, tol_mm: 5.0 } },
            ],
        };
        let sc_ok = SightScorecard::for_profile(ScorecardProfile::Custom)
            .with_ground_y(0.0)
            .with_expected_contact(ExpectedContactRule { part_a: "blade".into(), part_b: "part::head_block".into(), min_contact_pct: 5.0, max_gap_mm: 2.0, max_pen_mm: 1.5, max_support_tilt_deg: Some(10.0) })
            .with_custom_gate(CustomGateSpec::PartAxisSpan { name: "hb_w".into(), part: "head_block".into(), axis: 0, polarity: GatePolarity::Min, limit_mm: 190.0, scale_mm: 10.0, is_form_floor: true })
            .with_spec_sheet(sheet)
            .evaluate(&ir, &ir.geometry.positions);
        assert!(sc_ok.passed, "expected shared-material recipe parts + world socket + tilt/pct gates to pass: {sc_ok:?}");
        assert!(sc_ok.gates.iter().any(|g| g.name.starts_with("contact_pct_")) && sc_ok.gates.iter().any(|g| g.name.starts_with("support_tilt_")));

        // 2. Nonexistent part name emits `unknown_part_<name>` (NEVER silent 1000.0) + clear hotspot listing valid parts.
        let sc_bad = SightScorecard::for_profile(ScorecardProfile::Custom)
            .with_expected_contact(ExpectedContactRule { part_a: "ghost_part".into(), part_b: "head_block".into(), min_contact_pct: 1.0, max_gap_mm: 2.0, max_pen_mm: 1.0, max_support_tilt_deg: None })
            .evaluate(&ir, &ir.geometry.positions);
        assert!(!sc_bad.passed);
        assert!(sc_bad.gates.iter().any(|g| g.name == "unknown_part_ghost_part" && !g.passed()));
        assert!(!sc_bad.gates.iter().any(|g| (g.value - 1000.0).abs() < 1e-6));
        assert!(sc_bad.hotspots.iter().any(|h| h.gate == "unknown_part_ghost_part" && h.part.contains("head_block") && h.part.contains("blade")));
    }
}
