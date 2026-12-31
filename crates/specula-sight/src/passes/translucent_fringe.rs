//! Translucent fringe speckle, bridged-cavity intrusion/tear & 3D alpha-card clip sensor (`S6-1`).
//!
//! 100% domain-agnostic (hair/fur/foliage/cloth fringes, grilles, shards).
//! 1. [`audit_translucent_fringe`]: 2-pass cutoff aware (`ids.spesh` 0.35 vs opaque/blend split &
//!    `albedo_no_alpha`); excludes soft outer wisps while flagging high-contrast host speckles/notches
//!    flanked on >= 3 cardinal or >= 5 of 8 neighbors by target pixels.
//! 2. [`audit_aperture_fringe_tears`]: bridges foreground gaps in `cavity_draw_ids` before 2 px
//!    erosion to catch shallower reversed-Z target intrusions, plus external narrow tear slits.
//! 3. [`audit_alpha_card_host_clip`]: 3D non-root card-slice (`uv.y >= min_uv_y`) vs opaque host
//!    triangle proximity/intersection check at dihedral `> min_dihedral_deg`.
//!
//! Strictly deterministic (`specula_core::dmath`, `BTreeMap`, `#![forbid(unsafe_code)]`).

use std::collections::{BTreeMap, VecDeque};

use specula_core::{dmath, Json};
use specula_model::math3;

use crate::geom::point_triangle_distance_sq;
use crate::passes::surface_continuity::{clamp_roi, unproject_reversed_z};

const ASCII_DIM: usize = 16;
const ASCII_RAMP: &[u8; 10] = b" .:-=+*#%@";
const MAX_HOTSPOTS: usize = 8;

/// One localized translucent fringe, intrusion, tear, or 3D card-clip hotspot.
#[derive(Clone, Debug, PartialEq)]
pub struct FringeHotspot {
    pub pixel: [u32; 2], pub uv: [f32; 2], pub world_pos: [f32; 3],
    pub component_px: u32, pub contrast: f32, pub defect_class: String,
}
impl FringeHotspot {
    pub fn to_json(&self) -> Json {
        Json::obj([("pixel", Json::arr([Json::from(self.pixel[0]), Json::from(self.pixel[1])])), ("uv", Json::arr([Json::from(rn(self.uv[0], 1e4)), Json::from(rn(self.uv[1], 1e4))])), ("world_pos", Json::arr(self.world_pos.map(|v| Json::from(rn(v, 1e4))))), ("component_px", Json::from(self.component_px)), ("contrast", Json::from(rn(self.contrast, 1e4))), ("defect_class", Json::from(self.defect_class.as_str()))])
    }
}

/// Configuration for [`audit_translucent_fringe`].
#[derive(Clone, Debug)]
pub struct TranslucentFringeConfig {
    pub target_draw_ids: Vec<u32>, pub host_draw_ids: Vec<u32>, pub roi: Option<[u32; 4]>,
    pub contrast_threshold: f32, pub max_speckle_px: u32, pub max_speckle_ratio: f32,
}
impl Default for TranslucentFringeConfig { fn default() -> Self { Self { target_draw_ids: Vec::new(), host_draw_ids: Vec::new(), roi: None, contrast_threshold: 0.14, max_speckle_px: 6, max_speckle_ratio: 0.025 } } }

/// Quantitative report for [`audit_translucent_fringe`].
#[derive(Clone, Debug, Default)]
pub struct TranslucentFringeReport {
    pub target_px: u64, pub target_boundary_px: u64, pub excluded_wisp_px: u64,
    pub edge_speckle_px: u32, pub edge_speckle_ratio: f32, pub max_speckle_component_px: u32,
    pub speckle_components: u32, pub hotspots: Vec<FringeHotspot>, pub ascii_heatmap: String,
    pub passed: bool, pub failures: Vec<String>,
}
impl TranslucentFringeReport {
    pub fn to_json(&self) -> Json {
        Json::obj([("target_px", Json::from(self.target_px)), ("target_boundary_px", Json::from(self.target_boundary_px)), ("excluded_wisp_px", Json::from(self.excluded_wisp_px)), ("edge_speckle_px", Json::from(self.edge_speckle_px)), ("edge_speckle_ratio", Json::from(rn(self.edge_speckle_ratio, 1e4))), ("max_speckle_component_px", Json::from(self.max_speckle_component_px)), ("speckle_components", Json::from(self.speckle_components)), ("hotspots", jspots(&self.hotspots)), ("ascii_heatmap", Json::from(self.ascii_heatmap.as_str())), ("passed", Json::from(self.passed)), ("failures", jstrs(&self.failures))])
    }
}

/// Configuration for [`audit_aperture_fringe_tears`].
#[derive(Clone, Debug, Default)]
pub struct ApertureFringeConfig {
    pub target_draw_ids: Vec<u32>, pub cavity_draw_ids: Vec<u32>, pub roi: Option<[u32; 4]>,
    pub max_intrusion_px: u32, pub max_tear_slit_px: u32,
}

