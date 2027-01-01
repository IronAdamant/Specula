//! Two-Sided Specular & Roughness Craft Sensor (`specular_craft`, Sight Next Gate G7).
//!
//! Consumes live-Vulkan `specular`, `orm` (`G = roughness`), `normals`, reversed-Z `depth`,
//! `draw_ids`, and [`SemanticClass`] masks under key + grazing lights to enforce TWO-SIDED
//! physical material bounds:
//! - **Upper ceiling (anti-plastic / anti-flare):** vetoes glossy plastic slabs on fibrous
//!   classes (catches cheek-beard grazing flare `spec_luma > 0.65`, plastic cloth/skin).
//! - **Lower floor (anti-Play-Doh / anti-chalk):** vetoes dead matte Play-Doh hair
//!   (`hair_aniso_ribbon_contrast >= 0.08`, `hair_roughness_median <= 0.50`) AND chalky
//!   Lambertian clay skin (`skin_roughness_median <= 0.78`, `skin_spec_p95 >= 0.08`).
//!
//! Emits lean [`SightHotspot`]s with exact pixel coordinates and signed violation deltas.
//! Strictly deterministic (`specula_core::dmath`, `BTreeMap` only, `#![forbid(unsafe_code)]`).

use std::collections::BTreeMap;

use specula_core::{dmath, Json};
use specula_model::math3;

use crate::diagnostic::{sort_hotspots, MeasureSpace, SightHotspot};
use crate::passes::semantic_optical::{build_pass2_fringe_exclusion_mask, SemanticClass};
use crate::passes::surface_continuity::{clamp_roi, unproject_reversed_z};

/// Configuration for [`audit_specular_craft`] and [`audit_specular_craft_multi`].
#[derive(Clone, Debug)]
pub struct SpecularCraftConfig {
    pub roi: Option<[u32; 4]>, pub min_class_px: u32, pub fringe_erode_px: u32,
    pub max_fibrous_spec_luma: f32, pub max_fibrous_flare_px: u32,
    pub min_hair_aniso_ribbon_contrast: f32, pub max_hair_roughness_median: f32,
    pub min_hair_roughness_median: f32, pub min_beard_roughness_median: f32,
    pub min_garment_roughness_median: f32, pub max_skin_roughness_median: f32,
    pub min_skin_roughness_median: f32, pub min_skin_spec_p95: f32, pub max_skin_spec_p99: f32,
    pub require_skin: bool, pub require_hair: bool,
}

impl Default for SpecularCraftConfig {
    fn default() -> Self {
        Self {
            roi: None, min_class_px: 32, fringe_erode_px: 2,
            max_fibrous_spec_luma: 0.65, max_fibrous_flare_px: 3,
            min_hair_aniso_ribbon_contrast: 0.08, max_hair_roughness_median: 0.50,
            min_hair_roughness_median: 0.18, min_beard_roughness_median: 0.28,
            min_garment_roughness_median: 0.55, max_skin_roughness_median: 0.78,
            min_skin_roughness_median: 0.42, min_skin_spec_p95: 0.08, max_skin_spec_p99: 0.72,
            require_skin: false, require_hair: false,
        }
    }
}

/// One locked live-Vulkan AOV capture for [`audit_specular_craft`].
#[derive(Clone, Copy, Debug)]
pub struct SpecularCraftFrame<'a> {
    pub label: &'a str, pub width: u32, pub height: u32,
    pub specular_rgba: &'a [u8], pub orm_rgba: &'a [u8], pub normals_rgba: &'a [u8],
    pub depth: &'a [f32], pub draw_ids: &'a [u32], pub inv_view_proj: [[f32; 4]; 4],
}

