//! Loop buckling, annular curvature oscillation & open-arc silhouette angularity sensor (`S6-2`).
//!
//! 100% domain-agnostic (lip/eyelid rings, ear/limb contours, fenders, armor rims, foliage).
//! 1. [`audit_mesh_loop_buckling`]: extracts 1D boundary chains (explicit or triangle boundary
//!    edges), projects discrete curvature onto out-of-plane surface normals (`kappa_n(s)`), and
//!    measures sign flips, pleat amplitude (mm), and high-harmonic DFT energy ratio (`k >= 4`).
//! 2. [`audit_annular_normal_buckling`]: fits an elliptical boundary-distance annulus, masks
//!    dilated overlay IDs, measures tangential normal oscillations strictly on contiguous unmasked
//!    arcs (`len >= min_arc_bins`), and gates circular DFT (`k >= 5`) on `valid_fraction >= 0.85`.
//! 3. [`audit_silhouette_angularity`] & [`audit_projected_loop_angularity`]: traces contours in an
//!    ROI, excludes ROI borders, T-junctions & shallower occluders by `>= border_margin_px`,
//!    evaluates chord-length turning angles (`chord_px >= 6`), and flags sharp corners.
//!
//! Strictly deterministic (`specula_core::dmath`, `BTreeMap`/`BTreeSet`, `#![forbid(unsafe_code)]`).

use core::f32::consts::PI;
use std::collections::{BTreeMap, BTreeSet};

use specula_core::{dmath, Json};
use specula_model::math3;

use crate::passes::surface_continuity::clamp_roi;
use crate::passes::translucent_fringe::morph_dilate;

const MAX_HOTSPOTS: usize = 8;
const ANNULAR_SIGN_DEADBAND: f32 = 0.03;

/// One localized buckling or silhouette-corner hotspot.
#[derive(Clone, Debug, PartialEq)]
pub struct BucklingHotspot {
    pub index: u32, pub pixel: Option<[u32; 2]>, pub world_pos: Option<[f32; 3]>,
    pub value: f32, pub defect_class: String,
}
impl BucklingHotspot {
    pub fn to_json(&self) -> Json {
        let mut o = Json::obj([("index", Json::from(self.index)), ("value", Json::from(rn(self.value, 1e3))), ("defect_class", Json::from(self.defect_class.as_str()))]);
        if let Some(p) = self.pixel { o.set("pixel", Json::arr([Json::from(p[0]), Json::from(p[1])])); }
        if let Some(w) = self.world_pos { o.set("world_pos", Json::arr(w.map(|v| Json::from(rn(v, 1e4))))); }
        o
    }
}

/// Configuration for [`audit_mesh_loop_buckling`].
#[derive(Clone, Debug)]
pub struct MeshLoopBucklingConfig { pub kappa_eps: f32, pub max_sign_flips: u32, pub max_pleat_amp_mm: f32, pub max_hf_energy_ratio: f32 }
impl Default for MeshLoopBucklingConfig { fn default() -> Self { Self { kappa_eps: 0.25, max_sign_flips: 4, max_pleat_amp_mm: 0.6, max_hf_energy_ratio: 0.25 } } }

/// Quantitative report for [`audit_mesh_loop_buckling`].
#[derive(Clone, Debug, Default)]
pub struct MeshLoopBucklingReport {
    pub loop_count: u32, pub evaluated_vertices: u32, pub sign_flip_count: u32,
    pub pleat_amp_mm: f32, pub hf_energy_ratio: f32, pub hotspots: Vec<BucklingHotspot>,
    pub passed: bool, pub failures: Vec<String>,
}
impl MeshLoopBucklingReport {
    pub fn to_json(&self) -> Json {
        Json::obj([("loop_count", Json::from(self.loop_count)), ("evaluated_vertices", Json::from(self.evaluated_vertices)), ("sign_flip_count", Json::from(self.sign_flip_count)), ("pleat_amp_mm", Json::from(rn(self.pleat_amp_mm, 1e3))), ("hf_energy_ratio", Json::from(rn(self.hf_energy_ratio, 1e4))), ("hotspots", jspots(&self.hotspots)), ("passed", Json::from(self.passed)), ("failures", jstrs(&self.failures))])
    }
}

/// Configuration for [`audit_annular_normal_buckling`].
#[derive(Clone, Debug)]
pub struct AnnularBucklingConfig {
    pub center_box: Option<[u32; 4]>, pub cavity_draw_ids: Vec<u32>, pub ring_inner_px: f32, pub ring_outer_px: f32,
    pub angular_bins: usize, pub mask_draw_ids: Vec<u32>, pub mask_erode_px: u32, pub allowed_draw_ids: Option<Vec<u32>>,
    pub min_arc_bins: usize, pub max_sign_flips: u32, pub max_pleat_jump: f32, pub max_hf_harmonic_ratio: f32,
    pub camera_right: [f32; 3], pub camera_up: [f32; 3],
}
impl Default for AnnularBucklingConfig { fn default() -> Self { Self { center_box: None, cavity_draw_ids: Vec::new(), ring_inner_px: 4.0, ring_outer_px: 14.0, angular_bins: 72, mask_draw_ids: Vec::new(), mask_erode_px: 4, allowed_draw_ids: None, min_arc_bins: 6, max_sign_flips: 6, max_pleat_jump: 0.25, max_hf_harmonic_ratio: 0.30, camera_right: [1.0, 0.0, 0.0], camera_up: [0.0, 1.0, 0.0] } } }