/// Quantitative report for [`audit_aperture_fringe_tears`].
#[derive(Clone, Debug, Default)]
pub struct ApertureFringeReport {
    pub cavity_px: u64, pub bridged_cavity_px: u64, pub aperture_intrusion_px: u32,
    pub tear_slit_px: u32, pub tear_count: u32, pub hotspots: Vec<FringeHotspot>,
    pub passed: bool, pub failures: Vec<String>,
}
impl ApertureFringeReport {
    pub fn to_json(&self) -> Json {
        Json::obj([("cavity_px", Json::from(self.cavity_px)), ("bridged_cavity_px", Json::from(self.bridged_cavity_px)), ("aperture_intrusion_px", Json::from(self.aperture_intrusion_px)), ("tear_slit_px", Json::from(self.tear_slit_px)), ("tear_count", Json::from(self.tear_count)), ("hotspots", jspots(&self.hotspots)), ("passed", Json::from(self.passed)), ("failures", jstrs(&self.failures))])
    }
}

/// Configuration for [`audit_alpha_card_host_clip`].
#[derive(Clone, Debug)]
pub struct CardHostClipConfig { pub min_uv_y: f32, pub proximity_mm: f32, pub min_dihedral_deg: f32, pub max_clip_tris: u32 }
impl Default for CardHostClipConfig { fn default() -> Self { Self { min_uv_y: 0.20, proximity_mm: 2.0, min_dihedral_deg: 55.0, max_clip_tris: 0 } } }

/// Quantitative report for [`audit_alpha_card_host_clip`].
#[derive(Clone, Debug, Default)]
pub struct CardHostClipReport {
    pub evaluated_card_tris: u32, pub excluded_root_tris: u32, pub clip_tri_count: u32,
    pub max_pen_mm: f32, pub hotspots: Vec<FringeHotspot>, pub passed: bool, pub failures: Vec<String>,
}
impl CardHostClipReport {
    pub fn to_json(&self) -> Json {
        Json::obj([("evaluated_card_tris", Json::from(self.evaluated_card_tris)), ("excluded_root_tris", Json::from(self.excluded_root_tris)), ("clip_tri_count", Json::from(self.clip_tri_count)), ("max_pen_mm", Json::from(rn(self.max_pen_mm, 1e2))), ("hotspots", jspots(&self.hotspots)), ("passed", Json::from(self.passed)), ("failures", jstrs(&self.failures))])
    }
}

struct HostTri { v: [[f32; 3]; 3], n: [f32; 3], lo: [f32; 3], hi: [f32; 3] }