/// Quantitative report returned by [`audit_specular_craft`] and [`audit_specular_craft_multi`].
#[derive(Clone, Debug, Default, PartialEq)]
pub struct SpecularCraftReport {
    /// Lowest observed medians across lights. The original median fields
    /// retain their upper-bound meaning for consumers of combined reports.
    pub min_skin_roughness_median: Option<f32>,
    pub min_hair_roughness_median: Option<f32>,
    pub evaluated_px: u64, pub skin_px: u64, pub skin_roughness_median: Option<f32>,
    pub skin_spec_p95: Option<f32>, pub skin_spec_p99: Option<f32>,
    pub hair_px: u64, pub hair_roughness_median: Option<f32>, pub hair_aniso_ribbon_contrast: Option<f32>,
    pub hair_normal_std: Option<f32>, pub hair_spec_p99: Option<f32>,
    pub beard_px: u64, pub beard_roughness_median: Option<f32>, pub beard_spec_max: Option<f32>, pub beard_spec_p99: Option<f32>,
    pub garment_px: u64, pub garment_roughness_median: Option<f32>, pub garment_spec_p99: Option<f32>,
    pub fibrous_flare_px: u32, pub fibrous_spec_max: f32,
    pub space: MeasureSpace, pub hotspots: Vec<SightHotspot>, pub passed: bool, pub failures: Vec<String>,
}

impl SpecularCraftReport {
    pub fn to_json(&self) -> Json {
        let mut o = Json::obj([
            ("evaluated_px", Json::from(self.evaluated_px)), ("skin_px", Json::from(self.skin_px)),
            ("hair_px", Json::from(self.hair_px)), ("beard_px", Json::from(self.beard_px)),
            ("garment_px", Json::from(self.garment_px)), ("fibrous_flare_px", Json::from(self.fibrous_flare_px)),
            ("fibrous_spec_max", Json::from(rn(self.fibrous_spec_max, 1e4))),
            ("space", Json::from(self.space.as_str())),
            ("hotspots", Json::arr(self.hotspots.iter().map(SightHotspot::to_json))),
            ("passed", Json::from(self.passed)),
            ("failures", Json::arr(self.failures.iter().map(|s| Json::from(s.as_str())))),
        ]);
        for (k, v) in [
            ("min_skin_roughness_median", self.min_skin_roughness_median),
            ("min_hair_roughness_median", self.min_hair_roughness_median),
            ("skin_roughness_median", self.skin_roughness_median), ("skin_spec_p95", self.skin_spec_p95),
            ("skin_spec_p99", self.skin_spec_p99), ("hair_roughness_median", self.hair_roughness_median),
            ("hair_aniso_ribbon_contrast", self.hair_aniso_ribbon_contrast), ("hair_normal_std", self.hair_normal_std),
            ("hair_spec_p99", self.hair_spec_p99), ("beard_roughness_median", self.beard_roughness_median),
            ("beard_spec_max", self.beard_spec_max), ("beard_spec_p99", self.beard_spec_p99),
            ("garment_roughness_median", self.garment_roughness_median), ("garment_spec_p99", self.garment_spec_p99),
        ] { if let Some(val) = v { o.set(k, Json::from(rn(val, 1e4))); } }
        o
    }
}