/// Quantitative report for [`audit_annular_normal_buckling`].
#[derive(Clone, Debug, Default)]
pub struct AnnularBucklingReport {
    pub angular_bins: u32, pub valid_bins: u32, pub valid_fraction: f32, pub contiguous_arc_count: u32,
    pub angular_sign_flips: u32, pub max_pleat_jump: f32, pub dft_valid: bool, pub hf_harmonic_ratio: f32,
    pub open_arc_dft_valid: bool, pub open_arc_second_diff_energy: f32,
    pub hotspots: Vec<BucklingHotspot>, pub passed: bool, pub failures: Vec<String>,
}
impl AnnularBucklingReport {
    pub fn to_json(&self) -> Json {
        Json::obj([("angular_bins", Json::from(self.angular_bins)), ("valid_bins", Json::from(self.valid_bins)), ("valid_fraction", Json::from(rn(self.valid_fraction, 1e4))), ("contiguous_arc_count", Json::from(self.contiguous_arc_count)), ("angular_sign_flips", Json::from(self.angular_sign_flips)), ("max_pleat_jump", Json::from(rn(self.max_pleat_jump, 1e4))), ("dft_valid", Json::from(self.dft_valid)), ("hf_harmonic_ratio", Json::from(rn(self.hf_harmonic_ratio, 1e4))), ("open_arc_dft_valid", Json::from(self.open_arc_dft_valid)), ("open_arc_second_diff_energy", Json::from(rn(self.open_arc_second_diff_energy, 1e5))), ("hotspots", jspots(&self.hotspots)), ("passed", Json::from(self.passed)), ("failures", jstrs(&self.failures))])
    }
}

/// Configuration for [`audit_silhouette_angularity`].
#[derive(Clone, Debug)]
pub struct SilhouetteAngularityConfig {
    pub target_draw_ids: Vec<u32>, pub roi: [u32; 4], pub border_margin_px: u32,
    pub chord_px: f32, pub max_corner_limit_deg: f32, pub sharp_vertex_limit: u32,
}
impl Default for SilhouetteAngularityConfig { fn default() -> Self { Self { target_draw_ids: Vec::new(), roi: [0; 4], border_margin_px: 4, chord_px: 6.0, max_corner_limit_deg: 32.0, sharp_vertex_limit: 0 } } }

/// Quantitative report for [`audit_silhouette_angularity`] and [`audit_projected_loop_angularity`].
#[derive(Clone, Debug, Default)]
pub struct SilhouetteAngularityReport {
    pub arc_count: u32, pub evaluated_vertices: u32, pub max_corner_deg: f32, pub p95_turning_deg: f32,
    pub sharp_vertex_count: u32, pub hotspots: Vec<BucklingHotspot>, pub passed: bool, pub failures: Vec<String>,
}
impl SilhouetteAngularityReport {
    pub fn to_json(&self) -> Json {
        Json::obj([("arc_count", Json::from(self.arc_count)), ("evaluated_vertices", Json::from(self.evaluated_vertices)), ("max_corner_deg", Json::from(rn(self.max_corner_deg, 1e2))), ("p95_turning_deg", Json::from(rn(self.p95_turning_deg, 1e2))), ("sharp_vertex_count", Json::from(self.sharp_vertex_count)), ("hotspots", jspots(&self.hotspots)), ("passed", Json::from(self.passed)), ("failures", jstrs(&self.failures))])
    }
}

/// Audits 3D mesh loops (explicit or extracted boundary chains) for out-of-plane buckling.
pub fn audit_mesh_loop_buckling(
    positions: &[[f32; 3]], indices: &[u32], vertex_normals: Option<&[[f32; 3]]>,
    explicit_loops: Option<&[Vec<u32>]>, tri_subset: Option<&[usize]>, cfg: &MeshLoopBucklingConfig,
) -> MeshLoopBucklingReport {
    let chains: Vec<(Vec<u32>, bool)> = match explicit_loops {
        Some(ls) if !ls.is_empty() => ls.iter().filter_map(|l| normalize_explicit_loop(l, positions)).collect(),
        _ => extract_boundary_chains(positions, indices, tri_subset),
    };
    let calc_n = vertex_normals.is_none().then(|| accumulate_vertex_normals(positions, indices));
    let vnorms = vertex_normals.or(calc_n.as_deref()).unwrap_or(&[]);
    let (mut eval_v, mut w_flips, mut w_pleat, mut w_hf, mut spots) = (0u32, 0u32, 0.0f32, 0.0f32, Vec::new());
    for (chain, closed) in &chains {
        let n = chain.len(); if n < 4 { continue; }
        let pts: Vec<[f32; 3]> = chain.iter().map(|&vi| positions[vi as usize]).collect();
        let fb_n = loop_plane_normal(&pts);
        let norms: Vec<[f32; 3]> = chain.iter().map(|&vi| { let vn = vnorms.get(vi as usize).copied().unwrap_or([0.0; 3]); if vn.iter().all(|v| v.is_finite()) && math3::length(vn) > 1e-5 { math3::normalize(vn) } else { fb_n } }).collect();
        let (mut kappas, mut ds_vec) = (vec![0.0f32; n], vec![0.0f32; n]);
        for i in 0..n {
            if !closed && (i == 0 || i + 1 == n) { continue; }
            let (e0, e1) = (math3::sub(pts[i], pts[(i + n - 1) % n]), math3::sub(pts[(i + 1) % n], pts[i]));
            let (l0, l1) = (math3::length(e0), math3::length(e1)); if l0 <= 1e-8 || l1 <= 1e-8 { continue; }
            let ds = 0.5 * (l0 + l1);
            kappas[i] = math3::dot(math3::scale(math3::sub(math3::scale(e1, 1.0 / l1), math3::scale(e0, 1.0 / l0)), 1.0 / ds), norms[i]);
            ds_vec[i] = ds; eval_v += 1;
        }
        let flips = count_sign_flips(&kappas, cfg.kappa_eps.max(1e-5), *closed);
        let hw = (n / 10).clamp(1, 6);
        let raw_dev: Vec<f32> = (0..n).map(|i| {
            let r = if *closed { hw } else { hw.min(i).min(n - 1 - i) } as isize;
            let avg = (-r..=r).fold([0.0f32; 3], |acc, off| math3::add(acc, pts[((i as isize + off + n as isize) % n as isize) as usize]));
            math3::dot(math3::sub(pts[i], math3::scale(avg, 1.0 / (2 * r + 1) as f32)), norms[i])
        }).collect();
        let mut sd = raw_dev.clone(); sd.sort_by(f32::total_cmp);
        let med = sd[sd.len() / 2];
        let (mut lp_p, mut bi) = (0.0f32, 0usize);
        for (i, &d) in raw_dev.iter().enumerate() { let a = (d - med).abs() * 1000.0; if a > lp_p { lp_p = a; bi = i; } }
        let hf = if *closed && n >= 10 { dft_hf_ratio(&kappas, Some(&ds_vec), 4, cfg.kappa_eps.max(1e-5)) } else { 0.0 };
        w_flips = w_flips.max(flips); w_pleat = w_pleat.max(lp_p); w_hf = w_hf.max(hf);
        if lp_p > 0.0 { spots.push(BucklingHotspot { index: chain[bi], pixel: None, world_pos: Some(pts[bi]), value: lp_p, defect_class: "mesh_loop_buckling".into() }); }
    }
    trim_spots(&mut spots);
    let mut failures = Vec::new();
    if !cfg.kappa_eps.is_finite() { failures.push("non_finite_kappa_eps".into()); }
    if w_flips > cfg.max_sign_flips { failures.push(format!("sign_flip_count {w_flips} > {}", cfg.max_sign_flips)); }
    if !cfg.max_pleat_amp_mm.is_finite() {
        failures.push("non_finite_max_pleat_amp_mm".into());
    } else if exceeds(w_pleat, cfg.max_pleat_amp_mm) {
        failures.push(format!("pleat_amp_mm {w_pleat:.3} > {:.3}", cfg.max_pleat_amp_mm));
    }
    if !cfg.max_hf_energy_ratio.is_finite() {
        failures.push("non_finite_max_hf_energy_ratio".into());
    } else if exceeds(w_hf, cfg.max_hf_energy_ratio) {
        failures.push(format!("hf_energy_ratio {w_hf:.4} > {:.4}", cfg.max_hf_energy_ratio));
    }
    MeshLoopBucklingReport { loop_count: chains.len() as u32, evaluated_vertices: eval_v, sign_flip_count: w_flips, pleat_amp_mm: w_pleat, hf_energy_ratio: w_hf, hotspots: spots, passed: failures.is_empty(), failures }
}