/// 2-pass cutoff aware translucent fringe speckle & jagged-notch audit.
#[allow(clippy::too_many_arguments)]
pub fn audit_translucent_fringe(
    width: u32, height: u32, albedo_rgba: &[u8], albedo_no_alpha_rgba: &[u8],
    draw_ids: &[u32], depth: &[f32], inv_vp: &[[f32; 4]; 4], cfg: &TranslucentFringeConfig,
) -> TranslucentFringeReport {
    let n_px = (width as usize).saturating_mul(height as usize);
    if width == 0 || height == 0 || albedo_rgba.len() < n_px.saturating_mul(4) || albedo_no_alpha_rgba.len() < n_px.saturating_mul(4) || draw_ids.len() < n_px || depth.len() < n_px {
        return TranslucentFringeReport { failures: vec!["invalid_buffer_dimensions".into()], ..Default::default() };
    }
    let (rx0, ry0, rx1, ry1) = clamp_roi(width, height, cfg.roi);
    if rx0 >= rx1 || ry0 >= ry1 { return TranslucentFringeReport { passed: true, ..Default::default() }; }
    let (rw, rh, wu, hu) = ((rx1 - rx0) as usize, (ry1 - ry0) as usize, width as usize, height as usize);
    let is_fg = |gi: usize| depth[gi].is_finite() && depth[gi] > 1e-6 && depth[gi] <= 1.0;
    let is_tgt = |gi: usize| is_fg(gi) && draw_ids[gi] != 0 && cfg.target_draw_ids.contains(&draw_ids[gi]);
    let is_host = |gi: usize| is_fg(gi) && draw_ids[gi] != 0 && !cfg.target_draw_ids.contains(&draw_ids[gi]) && (cfg.host_draw_ids.is_empty() || cfg.host_draw_ids.contains(&draw_ids[gi]));

    let (mut tgt_px, mut bnd_px, mut wisp_px) = (0u64, 0u64, 0u64);
    let (mut flagged, mut sc_map) = (vec![false; rw * rh], vec![0.0f32; rw * rh]);
    for ly in 0..rh {
        let py = ry0 as usize + ly;
        for lx in 0..rw {
            let (px, li, gi) = (rx0 as usize + lx, ly * rw + lx, py * wu + (rx0 as usize + lx));
            if is_tgt(gi) {
                tgt_px += 1;
                if px == 0 || px + 1 >= wu || py == 0 || py + 1 >= hu || !is_tgt(gi - 1) || !is_tgt(gi + 1) || !is_tgt(gi - wu) || !is_tgt(gi + wu) { bnd_px += 1; }
                continue;
            }
            if !is_host(gi) { continue; }
            let (mut card_t, mut nbr8_t, mut lsum) = (0u32, 0u32, 0.0f32);
            for dy in -1i32..=1 { for dx in -1i32..=1 {
                let (nx, ny) = (px as i32 + dx, py as i32 + dy);
                if (dx == 0 && dy == 0) || nx < 0 || ny < 0 || nx >= wu as i32 || ny >= hu as i32 { continue; }
                let ngi = ny as usize * wu + nx as usize;
                if is_tgt(ngi) { nbr8_t += 1; if dx == 0 || dy == 0 { card_t += 1; } lsum += rgba_luma(albedo_rgba, ngi); }
            } }
            if card_t < 3 && nbr8_t < 5 { if rgb_max_diff(albedo_rgba, albedo_no_alpha_rgba, gi) > 0.015 { wisp_px += 1; } continue; }
            let (l_alb, l_host, l_tgt) = (rgba_luma(albedo_rgba, gi), rgba_luma(albedo_no_alpha_rgba, gi), lsum / nbr8_t as f32);
            let span = (l_host - l_tgt).abs();
            if rgb_max_diff(albedo_rgba, albedo_no_alpha_rgba, gi) > 0.025 && (l_alb - l_host) * (l_tgt - l_host) > 0.0 && span > 1e-4 && (l_alb - l_host).abs() >= 0.06 * span {
                wisp_px += 1; continue;
            }
            let c = (l_alb - l_tgt).abs();
            if c >= cfg.contrast_threshold { flagged[li] = true; sc_map[li] = c; }
        }
    }
    let mut spots = Vec::new();
    let (sp_px, comp_cnt, max_c) = collect_hotspots(&flagged, &sc_map, 1, rw, rh, rx0, ry0, width, height, depth, inv_vp, "translucent_edge_speckle", &mut spots);
    sort_and_trim(&mut spots);
    let ratio = sp_px as f32 / bnd_px.max(1) as f32;
    let mut failures = Vec::new();
    if !cfg.contrast_threshold.is_finite() || !cfg.max_speckle_ratio.is_finite() { failures.push("non_finite_config_threshold".into()); }
    if sp_px > cfg.max_speckle_px { failures.push(format!("edge_speckle_px {sp_px} > {}", cfg.max_speckle_px)); }
    if bnd_px > 0 && (!ratio.is_finite() || ratio > cfg.max_speckle_ratio) { failures.push(format!("edge_speckle_ratio {ratio:.4} > {:.4}", cfg.max_speckle_ratio)); }
    TranslucentFringeReport {
        target_px: tgt_px, target_boundary_px: bnd_px, excluded_wisp_px: wisp_px, edge_speckle_px: sp_px,
        edge_speckle_ratio: ratio, max_speckle_component_px: max_c, speckle_components: comp_cnt,
        hotspots: spots, ascii_heatmap: build_ascii_16(rw, rh, &sc_map, (cfg.contrast_threshold * 2.0).max(0.2)),
        passed: failures.is_empty(), failures,
    }
}