/// Audits one live-Vulkan AOV capture for two-sided specular and roughness craft compliance.
pub fn audit_specular_craft(
    frame: &SpecularCraftFrame<'_>, class_by_draw_id: &BTreeMap<u32, SemanticClass>, cfg: &SpecularCraftConfig,
) -> SpecularCraftReport {
    if !cfg_is_finite(cfg) { return fail_report("non_finite_config"); }
    let ((w, h), n_px) = ((frame.width, frame.height), (frame.width as usize).saturating_mul(frame.height as usize));
    if w == 0 || h == 0 || frame.specular_rgba.len() < n_px.saturating_mul(4) || frame.orm_rgba.len() < n_px.saturating_mul(4)
        || frame.normals_rgba.len() < n_px.saturating_mul(4) || frame.depth.len() < n_px || frame.draw_ids.len() < n_px
    { return fail_report("invalid_buffer_dimensions"); }
    let (rx0, ry0, rx1, ry1) = clamp_roi(w, h, cfg.roi);
    if rx0 >= rx1 || ry0 >= ry1 { return fail_report("empty_or_oob_roi"); }

    let (wu, hu) = (w as usize, h as usize);
    let fringe_ids: Vec<u32> = class_by_draw_id.iter().filter_map(|(&d, &c)| c.is_pass2_translucent_fringe().then_some(d)).collect();
    let fringe_excl = if cfg.fringe_erode_px > 0 && !fringe_ids.is_empty() {
        build_pass2_fringe_exclusion_mask(w, h, frame.draw_ids, &fringe_ids, cfg.fringe_erode_px, &[], 0)
    } else { vec![false; n_px] };

    let (mut skin_r, mut skin_s, mut hair_r, mut hair_s, mut hair_n) = (Vec::new(), Vec::new(), Vec::new(), Vec::new(), Vec::new());
    let (mut beard_r, mut beard_s, mut garm_r, mut garm_s) = (Vec::new(), Vec::new(), Vec::new(), Vec::new());
    let (mut hair_mask, mut spec_grid, mut eval_px, mut flare_px, mut fib_max) = (vec![false; n_px], vec![0.0f32; n_px], 0u64, 0u32, 0.0f32);
    let (mut w_flare, mut w_skin, mut p_skin, mut p_hair, mut p_beard, mut p_garm) =
        (None::<(f32, [u32; 2], SemanticClass)>, None::<(f32, [u32; 2])>, None::<[u32; 2]>, None::<[u32; 2]>, None::<[u32; 2]>, None::<[u32; 2]>);

    for py in ry0..ry1 {
        let row = py as usize * wu;
        for px in rx0..rx1 {
            let gi = row + px as usize;
            let (d, did) = (frame.depth[gi], frame.draw_ids[gi]);
            if !is_fg(d) || did == 0 { continue; }
            let cls = class_by_draw_id.get(&did).copied().unwrap_or(SemanticClass::Other);
            let (spec, rough) = (rgba_luma(frame.specular_rgba, gi), f32::from(frame.orm_rgba[gi * 4 + 1]) / 255.0);
            spec_grid[gi] = spec; eval_px += 1;
            if cls.is_fibrous() {
                fib_max = fib_max.max(spec);
                if spec > cfg.max_fibrous_spec_luma {
                    flare_px += 1;
                    if w_flare.is_none_or(|(b, _, _)| spec > b) { w_flare = Some((spec, [px, py], cls)); }
                }
            }
            if cls.is_skin() && !fringe_excl[gi] {
                skin_r.push(rough); skin_s.push(spec);
                p_skin.get_or_insert([px, py]);
                if w_skin.is_none_or(|(b, _)| spec > b) { w_skin = Some((spec, [px, py])); }
            } else if cls.is_scalp_hair() {
                hair_r.push(rough); hair_s.push(spec); hair_mask[gi] = true;
                if let Some(n) = decode_normal(frame.normals_rgba, gi) { hair_n.push(n); }
                p_hair.get_or_insert([px, py]);
            } else if cls.is_facial_hair() {
                beard_r.push(rough); beard_s.push(spec); p_beard.get_or_insert([px, py]);
            } else if cls.is_garment() {
                garm_r.push(rough); garm_s.push(spec); p_garm.get_or_insert([px, py]);
            }
        }
    }

    let mut rep = SpecularCraftReport {
        evaluated_px: eval_px, skin_px: skin_r.len() as u64,
        skin_roughness_median: pct_opt(&mut skin_r, 0.50, cfg.min_class_px),
        skin_spec_p95: pct_opt(&mut skin_s, 0.95, cfg.min_class_px), skin_spec_p99: pct_opt(&mut skin_s, 0.99, cfg.min_class_px),
        hair_px: hair_r.len() as u64, hair_roughness_median: pct_opt(&mut hair_r, 0.50, cfg.min_class_px),
        hair_aniso_ribbon_contrast: compute_hair_ribbon_contrast(wu, hu, rx0, ry0, rx1, ry1, &hair_mask, &spec_grid, cfg.min_class_px),
        hair_normal_std: (hair_n.len() >= cfg.min_class_px as usize).then(|| normal_std(&hair_n)),
        hair_spec_p99: pct_opt(&mut hair_s, 0.99, cfg.min_class_px),
        beard_px: beard_r.len() as u64, beard_roughness_median: pct_opt(&mut beard_r, 0.50, cfg.min_class_px),
        beard_spec_max: (!beard_s.is_empty()).then(|| beard_s.iter().copied().fold(0.0f32, f32::max)),
        beard_spec_p99: pct_opt(&mut beard_s, 0.99, cfg.min_class_px),
        garment_px: garm_r.len() as u64, garment_roughness_median: pct_opt(&mut garm_r, 0.50, cfg.min_class_px),
        garment_spec_p99: pct_opt(&mut garm_s, 0.99, cfg.min_class_px),
        fibrous_flare_px: flare_px, fibrous_spec_max: fib_max, space: MeasureSpace::Posed, ..Default::default()
    };
    rep.min_skin_roughness_median = rep.skin_roughness_median;
    rep.min_hair_roughness_median = rep.hair_roughness_median;
    let mk_spot = |gate: &str, delta: f32, unit: &'static str, px_opt: Option<[u32; 2]>, part: &str| {
        let px = px_opt.unwrap_or([(rx0 + rx1) / 2, (ry0 + ry1) / 2]);
        let pos = unproject_reversed_z(px[0], px[1], w, h, frame.depth[px[1] as usize * wu + px[0] as usize], &frame.inv_view_proj).unwrap_or([0.0; 3]);
        SightHotspot::new(gate, delta, unit, pos, part).with_px(px).with_view(frame.label)
    };
    evaluate_gates(&mut rep, cfg, w_flare, w_skin, [p_skin, p_hair, p_beard, p_garm], mk_spot);
    sort_hotspots(&mut rep.hotspots, 16);
    rep.passed = rep.failures.is_empty();
    rep
}