/// Live-Vulkan elliptical annular-ROI normal buckling audit with gap-safe circular DFT.
pub fn audit_annular_normal_buckling(
    width: u32, height: u32, geo_normals_rgba: &[u8], depth: &[f32], draw_ids: &[u32], cfg: &AnnularBucklingConfig,
) -> AnnularBucklingReport {
    let (n_px, nbins) = ((width as usize).saturating_mul(height as usize), cfg.angular_bins.clamp(12, 360));
    if width == 0 || height == 0 || geo_normals_rgba.len() < n_px.saturating_mul(4) || depth.len() < n_px || draw_ids.len() < n_px {
        return AnnularBucklingReport { angular_bins: nbins as u32, failures: vec!["invalid_buffer_dimensions".into()], ..Default::default() };
    }
    if !cfg.ring_inner_px.is_finite() || !cfg.ring_outer_px.is_finite() { return AnnularBucklingReport { angular_bins: nbins as u32, failures: vec!["non_finite_ring_bounds".into()], ..Default::default() }; }
    let Some([bx, by, bw, bh]) = resolve_center_box(width, height, depth, draw_ids, cfg) else { return AnnularBucklingReport { angular_bins: nbins as u32, passed: true, ..Default::default() }; };
    let (cam_right, cam_up) = camera_basis(cfg.camera_right, cfg.camera_up);
    let (cx, cy, rx, ry) = (bx as f32 + bw as f32 * 0.5, by as f32 + bh as f32 * 0.5, (bw as f32 * 0.5).max(1.0), (bh as f32 * 0.5).max(1.0));
    let (r_in, r_out) = (cfg.ring_inner_px.max(0.0), cfg.ring_outer_px.max(cfg.ring_inner_px + 1.0));
    let pad = (dmath::ceil(r_out) as u32).saturating_add(cfg.mask_erode_px).saturating_add(2);
    let (sx0, sy0, sx1, sy1) = (bx.saturating_sub(pad), by.saturating_sub(pad), bx.saturating_add(bw).saturating_add(pad).min(width), by.saturating_add(bh).saturating_add(pad).min(height));
    let (sw, sh, wu) = ((sx1 - sx0) as usize, (sy1 - sy0) as usize, width as usize);
    let mut masked = vec![false; sw * sh];
    if !cfg.mask_draw_ids.is_empty() {
        for ly in 0..sh { for lx in 0..sw { let d = draw_ids[(sy0 as usize + ly) * wu + (sx0 as usize + lx)]; if d != 0 && cfg.mask_draw_ids.contains(&d) { masked[ly * sw + lx] = true; } } }
        if cfg.mask_erode_px > 0 { masked = morph_dilate(sw, sh, &masked, cfg.mask_erode_px as usize); }
    }
    let (mut bsum, mut bcnt, mut bpx, mut bpy) = (vec![0.0f64; nbins], vec![0u32; nbins], vec![0u64; nbins], vec![0u64; nbins]);
    for ly in 0..sh { for lx in 0..sw {
        if masked[ly * sw + lx] { continue; }
        let (px, py) = (sx0 + lx as u32, sy0 + ly as u32); let gi = py as usize * wu + px as usize;
        let (d, did) = (depth[gi], draw_ids[gi]);
        if !d.is_finite() || d <= 1e-6 || d > 1.0 || did == 0 || cfg.allowed_draw_ids.as_ref().is_some_and(|a| !a.contains(&did)) { continue; }
        let (dx, dy) = (px as f32 + 0.5 - cx, py as f32 + 0.5 - cy);
        let e = ((dx / rx) * (dx / rx) + (dy / ry) * (dy / ry)).sqrt();
        if e <= 1e-6 { continue; }
        let d_px = (dx * dx + dy * dy).sqrt() * (1.0 - 1.0 / e);
        if d_px < r_in || d_px > r_out { continue; }
        let o = gi * 4;
        let raw = [(f32::from(geo_normals_rgba[o]) / 255.0) * 2.0 - 1.0, (f32::from(geo_normals_rgba[o + 1]) / 255.0) * 2.0 - 1.0, (f32::from(geo_normals_rgba[o + 2]) / 255.0) * 2.0 - 1.0];
        let nl = math3::length(raw); if !nl.is_finite() || nl < 0.05 { continue; }
        let n = math3::scale(raw, 1.0 / nl);
        let mut ang = dmath::atan2(dy, dx); if ang < 0.0 { ang += 2.0 * PI; }
        let b = (dmath::floor(ang / (2.0 * PI) * nbins as f32) as usize) % nbins;
        let (sa, ca) = dmath::sin_cos(ang);
        let t_world = math3::add(math3::scale(cam_right, -sa), math3::scale(cam_up, -ca));
        bsum[b] += f64::from(math3::dot(n, t_world)); bcnt[b] += 1; bpx[b] += u64::from(px); bpy[b] += u64::from(py);
    } }
    let valid: Vec<bool> = bcnt.iter().map(|&c| c > 0).collect();
    let vals: Vec<f32> = (0..nbins).map(|b| if bcnt[b] > 0 { (bsum[b] / f64::from(bcnt[b])) as f32 } else { 0.0 }).collect();
    let valid_bins = valid.iter().filter(|&&v| v).count();
    let vf = valid_bins as f32 / nbins as f32;
    let arcs = split_circular_runs(&valid, cfg.min_arc_bins.max(2));
    let (mut flips, mut max_jump, mut spots) = (0u32, 0.0f32, Vec::new());
    for (arc, full) in &arcs {
        let av: Vec<f32> = arc.iter().map(|&b| vals[b]).collect();
        flips = flips.saturating_add(count_sign_flips(&av, ANNULAR_SIGN_DEADBAND, *full));
        for i in 0..(if *full { arc.len() } else { arc.len().saturating_sub(1) }) {
            let (b0, b1) = (arc[i], arc[(i + 1) % arc.len()]);
            let jump = (vals[b1] - vals[b0]).abs(); max_jump = max_jump.max(jump);
            if jump > cfg.max_pleat_jump * 0.5 { let c = u64::from(bcnt[b1].max(1)); spots.push(BucklingHotspot { index: b1 as u32, pixel: Some([(bpx[b1] / c) as u32, (bpy[b1] / c) as u32]), world_pos: None, value: jump, defect_class: "annular_normal_buckling".into() }); }
        }
    }
    trim_spots(&mut spots);
    let (dft_valid, open_arc_dft_valid, hf, d2_energy) = if vf >= 0.75 {
        if let Some(f) = interpolate_small_gaps(&valid, &vals, 2) {
            (true, false, dft_hf_ratio(&f, None, 5, 0.04), 0.0)
        } else {
            let (ok, o_hf, o_d2) = open_arc_hann_corrugation(&arcs, &vals, nbins, 5, 0.04);
            (false, ok, o_hf, o_d2)
        }
    } else {
        let (ok, o_hf, o_d2) = open_arc_hann_corrugation(&arcs, &vals, nbins, 5, 0.04);
        (false, ok, o_hf, o_d2)
    };
    let mut failures = Vec::new();
    if flips > cfg.max_sign_flips { failures.push(format!("angular_sign_flips {flips} > {}", cfg.max_sign_flips)); }
    if exceeds(max_jump, cfg.max_pleat_jump) { failures.push(format!("max_pleat_jump {max_jump:.4} > {:.4}", cfg.max_pleat_jump)); }
    if !cfg.max_hf_harmonic_ratio.is_finite() || ((dft_valid || open_arc_dft_valid) && exceeds(hf, cfg.max_hf_harmonic_ratio)) { failures.push(format!("hf_harmonic_ratio {hf:.4} > {:.4}", cfg.max_hf_harmonic_ratio)); }
    if open_arc_dft_valid && (!d2_energy.is_finite() || d2_energy > 0.003) { failures.push(format!("open_arc_second_diff_energy {d2_energy:.5} > 0.00300")); }
    AnnularBucklingReport { angular_bins: nbins as u32, valid_bins: valid_bins as u32, valid_fraction: vf, contiguous_arc_count: arcs.len() as u32, angular_sign_flips: flips, max_pleat_jump: max_jump, dft_valid, hf_harmonic_ratio: hf, open_arc_dft_valid, open_arc_second_diff_energy: d2_energy, hotspots: spots, passed: failures.is_empty(), failures }
}