/// Bridged-cavity intrusion & external fringe tear-slit audit.
pub fn audit_aperture_fringe_tears(
    width: u32, height: u32, albedo_rgba: &[u8], draw_ids: &[u32],
    depth: &[f32], inv_vp: &[[f32; 4]; 4], cfg: &ApertureFringeConfig,
) -> ApertureFringeReport {
    let n_px = (width as usize).saturating_mul(height as usize);
    if width == 0 || height == 0 || albedo_rgba.len() < n_px.saturating_mul(4) || draw_ids.len() < n_px || depth.len() < n_px {
        return ApertureFringeReport { failures: vec!["invalid_buffer_dimensions".into()], ..Default::default() };
    }
    let (rx0, ry0, rx1, ry1) = clamp_roi(width, height, cfg.roi);
    if rx0 >= rx1 || ry0 >= ry1 { return ApertureFringeReport { passed: true, ..Default::default() }; }
    let (rw, rh, wu) = ((rx1 - rx0) as usize, (ry1 - ry0) as usize, width as usize);
    let len = rw * rh;
    let (mut is_cav, mut is_tgt, mut is_fg) = (vec![false; len], vec![false; len], vec![false; len]);
    let (mut cav_px, mut bx0, mut bx1, mut by0, mut by1) = (0u64, rw, 0usize, rh, 0usize);
    for ly in 0..rh { for lx in 0..rw {
        let (gi, li) = ((ry0 as usize + ly) * wu + (rx0 as usize + lx), ly * rw + lx);
        let fg = depth[gi].is_finite() && depth[gi] > 1e-6 && depth[gi] <= 1.0;
        is_fg[li] = fg;
        let did = draw_ids[gi];
        if fg && did != 0 {
            if cfg.cavity_draw_ids.contains(&did) { is_cav[li] = true; cav_px += 1; bx0 = bx0.min(lx); bx1 = bx1.max(lx); by0 = by0.min(ly); by1 = by1.max(ly); }
            if cfg.target_draw_ids.contains(&did) { is_tgt[li] = true; }
        }
    } }
    let (mut bridged, mut r_close) = (vec![false; len], 2usize);
    if cav_px > 0 {
        r_close = ((bx1 - bx0 + 1).min(by1 - by0 + 1) / 4).clamp(2, 12);
        bridged = morph_erode(rw, rh, &morph_dilate(rw, rh, &is_cav, r_close), r_close);
        bracket_cavity_gaps(rw, rh, &is_cav, &mut bridged, r_close * 2);
        fill_enclosed_pockets(rw, rh, &mut bridged);
    }
    let bridged_cavity_px = bridged.iter().filter(|&&b| b).count() as u64;
    let eroded = if cav_px > 0 { morph_erode(rw, rh, &bridged, 2) } else { vec![false; len] };
    let cav_excl = if cav_px > 0 { morph_dilate(rw, rh, &bridged, 2) } else { vec![false; len] };
    let (mut intr_m, mut intr_s, mut slit_m, mut slit_s) = (vec![false; len], vec![0.0f32; len], vec![false; len], vec![0.0f32; len]);
    for ly in 0..rh { for lx in 0..rw {
        let li = ly * rw + lx;
        if eroded[li] && is_tgt[li] {
            let gi = (ry0 as usize + ly) * wu + (rx0 as usize + lx);
            if let Some((fd, fl)) = flanking_cavity_stats(lx, ly, rw, rh, rx0, ry0, wu, &is_cav, depth, albedo_rgba, (r_close * 2 + 4) as i32) {
                if depth[gi] > fd + 1e-6 { intr_m[li] = true; intr_s[li] = (rgba_luma(albedo_rgba, gi) - fl).abs().max((depth[gi] - fd).min(1.0)); }
            }
        } else if !is_tgt[li] && !cav_excl[li] && is_fg[li] {
            if let Some(sc) = check_tear_slit_pixel(lx, ly, rw, rh, rx0, ry0, width, height, &is_tgt, &cav_excl, albedo_rgba, depth, inv_vp) {
                slit_m[li] = true; slit_s[li] = sc;
            }
        }
    } }
    let mut spots = Vec::new();
    let (intr_px, _, _) = collect_hotspots(&intr_m, &intr_s, 1, rw, rh, rx0, ry0, width, height, depth, inv_vp, "aperture_fringe_intrusion", &mut spots);
    let (tear_px, tear_cnt, _) = collect_hotspots(&slit_m, &slit_s, 6, rw, rh, rx0, ry0, width, height, depth, inv_vp, "fringe_tear_slit", &mut spots);
    sort_and_trim(&mut spots);
    let mut failures = Vec::new();
    if intr_px > cfg.max_intrusion_px { failures.push(format!("aperture_intrusion_px {intr_px} > {}", cfg.max_intrusion_px)); }
    if tear_px > cfg.max_tear_slit_px { failures.push(format!("tear_slit_px {tear_px} > {}", cfg.max_tear_slit_px)); }
    ApertureFringeReport { cavity_px: cav_px, bridged_cavity_px, aperture_intrusion_px: intr_px, tear_slit_px: tear_px, tear_count: tear_cnt, hotspots: spots, passed: failures.is_empty(), failures }
}