/// Material roughness bounds and flare ceilings must hold in every measured view.
/// Only light-dependent vibrancy may use the best-lit capture.
pub fn audit_specular_craft_multi(
    frames: &[SpecularCraftFrame<'_>], class_by_draw_id: &BTreeMap<u32, SemanticClass>, cfg: &SpecularCraftConfig,
) -> SpecularCraftReport {
    if frames.is_empty() { return fail_report("empty_frame_list"); }
    if frames.len() == 1 { return audit_specular_craft(&frames[0], class_by_draw_id, cfg); }
    let reps: Vec<SpecularCraftReport> = frames.iter().map(|f| audit_specular_craft(f, class_by_draw_id, cfg)).collect();
    if let Some(empty) = reps.iter().find(|r| r.evaluated_px == 0) { return empty.clone(); }
    let max_o = |f: fn(&SpecularCraftReport) -> Option<f32>| reps.iter().filter_map(f).reduce(f32::max);
    let min_o = |f: fn(&SpecularCraftReport) -> Option<f32>| reps.iter().filter_map(f).reduce(f32::min);
    let mut out = SpecularCraftReport {
        min_skin_roughness_median: min_o(|r| r.skin_roughness_median),
        min_hair_roughness_median: min_o(|r| r.hair_roughness_median),
        evaluated_px: reps.iter().map(|r| r.evaluated_px).sum(),
        skin_px: reps.iter().map(|r| r.skin_px).max().unwrap_or(0),
        skin_roughness_median: max_o(|r| r.skin_roughness_median), skin_spec_p95: max_o(|r| r.skin_spec_p95),
        skin_spec_p99: max_o(|r| r.skin_spec_p99), hair_px: reps.iter().map(|r| r.hair_px).max().unwrap_or(0),
        hair_roughness_median: max_o(|r| r.hair_roughness_median),
        hair_aniso_ribbon_contrast: max_o(|r| r.hair_aniso_ribbon_contrast), hair_normal_std: max_o(|r| r.hair_normal_std),
        hair_spec_p99: max_o(|r| r.hair_spec_p99), beard_px: reps.iter().map(|r| r.beard_px).max().unwrap_or(0),
        beard_roughness_median: min_o(|r| r.beard_roughness_median), beard_spec_max: max_o(|r| r.beard_spec_max),
        beard_spec_p99: max_o(|r| r.beard_spec_p99), garment_px: reps.iter().map(|r| r.garment_px).max().unwrap_or(0),
        garment_roughness_median: min_o(|r| r.garment_roughness_median), garment_spec_p99: max_o(|r| r.garment_spec_p99),
        fibrous_flare_px: reps.iter().map(|r| r.fibrous_flare_px).max().unwrap_or(0),
        fibrous_spec_max: reps.iter().map(|r| r.fibrous_spec_max).fold(0.0f32, f32::max),
        space: MeasureSpace::Posed, ..Default::default()
    };
    let mut spots: Vec<SightHotspot> = reps.iter().flat_map(|r| r.hotspots.iter().cloned()).collect();
    let pick = |gate: &str, d: f32, u: &'static str, _: Option<[u32; 2]>, p: &str| {
        spots.iter().find(|h| h.gate == gate).cloned().unwrap_or_else(|| SightHotspot::new(gate, d, u, [0.0; 3], p))
    };
    evaluate_gates(&mut out, cfg, None, None, [None; 4], pick);
    spots.retain(|h| out.hotspots.iter().any(|k| k.gate == h.gate));
    if !spots.is_empty() { out.hotspots = spots; }
    sort_hotspots(&mut out.hotspots, 16);
    out.passed = out.failures.is_empty();
    out
}