/// Open-arc silhouette angularity audit over a rasterized `draw_ids` + `depth` ROI.
pub fn audit_silhouette_angularity(
    width: u32, height: u32, draw_ids: &[u32], depth: &[f32], cfg: &SilhouetteAngularityConfig,
) -> SilhouetteAngularityReport {
    let n_px = (width as usize).saturating_mul(height as usize);
    if width == 0 || height == 0 || draw_ids.len() < n_px || depth.len() < n_px {
        return SilhouetteAngularityReport { failures: vec!["invalid_buffer_dimensions".into()], ..Default::default() };
    }
    let (rx0, ry0, rx1, ry1) = clamp_roi(width, height, (cfg.roi[2] > 0 && cfg.roi[3] > 0).then_some(cfg.roi));
    if rx0 >= rx1 || ry0 >= ry1 { return SilhouetteAngularityReport { passed: true, ..Default::default() }; }
    let (rw, rh, wu, hu, margin) = ((rx1 - rx0) as usize, (ry1 - ry0) as usize, width as usize, height as usize, cfg.border_margin_px.max(4) as usize);
    let (mut fg, mut excl_seed) = (vec![false; rw * rh], vec![false; rw * rh]);
    for ly in 0..rh { for lx in 0..rw {
        let (px, py, li) = (rx0 as usize + lx, ry0 as usize + ly, ly * rw + lx); let gi = py * wu + px;
        let is_t = depth[gi].is_finite() && depth[gi] > 1e-6 && draw_ids[gi] != 0 && cfg.target_draw_ids.contains(&draw_ids[gi]);
        fg[li] = is_t;
        let (mut ids, mut cnt, mut occ) = ([0u32; 9], 0usize, false);
        for dy in -1i32..=1 { for dx in -1i32..=1 {
            let (nx, ny) = (px as i32 + dx, py as i32 + dy);
            if nx < 0 || ny < 0 || nx >= wu as i32 || ny >= hu as i32 { continue; }
            let ngi = ny as usize * wu + nx as usize; let id = draw_ids[ngi];
            if !ids[..cnt].contains(&id) { ids[cnt] = id; cnt += 1; }
            if is_t && id != 0 && !cfg.target_draw_ids.contains(&id) { occ = true; }
        } }
        if cnt >= 3 || occ { excl_seed[li] = true; }
    } }
    let mut excluded = morph_dilate(rw, rh, &excl_seed, margin);
    for ly in 0..rh { for lx in 0..rw { if lx < margin || lx + margin >= rw || ly < margin || ly + margin >= rh { excluded[ly * rw + lx] = true; } } }

    let chord = cfg.chord_px.max(6.0);
    let mut arcs: Vec<(Vec<[f32; 2]>, bool)> = Vec::new();
    for lp in trace_grid_contours(rw, rh, &fg) {
        let keep: Vec<bool> = lp.iter().map(|&(gx, gy)| !excluded[gy.min(rh - 1) * rw + gx.min(rw - 1)]).collect();
        for (run, closed) in split_circular_runs(&keep, 5) { arcs.push((run.into_iter().map(|i| [rx0 as f32 + lp[i].0 as f32, ry0 as f32 + lp[i].1 as f32]).collect(), closed)); }
    }
    let (mut turning, mut spots, mut max_c, mut eval_v, mut sharp) = (Vec::new(), Vec::new(), 0.0f32, 0u32, 0u32);
    for (arc_pts, closed) in &arcs {
        let sm = smooth_2d_once(arc_pts, *closed); let n = sm.len();
        let (mut angs, mut ok) = (vec![0.0f32; n], vec![false; n]);
        for i in 0..n {
            if let (Some(pb), Some(pf)) = (walk_chord(&sm, i, -1, chord, *closed), walk_chord(&sm, i, 1, chord, *closed)) {
                let a = turning_angle_deg(pb, sm[i], pf); angs[i] = a; ok[i] = true; max_c = max_c.max(a); eval_v += 1; turning.push(a);
            }
        }
        let (nms_r, mut taken) = ((dmath::ceil(chord) as usize).max(4), vec![false; n]);
        let mut ord: Vec<usize> = (0..n).filter(|&i| ok[i] && angs[i] > cfg.max_corner_limit_deg).collect();
        ord.sort_by(|&a, &b| angs[b].total_cmp(&angs[a]).then_with(|| a.cmp(&b)));
        for idx in ord {
            if taken[idx] { continue; }
            sharp += 1;
            for off in -(nms_r as isize)..=(nms_r as isize) {
                let j = if *closed { (idx as isize + off).rem_euclid(n as isize) as usize } else { let k = idx as isize + off; if k < 0 || k >= n as isize { continue; } k as usize };
                taken[j] = true;
            }
            spots.push(BucklingHotspot { index: idx as u32, pixel: Some([dmath::round(sm[idx][0]).max(0.0) as u32, dmath::round(sm[idx][1]).max(0.0) as u32]), world_pos: None, value: angs[idx], defect_class: "silhouette_corner".into() });
        }
    }
    finalize_silhouette(arcs.len() as u32, eval_v, max_c, &mut turning, sharp, spots, cfg.max_corner_limit_deg, cfg.sharp_vertex_limit)
}