/// 3D non-root alpha-card vs opaque host proximity/intersection audit.
pub fn audit_alpha_card_host_clip(
    card_positions: &[[f32; 3]], card_uvs: &[[f32; 2]], card_indices: &[u32],
    host_positions: &[[f32; 3]], host_indices: &[u32], cfg: &CardHostClipConfig,
) -> CardHostClipReport {
    if card_uvs.len() < card_positions.len() { return CardHostClipReport { failures: vec!["card_uvs_shorter_than_positions".into()], ..Default::default() }; }
    if !cfg.min_uv_y.is_finite() || !cfg.proximity_mm.is_finite() || !cfg.min_dihedral_deg.is_finite() {
        return CardHostClipReport { failures: vec!["non_finite_config_threshold".into()], ..Default::default() };
    }
    let host_tris: Vec<HostTri> = host_indices.as_chunks::<3>().0.iter().filter_map(|&t| {
        let (a, b, c) = (t[0] as usize, t[1] as usize, t[2] as usize);
        if a >= host_positions.len() || b >= host_positions.len() || c >= host_positions.len() { return None; }
        let (pa, pb, pc) = (host_positions[a], host_positions[b], host_positions[c]);
        let n = math3::tri_normal(pa, pb, pc); let nl = math3::length(n);
        (nl.is_finite() && nl > 1e-12).then(|| HostTri { v: [pa, pb, pc], n: math3::scale(n, 1.0 / nl), lo: math3::vmin(math3::vmin(pa, pb), pc), hi: math3::vmax(math3::vmax(pa, pb), pc) })
    }).collect();
    if host_tris.is_empty() { return CardHostClipReport { passed: true, ..Default::default() }; }

    let prox_m = cfg.proximity_mm.max(0.0) * 0.001;
    let (inv_h, max_cos) = (1.0 / (prox_m * 4.0).max(0.01), dmath::cos(cfg.min_dihedral_deg.clamp(1.0, 89.9).to_radians()).abs());
    let (mut grid, mut ovf) = (BTreeMap::<[i32; 3], Vec<usize>>::new(), Vec::new());
    for (hi, ht) in host_tris.iter().enumerate() {
        let (lc, hc) = ([0, 1, 2].map(|k| dmath::floor(ht.lo[k] * inv_h) as i32), [0, 1, 2].map(|k| dmath::floor(ht.hi[k] * inv_h) as i32));
        if (0..3).fold(1i64, |acc, k| acc.saturating_mul(hc[k] as i64 - lc[k] as i64 + 1)) > 64 { ovf.push(hi); continue; }
        for cx in lc[0]..=hc[0] { for cy in lc[1]..=hc[1] { for cz in lc[2]..=hc[2] { grid.entry([cx, cy, cz]).or_default().push(hi); } } }
    }
    let (mut stamps, mut sid) = (vec![0u32; host_tris.len()], 0u32);
    let (mut eval_t, mut excl_r, mut clips, mut max_pen, mut spots) = (0u32, 0u32, 0u32, 0.0f32, Vec::new());
    for (ci, &t) in card_indices.as_chunks::<3>().0.iter().enumerate() {
        let (a, b, c) = (t[0] as usize, t[1] as usize, t[2] as usize);
        if a >= card_positions.len() || b >= card_positions.len() || c >= card_positions.len() { continue; }
        let uv = [(card_uvs[a][0] + card_uvs[b][0] + card_uvs[c][0]) / 3.0, (card_uvs[a][1] + card_uvs[b][1] + card_uvs[c][1]) / 3.0];
        if uv[1] < cfg.min_uv_y { excl_r += 1; continue; }
        let (pa, pb, pc) = (card_positions[a], card_positions[b], card_positions[c]);
        let cn = math3::tri_normal(pa, pb, pc); let cl = math3::length(cn);
        if !cl.is_finite() || cl <= 1e-12 { continue; }
        let c_nrm = math3::scale(cn, 1.0 / cl); eval_t += 1;
        let (c_lo, c_hi) = (math3::sub(math3::vmin(math3::vmin(pa, pb), pc), [prox_m; 3]), math3::add(math3::vmax(math3::vmax(pa, pb), pc), [prox_m; 3]));
        let (lc, hc) = ([0, 1, 2].map(|k| dmath::floor(c_lo[k] * inv_h) as i32), [0, 1, 2].map(|k| dmath::floor(c_hi[k] * inv_h) as i32));
        sid = sid.wrapping_add(1).max(1);
        let mut best_pen: Option<f32> = None;
        let mut visit = |hi: usize| {
            if stamps[hi] == sid { return; }
            stamps[hi] = sid; let ht = &host_tris[hi];
            if (0..3).any(|k| ht.hi[k] < c_lo[k] || ht.lo[k] > c_hi[k]) { return; }
            let steep = math3::dot(c_nrm, ht.n).abs() < max_cos;
            if let Some(p) = tri_tri_clip_pen_mm([pa, pb, pc], ht.v, ht.n, steep, prox_m) { best_pen = Some(best_pen.map_or(p, |q| q.max(p))); }
        };
        for &hi in &ovf { visit(hi); }
        if (0..3).fold(1i64, |acc, k| acc.saturating_mul(hc[k] as i64 - lc[k] as i64 + 1)) <= 256 {
            for cx in lc[0]..=hc[0] { for cy in lc[1]..=hc[1] { for cz in lc[2]..=hc[2] { if let Some(l) = grid.get(&[cx, cy, cz]) { for &hi in l { visit(hi); } } } } }
        } else { for hi in 0..host_tris.len() { visit(hi); } }
        if let Some(pen) = best_pen {
            clips += 1; max_pen = max_pen.max(pen);
            spots.push(FringeHotspot { pixel: [ci as u32, 0], uv, world_pos: math3::scale(math3::add(math3::add(pa, pb), pc), 1.0 / 3.0), component_px: 1, contrast: pen, defect_class: "alpha_card_host_clip".into() });
        }
    }
    sort_and_trim(&mut spots);
    let failures = if clips > cfg.max_clip_tris { vec![format!("clip_tri_count {clips} > {} (max_pen_mm {max_pen:.2})", cfg.max_clip_tris)] } else { Vec::new() };
    CardHostClipReport { evaluated_card_tris: eval_t, excluded_root_tris: excl_r, clip_tri_count: clips, max_pen_mm: max_pen, hotspots: spots, passed: failures.is_empty(), failures }
}