fn evaluate_gates(
    rep: &mut SpecularCraftReport, cfg: &SpecularCraftConfig,
    w_flare: Option<(f32, [u32; 2], SemanticClass)>, w_skin: Option<(f32, [u32; 2])>,
    anchors: [Option<[u32; 2]>; 4],
    mk: impl Fn(&str, f32, &'static str, Option<[u32; 2]>, &str) -> SightHotspot,
) {
    let [p_skin, p_hair, p_beard, p_garm] = anchors;
    if rep.evaluated_px == 0 { rep.failures.push("insufficient_subject_coverage: evaluated_px == 0".into()); return; }
    if cfg.require_skin && rep.skin_px < u64::from(cfg.min_class_px) { rep.failures.push(format!("insufficient_skin_coverage: {} < {}", rep.skin_px, cfg.min_class_px)); }
    if cfg.require_hair && rep.hair_px < u64::from(cfg.min_class_px) { rep.failures.push(format!("insufficient_hair_coverage: {} < {}", rep.hair_px, cfg.min_class_px)); }
    if rep.fibrous_flare_px > cfg.max_fibrous_flare_px {
        let (sp, px, cls) = w_flare.map_or((rep.fibrous_spec_max, p_beard.or(p_hair), "fibrous"), |(s, p, c)| (s, Some(p), c.as_str()));
        rep.failures.push(format!("fibrous_spec_flare: {} px > {} with spec_max={sp:.3} > {:.3} ({cls})", rep.fibrous_flare_px, cfg.max_fibrous_flare_px, cfg.max_fibrous_spec_luma));
        rep.hotspots.push(mk("fibrous_spec_flare", sp - cfg.max_fibrous_spec_luma, "ratio", px, cls));
    }
    let mut chk = |val: Option<f32>, lim: f32, hi: bool, gate: &str, px: Option<[u32; 2]>, part: &str| {
        if let Some(v) = val {
            if (hi && v > lim) || (!hi && v < lim) {
                let op = if hi { ">" } else { "<" };
                rep.failures.push(format!("{gate} {v:.3} {op} {lim:.3}"));
                rep.hotspots.push(mk(gate, v - lim, "ratio", px, part));
            }
        }
    };
    chk(rep.beard_roughness_median, cfg.min_beard_roughness_median, false, "beard_plastic_roughness", p_beard, "beard");
    chk(rep.garment_roughness_median, cfg.min_garment_roughness_median, false, "garment_plastic_roughness", p_garm, "garment");
    chk(rep.min_skin_roughness_median, cfg.min_skin_roughness_median, false, "skin_plastic_roughness", p_skin, "skin");
    chk(rep.skin_roughness_median, cfg.max_skin_roughness_median, true, "skin_chalk_roughness", p_skin, "skin");
    chk(rep.skin_spec_p99, cfg.max_skin_spec_p99, true, "skin_plastic_spec", w_skin.map(|(_, p)| p).or(p_skin), "skin");
    chk(rep.skin_spec_p95, cfg.min_skin_spec_p95, false, "skin_chalk_spec", w_skin.map(|(_, p)| p).or(p_skin), "skin");
    chk(rep.hair_roughness_median, cfg.max_hair_roughness_median, true, "hair_playdoh_roughness", p_hair, "hair");
    chk(rep.min_hair_roughness_median, cfg.min_hair_roughness_median, false, "hair_plastic_roughness", p_hair, "hair");
    chk(rep.hair_aniso_ribbon_contrast, cfg.min_hair_aniso_ribbon_contrast, false, "hair_playdoh_aniso", p_hair, "hair");
}

#[allow(clippy::too_many_arguments)]
fn compute_hair_ribbon_contrast(w: usize, h: usize, rx0: u32, ry0: u32, rx1: u32, ry1: u32, hair_mask: &[bool], spec_grid: &[f32], min_px: u32) -> Option<f32> {
    let mut smoothed = Vec::new();
    for py in ry0..ry1 {
        let y = py as usize;
        for px in rx0..rx1 {
            let (x, gi) = (px as usize, y * w + px as usize);
            if !hair_mask[gi] { continue; }
            let (mut sum, mut cnt) = (0.0f32, 0u32);
            for dy in -1i32..=1 {
                let ny = y as i32 + dy; if ny < 0 || ny >= h as i32 { continue; }
                for dx in -1i32..=1 {
                    let nx = x as i32 + dx;
                    if nx >= 0 && nx < w as i32 && hair_mask[ny as usize * w + nx as usize] { sum += spec_grid[ny as usize * w + nx as usize]; cnt += 1; }
                }
            }
            if cnt > 0 { smoothed.push(sum / cnt as f32); }
        }
    }
    if smoothed.len() < min_px as usize { return None; }
    smoothed.sort_by(f32::total_cmp);
    Some((pct(&smoothed, 0.95) - pct(&smoothed, 0.50)).max(0.0))
}

fn normal_std(ns: &[[f32; 3]]) -> f32 {
    if ns.len() < 2 { return 0.0; }
    let inv = 1.0 / ns.len() as f64;
    let m = ns.iter().fold([0.0f64; 3], |a, n| [a[0] + f64::from(n[0]), a[1] + f64::from(n[1]), a[2] + f64::from(n[2])]);
    let mean = [m[0] * inv, m[1] * inv, m[2] * inv];
    let var = ns.iter().map(|n| (0..3).map(|k| { let d = f64::from(n[k]) - mean[k]; d * d }).sum::<f64>()).sum::<f64>() * inv;
    var.max(0.0).sqrt() as f32
}

fn decode_normal(rgba: &[u8], i: usize) -> Option<[f32; 3]> {
    let o = i * 4;
    let n = [f32::from(rgba[o]) / 255.0 * 2.0 - 1.0, f32::from(rgba[o + 1]) / 255.0 * 2.0 - 1.0, f32::from(rgba[o + 2]) / 255.0 * 2.0 - 1.0];
    let l = math3::length(n);
    (l.is_finite() && l > 0.05).then(|| math3::scale(n, 1.0 / l))
}

fn cfg_is_finite(c: &SpecularCraftConfig) -> bool {
    [c.max_fibrous_spec_luma, c.min_hair_aniso_ribbon_contrast, c.max_hair_roughness_median,
        c.min_hair_roughness_median, c.min_beard_roughness_median, c.min_garment_roughness_median,
        c.max_skin_roughness_median, c.min_skin_roughness_median, c.min_skin_spec_p95, c.max_skin_spec_p99]
        .iter().all(|v| v.is_finite())
}

fn fail_report(msg: &str) -> SpecularCraftReport { SpecularCraftReport { passed: false, failures: vec![msg.into()], ..Default::default() } }
fn pct_opt(v: &mut [f32], q: f32, min_px: u32) -> Option<f32> { if v.len() < min_px as usize { None } else { v.sort_by(f32::total_cmp); Some(pct(v, q)) } }
#[inline] fn pct(s: &[f32], q: f32) -> f32 { if s.is_empty() { 0.0 } else { s[(dmath::round((s.len() - 1) as f32 * q.clamp(0.0, 1.0)) as usize).min(s.len() - 1)] } }
#[inline] fn is_fg(d: f32) -> bool { d.is_finite() && d > 1e-6 && d <= 1.0 }
#[inline] fn rgba_luma(rgba: &[u8], i: usize) -> f32 { let o = i * 4; (0.2126 * f32::from(rgba[o]) + 0.7152 * f32::from(rgba[o + 1]) + 0.0722 * f32::from(rgba[o + 2])) / 255.0 }
#[inline] fn rn(v: f32, s: f32) -> f64 { if !v.is_finite() || !s.is_finite() || s == 0.0 { 0.0 } else { let sf = f64::from(s); dmath::round_f64(f64::from(v) * sf) / sf } }

#[cfg(test)]
#[path = "specular_craft_tests.rs"]
mod tests;