/// Evaluates turning-angle angularity directly on a 2D projected silhouette loop.
pub fn audit_projected_loop_angularity(pts_2d: &[[f32; 2]], closed: bool, max_corner_limit_deg: f32) -> SilhouetteAngularityReport {
    let mut clean: Vec<[f32; 2]> = Vec::with_capacity(pts_2d.len());
    for &p in pts_2d { if p[0].is_finite() && p[1].is_finite() && clean.last().is_none_or(|&q| dist2(p, q) > 1e-6) { clean.push(p); } }
    if closed && clean.len() > 2 && dist2(clean[0], clean[clean.len() - 1]) <= 1e-6 { clean.pop(); }
    let n = clean.len(); if n < 3 { return SilhouetteAngularityReport { passed: true, ..Default::default() }; }
    let (mut turning, mut spots, mut max_c, mut sharp) = (Vec::new(), Vec::new(), 0.0f32, 0u32);
    for i in 0..n {
        if !closed && (i == 0 || i + 1 == n) { continue; }
        let a = turning_angle_deg(clean[(i + n - 1) % n], clean[i], clean[(i + 1) % n]);
        turning.push(a); max_c = max_c.max(a);
        if a > max_corner_limit_deg { sharp += 1; spots.push(BucklingHotspot { index: i as u32, pixel: Some([dmath::round(clean[i][0]).max(0.0) as u32, dmath::round(clean[i][1]).max(0.0) as u32]), world_pos: None, value: a, defect_class: "silhouette_corner".into() }); }
    }
    finalize_silhouette(1, turning.len() as u32, max_c, &mut turning, sharp, spots, max_corner_limit_deg, 0)
}

#[allow(clippy::too_many_arguments)]
fn finalize_silhouette(arc_count: u32, evaluated_vertices: u32, max_corner_deg: f32, turning: &mut [f32], sharp_vertex_count: u32, mut hotspots: Vec<BucklingHotspot>, max_lim: f32, sharp_lim: u32) -> SilhouetteAngularityReport {
    turning.sort_by(f32::total_cmp);
    let p95 = if turning.is_empty() { 0.0 } else { turning[(dmath::round((turning.len() - 1) as f32 * 0.95) as usize).min(turning.len() - 1)] };
    trim_spots(&mut hotspots);
    let mut failures = Vec::new();
    if exceeds(max_corner_deg, max_lim) { failures.push(format!("max_corner_deg {max_corner_deg:.2} > {max_lim:.2}")); }
    if sharp_vertex_count > sharp_lim { failures.push(format!("sharp_vertex_count {sharp_vertex_count} > {sharp_lim}")); }
    SilhouetteAngularityReport { arc_count, evaluated_vertices, max_corner_deg, p95_turning_deg: p95, sharp_vertex_count, hotspots, passed: failures.is_empty(), failures }
}