fn tri_tri_clip_pen_mm(a: [[f32; 3]; 3], b: [[f32; 3]; 3], nb: [f32; 3], steep: bool, prox_m: f32) -> Option<f32> {
    const E: [(usize, usize); 3] = [(0, 1), (1, 2), (2, 0)];
    if E.iter().any(|&(i, j)| seg_hits_tri(a[i], a[j], b) || seg_hits_tri(b[i], b[j], a)) {
        let (mut mp, mut mn) = (0.0f32, 0.0f32);
        for &p in &a { let sd = math3::dot(math3::sub(p, b[0]), nb); if sd > 0.0 { mp = mp.max(sd); } else { mn = mn.max(-sd); } }
        return Some((mp.min(mn) * 1000.0).max(0.1));
    }
    if !steep { return None; }
    let half_prox = prox_m * 0.5;
    let mut d2 = a.iter().map(|&p| point_triangle_distance_sq(p, b[0], b[1], b[2])).chain(b.iter().map(|&p| point_triangle_distance_sq(p, a[0], a[1], a[2]))).fold(f32::INFINITY, f32::min);
    for &(i, j) in &E { for &(u, v) in &E { d2 = d2.min(seg_seg_dist_sq(a[i], a[j], b[u], b[v])); } }
    (d2 < half_prox * half_prox).then(|| ((half_prox - d2.sqrt()) * 1000.0).max(0.01))
}

fn seg_hits_tri(p0: [f32; 3], p1: [f32; 3], t: [[f32; 3]; 3]) -> bool {
    let (dir, e1, e2) = (math3::sub(p1, p0), math3::sub(t[1], t[0]), math3::sub(t[2], t[0]));
    let h = math3::cross(dir, e2); let det = math3::dot(e1, h);
    if det.abs() < 1e-10 { return false; }
    let (inv, s) = (1.0 / det, math3::sub(p0, t[0]));
    let u = inv * math3::dot(s, h);
    if !(-1e-5..=1.0 + 1e-5).contains(&u) { return false; }
    let q = math3::cross(s, e1); let v = inv * math3::dot(dir, q);
    v >= -1e-5 && u + v <= 1.0 + 1e-5 && (0.0..=1.0).contains(&(inv * math3::dot(e2, q)))
}

fn seg_seg_dist_sq(p1: [f32; 3], q1: [f32; 3], p2: [f32; 3], q2: [f32; 3]) -> f32 {
    let (d1, d2, r) = (math3::sub(q1, p1), math3::sub(q2, p2), math3::sub(p1, p2));
    let (a, e, f, c) = (math3::dot(d1, d1), math3::dot(d2, d2), math3::dot(d2, r), math3::dot(d1, r));
    let (s, t) = if a <= 1e-12 && e <= 1e-12 { (0.0, 0.0) } else if a <= 1e-12 { (0.0, (f / e).clamp(0.0, 1.0)) } else if e <= 1e-12 { ((-c / a).clamp(0.0, 1.0), 0.0) } else {
        let b = math3::dot(d1, d2); let den = a * e - b * b;
        let mut s = if den.abs() > 1e-12 { ((b * f - c * e) / den).clamp(0.0, 1.0) } else { 0.0 };
        let mut t = (b * s + f) / e;
        if t < 0.0 { t = 0.0; s = (-c / a).clamp(0.0, 1.0); } else if t > 1.0 { t = 1.0; s = ((b - c) / a).clamp(0.0, 1.0); }
        (s, t)
    };
    let diff = math3::sub(math3::add(p1, math3::scale(d1, s)), math3::add(p2, math3::scale(d2, t)));
    math3::dot(diff, diff)
}

#[allow(clippy::too_many_arguments)]
fn flanking_cavity_stats(lx: usize, ly: usize, rw: usize, rh: usize, rx0: u32, ry0: u32, wu: usize, is_cav: &[bool], depth: &[f32], albedo: &[u8], max_r: i32) -> Option<(f32, f32)> {
    const D: [(i32, i32); 8] = [(1, 0), (-1, 0), (0, 1), (0, -1), (1, 1), (-1, -1), (1, -1), (-1, 1)];
    let (mut ds, mut lsum, mut n) = ([0.0f32; 8], 0.0f32, 0usize);
    for &(dx, dy) in &D {
        for s in 1..=max_r {
            let (nx, ny) = (lx as i32 + dx * s, ly as i32 + dy * s);
            if nx < 0 || ny < 0 || nx >= rw as i32 || ny >= rh as i32 { break; }
            if is_cav[ny as usize * rw + nx as usize] {
                let ngi = (ry0 as usize + ny as usize) * wu + (rx0 as usize + nx as usize);
                ds[n] = depth[ngi]; lsum += rgba_luma(albedo, ngi); n += 1; break;
            }
        }
    }
    if n == 0 { return None; }
    ds[..n].sort_by(f32::total_cmp); Some((ds[n / 2], lsum / n as f32))
}