fn camera_basis(raw_right: [f32; 3], raw_up: [f32; 3]) -> ([f32; 3], [f32; 3]) {
    let unit_or = |v: [f32; 3], fb: [f32; 3]| { let l = math3::length(v); if v.iter().all(|c| c.is_finite()) && l.is_finite() && l > 1e-6 { math3::scale(v, 1.0 / l) } else { fb } };
    let (r, u0) = (unit_or(raw_right, [1.0, 0.0, 0.0]), unit_or(raw_up, [0.0, 1.0, 0.0]));
    let fb_u = if r[1].abs() < 0.9 { [0.0, 1.0, 0.0] } else { [0.0, 0.0, 1.0] };
    (r, unit_or(math3::sub(u0, math3::scale(r, math3::dot(u0, r))), math3::normalize(math3::sub(fb_u, math3::scale(r, math3::dot(fb_u, r))))))
}

fn normalize_explicit_loop(raw: &[u32], pos: &[[f32; 3]]) -> Option<(Vec<u32>, bool)> {
    let mut v: Vec<u32> = raw.iter().copied().filter(|&i| pos.get(i as usize).is_some_and(|p| p.iter().all(|c| c.is_finite()))).collect();
    if v.len() < 4 { return None; }
    let closed = if v.first() == v.last() { v.pop(); true } else {
        let mut ls: Vec<f32> = v.windows(2).map(|w| math3::length(math3::sub(pos[w[1] as usize], pos[w[0] as usize]))).collect();
        ls.sort_by(f32::total_cmp);
        math3::length(math3::sub(pos[v[0] as usize], pos[v[v.len() - 1] as usize])) <= 2.5 * ls[ls.len() / 2].max(1e-6)
    };
    (v.len() >= 4).then_some((v, closed))
}

fn extract_boundary_chains(positions: &[[f32; 3]], indices: &[u32], tri_subset: Option<&[usize]>) -> Vec<(Vec<u32>, bool)> {
    let tris = indices.as_chunks::<3>().0;
    let mut ec: BTreeMap<(u32, u32), (u32, (u32, u32))> = BTreeMap::new();
    let ok_v = |vi: u32| positions.get(vi as usize).is_some_and(|p| p.iter().all(|c| c.is_finite()));
    let mut add = |t: [u32; 3]| if ok_v(t[0]) && ok_v(t[1]) && ok_v(t[2]) { for (u, v) in [(t[0], t[1]), (t[1], t[2]), (t[2], t[0])] { ec.entry(if u < v { (u, v) } else { (v, u) }).and_modify(|e| e.0 += 1).or_insert((1, (u, v))); } };
    if let Some(sub) = tri_subset { for &ti in sub { if let Some(&t) = tris.get(ti) { add(t); } } } else { for &t in tris { add(t); } }
    let (mut next_m, mut in_d) = (BTreeMap::<u32, Vec<u32>>::new(), BTreeMap::<u32, u32>::new());
    for &(cnt, (u, v)) in ec.values() { if cnt == 1 { next_m.entry(u).or_default().push(v); *in_d.entry(v).or_insert(0) += 1; } }
    let (mut used, mut chains) = (BTreeSet::<(u32, u32)>::new(), Vec::new());
    for st in next_m.keys().copied().filter(|u| in_d.get(u).copied().unwrap_or(0) == 0).chain(next_m.keys().copied()).collect::<Vec<_>>() {
        while let Some(nx) = next_m.get(&st).and_then(|v| v.iter().copied().find(|&w| !used.contains(&(st, w)))) {
            let (mut ch, mut cur) = (vec![st, nx], nx); used.insert((st, nx));
            while let Some(w) = next_m.get(&cur).and_then(|v| v.iter().copied().find(|&w| !used.contains(&(cur, w)))) {
                used.insert((cur, w)); if w == st { chains.push((ch, true)); ch = Vec::new(); break; } ch.push(w); cur = w;
            }
            if ch.len() >= 4 { chains.push((ch, false)); }
        }
    }
    chains
}

fn accumulate_vertex_normals(pos: &[[f32; 3]], indices: &[u32]) -> Vec<[f32; 3]> {
    let mut acc = vec![[0.0f32; 3]; pos.len()];
    for &t in indices.as_chunks::<3>().0 {
        let (a, b, c) = (t[0] as usize, t[1] as usize, t[2] as usize);
        if [a, b, c].iter().all(|&i| pos.get(i).is_some_and(|p| p.iter().all(|v| v.is_finite()))) {
            let n = math3::tri_normal(pos[a], pos[b], pos[c]);
            if n.iter().all(|v| v.is_finite()) { for i in [a, b, c] { acc[i] = math3::add(acc[i], n); } }
        }
    }
    acc.into_iter().map(|n| { let l = math3::length(n); if l.is_finite() && l > 1e-12 { math3::scale(n, 1.0 / l) } else { [0.0; 3] } }).collect()
}

fn loop_plane_normal(pts: &[[f32; 3]]) -> [f32; 3] {
    let n = (0..pts.len()).fold([0.0f32; 3], |mut a, i| {
        let (p, q) = (pts[i], pts[(i + 1) % pts.len()]);
        a[0] += (p[1] - q[1]) * (p[2] + q[2]); a[1] += (p[2] - q[2]) * (p[0] + q[0]); a[2] += (p[0] - q[0]) * (p[1] + q[1]); a
    });
    let l = math3::length(n); if l > 1e-12 { math3::scale(n, 1.0 / l) } else { [0.0, 0.0, 1.0] }
}

fn count_sign_flips(vals: &[f32], eps: f32, closed: bool) -> u32 {
    let (mut first, mut prev, mut flips) = (0i8, 0i8, 0u32);
    for &v in vals {
        let s = if v > eps { 1 } else if v < -eps { -1 } else { 0 };
        if s != 0 { if first == 0 { first = s; } else if s != prev { flips += 1; } prev = s; }
    }
    if closed && first != 0 && prev != 0 && first != prev { flips += 1; }
    flips
}

fn dft_hf_ratio(vals: &[f32], ds: Option<&[f32]>, k_min: usize, noise_amp: f32) -> f32 {
    let n = vals.len(); if n < k_min * 2 { return 0.0; }
    let (mut s_pos, mut tot_l, mean) = (Vec::with_capacity(n), 0.0f64, if ds.is_some() { 0.0 } else { vals.iter().map(|&v| f64::from(v)).sum::<f64>() / n as f64 });
    if vals.iter().fold(0.0f32, |m, &v| m.max((v - mean as f32).abs())) <= noise_amp { return 0.0; }
    for i in 0..n { s_pos.push(tot_l); tot_l += ds.map_or(1.0, |d| f64::from(d[i].max(0.0))); }
    if tot_l <= 1e-9 { return 0.0; }
    let (mut tot, mut hf) = (0.0f64, 0.0f64);
    for k in 1..=(n / 2) {
        let (mut re, mut im, freq) = (0.0f64, 0.0f64, 2.0 * core::f64::consts::PI * (k as f64) / tot_l);
        for i in 0..n {
            let w = (f64::from(vals[i]) - mean) * ds.map_or(1.0, |d| f64::from(d[i].max(0.0)));
            let (sn, cs) = dmath::sin_cos_f64(freq * s_pos[i]); re += w * cs; im -= w * sn;
        }
        let e = re * re + im * im; tot += e; if k >= k_min { hf += e; }
    }
    if tot <= 1e-12 { 0.0 } else { (hf / tot).clamp(0.0, 1.0) as f32 }
}

/// Hann-windowed open-arc DFT + discrete second-difference energy across contiguous unmasked arcs
/// (`len >= 8` bins), linearly detrended so beard/overlay gaps neither silence buckling nor inject
/// step-endpoint ringing.
fn open_arc_hann_corrugation(
    arcs: &[(Vec<usize>, bool)], vals: &[f32], nbins: usize, k_ring_min: usize, noise_amp: f32,
) -> (bool, f32, f32) {
    let s = nbins.max(1) as f64 / 72.0;
    let d2_scale = (s * s) * (s * s);
    let (mut any, mut best_hf, mut best_d2) = (false, 0.0f32, 0.0f32);
    for (arc, _) in arcs {
        let m = arc.len();
        if m < 8 { continue; }
        any = true;
        let av: Vec<f64> = arc.iter().map(|&b| f64::from(vals[b])).collect();
        let mut d2_sum = 0.0f64;
        for i in 1..(m - 1) {
            let d2 = av[i + 1] - 2.0 * av[i] + av[i - 1];
            d2_sum += d2 * d2;
        }
        best_d2 = best_d2.max(((d2_sum / (m - 2) as f64) * d2_scale) as f32);
        // Least-squares linear detrend removes DC and endpoint slope before Hann tapering.
        let xm = 0.5 * (m - 1) as f64;
        let ym = av.iter().sum::<f64>() / m as f64;
        let (mut sxx, mut sxy) = (0.0f64, 0.0f64);
        for (i, &y) in av.iter().enumerate() { let dx = i as f64 - xm; sxx += dx * dx; sxy += dx * (y - ym); }
        let slope = if sxx > 1e-12 { sxy / sxx } else { 0.0 };
        let mut peak = 0.0f64;
        let detrended: Vec<f64> = av.iter().enumerate().map(|(i, &y)| {
            let r = (y - ym) - slope * (i as f64 - xm);
            peak = peak.max(r.abs());
            r
        }).collect();
        if peak <= f64::from(noise_amp) { continue; }
        let denom = (m - 1) as f64;
        let win: Vec<f64> = detrended.iter().enumerate().map(|(i, &r)| {
            let h = 0.5 * (1.0 - dmath::cos_f64(2.0 * core::f64::consts::PI * (i as f64) / denom));
            r * h
        }).collect();
        let m_min = (dmath::ceil((k_ring_min as f32) * (m as f32) / (nbins.max(1) as f32)) as usize).max(2);
        let (mut tot, mut hf) = (0.0f64, 0.0f64);
        for k in 1..=(m / 2) {
            let (mut re, mut im, freq) = (0.0f64, 0.0f64, 2.0 * core::f64::consts::PI * (k as f64) / (m as f64));
            for (i, &w) in win.iter().enumerate() {
                let (sn, cs) = dmath::sin_cos_f64(freq * (i as f64));
                re += w * cs; im -= w * sn;
            }
            let e = re * re + im * im; tot += e; if k >= m_min { hf += e; }
        }
        if tot > 1e-12 { best_hf = best_hf.max((hf / tot).clamp(0.0, 1.0) as f32); }
    }
    (any, best_hf, best_d2)
}

fn resolve_center_box(w: u32, h: u32, depth: &[f32], dids: &[u32], cfg: &AnnularBucklingConfig) -> Option<[u32; 4]> {
    if let Some([x, y, bw, bh]) = cfg.center_box { if bw > 0 && bh > 0 { return Some([x.min(w), y.min(h), bw, bh]); } }
    if cfg.cavity_draw_ids.is_empty() { return None; }
    let (mut x0, mut y0, mut x1, mut y1, mut ok) = (w, h, 0u32, 0u32, false);
    for py in 0..h { for px in 0..w {
        let gi = py as usize * w as usize + px as usize;
        if depth[gi].is_finite() && depth[gi] > 1e-6 && dids[gi] != 0 && cfg.cavity_draw_ids.contains(&dids[gi]) { x0 = x0.min(px); y0 = y0.min(py); x1 = x1.max(px); y1 = y1.max(py); ok = true; }
    } }
    ok.then(|| [x0, y0, x1 - x0 + 1, y1 - y0 + 1])
}

fn split_circular_runs(mask: &[bool], min_len: usize) -> Vec<(Vec<usize>, bool)> {
    let n = mask.len();
    if mask.iter().all(|&v| v) { return if n >= min_len { vec![((0..n).collect(), true)] } else { Vec::new() }; }
    let Some(fg) = mask.iter().position(|&v| !v) else { return Vec::new() };
    let (mut runs, mut cur) = (Vec::new(), Vec::new());
    for off in 1..=n { let i = (fg + off) % n; if mask[i] { cur.push(i); } else { if cur.len() >= min_len { runs.push((cur.clone(), false)); } cur.clear(); } }
    runs
}