#[allow(clippy::too_many_arguments)]
fn check_tear_slit_pixel(lx: usize, ly: usize, rw: usize, rh: usize, rx0: u32, ry0: u32, w: u32, h: u32, is_tgt: &[bool], cav_excl: &[bool], albedo: &[u8], depth: &[f32], inv_vp: &[[f32; 4]; 4]) -> Option<f32> {
    let (wu, gi) = (w as usize, (ry0 as usize + ly) * w as usize + (rx0 as usize + lx));
    let (lp, wp_p, mut best) = (rgba_luma(albedo, gi), unproject_reversed_z(rx0 + lx as u32, ry0 + ly as u32, w, h, depth[gi], inv_vp), None::<f32>);
    for (ax, ay) in [(1i32, 0i32), (0, 1)] {
        let find = |sg: i32| -> Option<(usize, usize, usize)> {
            for s in 1..=5i32 {
                let (nx, ny) = (lx as i32 + ax * sg * s, ly as i32 + ay * sg * s);
                if nx < 0 || ny < 0 || nx >= rw as i32 || ny >= rh as i32 { return None; }
                let nli = ny as usize * rw + nx as usize;
                if cav_excl[nli] { return None; }
                if is_tgt[nli] { return Some((s as usize, nx as usize, ny as usize)); }
            }
            None
        };
        let (Some((dn, nx0, ny0)), Some((dp, nx1, ny1))) = (find(-1), find(1)) else { continue };
        if dn + dp - 1 > 5 { continue; }
        let (g0, g1, t) = ((ry0 as usize + ny0) * wu + (rx0 as usize + nx0), (ry0 as usize + ny1) * wu + (rx0 as usize + nx1), dn as f32 / (dn + dp) as f32);
        let l_c = (lp - (rgba_luma(albedo, g0) * (1.0 - t) + rgba_luma(albedo, g1) * t)).abs();
        let d_mm = match (wp_p, unproject_reversed_z(rx0 + nx0 as u32, ry0 + ny0 as u32, w, h, depth[g0], inv_vp), unproject_reversed_z(rx0 + nx1 as u32, ry0 + ny1 as u32, w, h, depth[g1], inv_vp)) {
            (Some(p), Some(a), Some(b)) => math3::length(math3::sub(p, math3::lerp(a, b, t))) * 1000.0,
            _ => (depth[gi] - (depth[g0] * (1.0 - t) + depth[g1] * t)).abs() * 1000.0,
        };
        if l_c >= 0.08 && (l_c >= 0.14 || d_mm >= 1.5) { let sc = l_c.max((d_mm / 10.0).min(1.0)); best = Some(best.map_or(sc, |v| v.max(sc))); }
    }
    best
}

pub(crate) fn morph_dilate(rw: usize, rh: usize, src: &[bool], rad: usize) -> Vec<bool> {
    let pass = |inp: &[bool], outer: usize, inner: usize, so: usize, si: usize| {
        let mut dst = vec![false; inp.len()];
        for o in 0..outer {
            let (mut r0, mut r1) = (0usize, 0usize);
            for i in 0..inner {
                let (i0, i1) = (o * so + i * si, o * so + (inner - 1 - i) * si);
                r0 = if inp[i0] { rad + 1 } else { r0.saturating_sub(1) }; dst[i0] |= r0 > 0;
                r1 = if inp[i1] { rad + 1 } else { r1.saturating_sub(1) }; dst[i1] |= r1 > 0;
            }
        }
        dst
    };
    pass(&pass(src, rh, rw, rw, 1), rw, rh, 1, rw)
}

fn morph_erode(rw: usize, rh: usize, src: &[bool], rad: usize) -> Vec<bool> {
    let inv: Vec<bool> = src.iter().map(|&b| !b).collect();
    let mut out: Vec<bool> = morph_dilate(rw, rh, &inv, rad).into_iter().map(|b| !b).collect();
    for y in 0..rh { for x in 0..rw { if x < rad || x + rad >= rw || y < rad || y + rad >= rh { out[y * rw + x] = false; } } }
    out
}

fn bracket_cavity_gaps(rw: usize, rh: usize, is_cav: &[bool], bridged: &mut [bool], max_gap: usize) {
    let ms = max_gap as i32;
    for ly in 0..rh { for lx in 0..rw {
        if bridged[ly * rw + lx] { continue; }
        for (ax, ay) in [(1i32, 0i32), (0, 1), (1, 1), (1, -1)] {
            let find = |sg: i32| (1..=ms).find(|&s| { let (nx, ny) = (lx as i32 + ax * sg * s, ly as i32 + ay * sg * s); nx >= 0 && ny >= 0 && nx < rw as i32 && ny < rh as i32 && is_cav[ny as usize * rw + nx as usize] });
            if let (Some(a), Some(b)) = (find(-1), find(1)) { if a + b <= ms + 1 { bridged[ly * rw + lx] = true; break; } }
        }
    } }
}

fn fill_enclosed_pockets(rw: usize, rh: usize, mask: &mut [bool]) {
    let (mut ext, mut q) = (vec![false; rw * rh], VecDeque::new());
    let push = |x: usize, y: usize, ext: &mut [bool], q: &mut VecDeque<(usize, usize)>| { let i = y * rw + x; if !mask[i] && !ext[i] { ext[i] = true; q.push_back((x, y)); } };
    for x in 0..rw { push(x, 0, &mut ext, &mut q); if rh > 1 { push(x, rh - 1, &mut ext, &mut q); } }
    for y in 0..rh { push(0, y, &mut ext, &mut q); if rw > 1 { push(rw - 1, y, &mut ext, &mut q); } }
    while let Some((x, y)) = q.pop_front() {
        for (nx, ny) in [(x.wrapping_sub(1), y), (x + 1, y), (x, y.wrapping_sub(1)), (x, y + 1)] { if nx < rw && ny < rh { push(nx, ny, &mut ext, &mut q); } }
    }
    for (m, &e) in mask.iter_mut().zip(&ext) { if !e { *m = true; } }
}