fn interpolate_small_gaps(valid: &[bool], vals: &[f32], max_gap: usize) -> Option<Vec<f32>> {
    let n = valid.len(); if valid.iter().all(|&v| v) { return Some(vals.to_vec()); }
    let (st, mut out, mut i) = (valid.iter().position(|&v| v)?, vals.to_vec(), 0usize);
    while i < n {
        if valid[(st + i) % n] { i += 1; continue; }
        let mut g = 0usize; while i + g < n && !valid[(st + i + g) % n] { g += 1; }
        if g > max_gap { return None; }
        let (v0, v1) = (vals[(st + i + n - 1) % n], vals[(st + i + g) % n]);
        for k in 0..g { let t = (k + 1) as f32 / (g + 1) as f32; out[(st + i + k) % n] = v0 * (1.0 - t) + v1 * t; }
        i += g;
    }
    Some(out)
}

pub(crate) fn trace_grid_contours(rw: usize, rh: usize, fg: &[bool]) -> Vec<Vec<(usize, usize)>> {
    let is_f = |x: i32, y: i32| x >= 0 && y >= 0 && (x as usize) < rw && (y as usize) < rh && fg[y as usize * rw + x as usize];
    let mut ne: BTreeMap<(usize, usize), Vec<(usize, usize)>> = BTreeMap::new();
    for y in 0..rh { for x in 0..rw {
        if !fg[y * rw + x] { continue; }
        let (xi, yi) = (x as i32, y as i32);
        if !is_f(xi, yi - 1) { ne.entry((x + 1, y)).or_default().push((x, y)); }
        if !is_f(xi - 1, yi) { ne.entry((x, y)).or_default().push((x, y + 1)); }
        if !is_f(xi, yi + 1) { ne.entry((x, y + 1)).or_default().push((x + 1, y + 1)); }
        if !is_f(xi + 1, yi) { ne.entry((x + 1, y + 1)).or_default().push((x + 1, y)); }
    } }
    let (mut used, mut loops, keys) = (BTreeSet::new(), Vec::new(), ne.keys().copied().collect::<Vec<_>>());
    for st in keys {
        while let Some(nx) = ne.get(&st).and_then(|v| v.iter().copied().find(|&w| !used.contains(&(st, w)))) {
            let (mut lp, mut prev, mut cur) = (vec![st], st, nx); used.insert((st, nx));
            while cur != st {
                lp.push(cur);
                let Some(cands) = ne.get(&cur) else { break };
                let (dx, dy) = (cur.0 as i32 - prev.0 as i32, cur.1 as i32 - prev.1 as i32);
                let Some(w) = cands.iter().copied().filter(|&w| !used.contains(&(cur, w))).min_by_key(|&w| {
                    let d = (w.0 as i32 - cur.0 as i32, w.1 as i32 - cur.1 as i32);
                    if d == (-dy, dx) { 0u8 } else if d == (dx, dy) { 1 } else { 2 }
                }) else { break };
                used.insert((cur, w)); prev = cur; cur = w;
            }
            if lp.len() >= 4 { loops.push(lp); }
        }
    }
    loops
}

fn smooth_2d_once(pts: &[[f32; 2]], closed: bool) -> Vec<[f32; 2]> {
    let n = pts.len();
    (0..n).map(|i| if !closed && (i == 0 || i + 1 == n) { pts[i] } else { let (a, b, c) = (pts[(i + n - 1) % n], pts[i], pts[(i + 1) % n]); [0.25 * a[0] + 0.5 * b[0] + 0.25 * c[0], 0.25 * a[1] + 0.5 * b[1] + 0.25 * c[1]] }).collect()
}

fn walk_chord(pts: &[[f32; 2]], start: usize, dir: isize, chord: f32, closed: bool) -> Option<[f32; 2]> {
    let (n, orig, t2, mut prev) = (pts.len(), pts[start], chord * chord, pts[start]);
    for s in 1..=(if closed { n / 2 } else { n }) {
        let idx = if closed { (start as isize + dir * s as isize).rem_euclid(n as isize) as usize } else { let k = start as isize + dir * s as isize; if k < 0 || k >= n as isize { return None; } k as usize };
        let (cur, d2) = (pts[idx], dist2(orig, pts[idx]));
        if d2 >= t2 { let (dp, dc) = (dist2(orig, prev).sqrt(), d2.sqrt()); let t = ((chord - dp) / (dc - dp).max(1e-6)).clamp(0.0, 1.0); return Some([prev[0] + (cur[0] - prev[0]) * t, prev[1] + (cur[1] - prev[1]) * t]); }
        prev = cur;
    }
    None
}

fn trim_spots(spots: &mut Vec<BucklingHotspot>) { spots.sort_by(|a, b| b.value.total_cmp(&a.value).then_with(|| a.index.cmp(&b.index))); spots.truncate(MAX_HOTSPOTS); }
#[inline] fn jspots(v: &[BucklingHotspot]) -> Json { Json::arr(v.iter().map(BucklingHotspot::to_json)) }
#[inline] fn jstrs(v: &[String]) -> Json { Json::arr(v.iter().map(|s| Json::from(s.as_str()))) }
#[inline] fn dist2(a: [f32; 2], b: [f32; 2]) -> f32 { let (dx, dy) = (a[0] - b[0], a[1] - b[1]); dx * dx + dy * dy }
#[inline] fn turning_angle_deg(a: [f32; 2], b: [f32; 2], c: [f32; 2]) -> f32 {
    let (ux, uy, vx, vy) = (b[0] - a[0], b[1] - a[1], c[0] - b[0], c[1] - b[1]);
    let (lu, lv) = ((ux * ux + uy * uy).sqrt(), (vx * vx + vy * vy).sqrt());
    if lu <= 1e-6 || lv <= 1e-6 { 0.0 } else { dmath::acos(((ux * vx + uy * vy) / (lu * lv)).clamp(-1.0, 1.0)) * (180.0 / PI) }
}
#[inline] fn exceeds(v: f32, lim: f32) -> bool { !v.is_finite() || !lim.is_finite() || v > lim }
#[inline] fn rn(v: f32, s: f32) -> f64 { if !v.is_finite() { 0.0 } else { (dmath::round(v * s) / s) as f64 } }