#[allow(clippy::too_many_arguments)]
fn collect_hotspots(
    mask: &[bool], score: &[f32], min_px: usize, rw: usize, rh: usize, rx0: u32, ry0: u32,
    w: u32, h: u32, depth: &[f32], inv_vp: &[[f32; 4]; 4], class: &str, out: &mut Vec<FringeHotspot>,
) -> (u32, u32, u32) {
    let (mut vis, mut q, mut tot, mut cnt, mut max_c) = (vec![false; rw * rh], VecDeque::new(), 0u32, 0u32, 0u32);
    for i in 0..rw * rh {
        if !mask[i] || vis[i] { continue; }
        vis[i] = true; q.push_back(i); let mut comp = Vec::new();
        while let Some(cur) = q.pop_front() {
            comp.push(cur); let (cx, cy) = ((cur % rw) as i32, (cur / rw) as i32);
            for dy in -1..=1 { for dx in -1..=1 {
                let (nx, ny) = (cx + dx, cy + dy);
                if nx >= 0 && ny >= 0 && nx < rw as i32 && ny < rh as i32 {
                    let ni = ny as usize * rw + nx as usize;
                    if mask[ni] && !vis[ni] { vis[ni] = true; q.push_back(ni); }
                }
            } }
        }
        if comp.len() < min_px { continue; }
        let csz = comp.len() as u32; tot = tot.saturating_add(csz); cnt += 1; max_c = max_c.max(csz);
        let best = comp.iter().copied().max_by(|&a, &b| score[a].total_cmp(&score[b]).then_with(|| b.cmp(&a))).unwrap_or(comp[0]);
        let (px, py) = (rx0 + (best % rw) as u32, ry0 + (best / rw) as u32);
        out.push(FringeHotspot {
            pixel: [px, py], uv: [(px as f32 + 0.5) / w as f32, (py as f32 + 0.5) / h as f32],
            world_pos: unproject_reversed_z(px, py, w, h, depth[py as usize * w as usize + px as usize], inv_vp).unwrap_or([0.0; 3]),
            component_px: csz, contrast: score[best], defect_class: class.into(),
        });
    }
    (tot, cnt, max_c)
}

fn sort_and_trim(spots: &mut Vec<FringeHotspot>) {
    spots.sort_by(|a, b| b.component_px.cmp(&a.component_px).then_with(|| b.contrast.total_cmp(&a.contrast)).then_with(|| a.pixel[1].cmp(&b.pixel[1])).then_with(|| a.pixel[0].cmp(&b.pixel[0])));
    spots.truncate(MAX_HOTSPOTS);
}

pub(crate) fn build_ascii_16(rw: usize, rh: usize, map: &[f32], scale: f32) -> String {
    let mut out = String::with_capacity((ASCII_DIM + 1) * ASCII_DIM);
    for row in 0..ASCII_DIM {
        if row > 0 { out.push('\n'); }
        let (y0, y1) = ((row * rh) / ASCII_DIM, (((row + 1) * rh) / ASCII_DIM).max((row * rh) / ASCII_DIM + 1).min(rh));
        for col in 0..ASCII_DIM {
            let (x0, x1) = ((col * rw) / ASCII_DIM, (((col + 1) * rw) / ASCII_DIM).max((col * rw) / ASCII_DIM + 1).min(rw));
            let peak = (y0..y1).flat_map(|y| (x0..x1).map(move |x| map[y * rw + x])).fold(0.0f32, f32::max);
            out.push(ASCII_RAMP[if peak <= 0.0 { 0 } else { (dmath::round((peak / scale).clamp(0.0, 1.0) * 9.0) as usize).clamp(1, 9) }] as char);
        }
    }
    out
}

#[inline] fn jspots(v: &[FringeHotspot]) -> Json { Json::arr(v.iter().map(FringeHotspot::to_json)) }
#[inline] fn jstrs(v: &[String]) -> Json { Json::arr(v.iter().map(|s| Json::from(s.as_str()))) }
#[inline] fn rgba_luma(rgba: &[u8], i: usize) -> f32 { let o = i * 4; (0.2126 * f32::from(rgba[o]) + 0.7152 * f32::from(rgba[o + 1]) + 0.0722 * f32::from(rgba[o + 2])) / 255.0 }
#[inline] fn rgb_max_diff(a: &[u8], b: &[u8], i: usize) -> f32 { (0..3).map(|k| (i32::from(a[i * 4 + k]) - i32::from(b[i * 4 + k])).unsigned_abs()).max().unwrap_or(0) as f32 / 255.0 }
#[inline] fn rn(v: f32, s: f32) -> f64 { if !v.is_finite() { 0.0 } else { (dmath::round(v * s) / s) as f64 } }
