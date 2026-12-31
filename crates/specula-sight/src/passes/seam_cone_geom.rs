//! Internal geometry, semantic-ID rasterization, OBB framing, and 3D rim-clearance helpers for
//! [`super::seam_cone`].

use std::collections::BTreeMap;

use specula_asset_ir::AssetIR;
use specula_core::dmath;
use specula_model::math3;

use crate::diagnostic::SightHotspot;
use crate::geom::{aabb_overlaps, point_triangle_distance_sq, tri_aabb, tri_tri_intersect_depth, triangles_share_vertex};
use crate::passes::quad_topology::weld_positions;
use crate::raster::{Camera, Canvas, Projection, Rgba8};

use super::{SeamBasis, SeamConeOptions};

pub(super) const BG: Rgba8 = [16, 18, 24, 255];
const COL_PART_A: Rgba8 = [74, 152, 218, 255];
const COL_PART_B: Rgba8 = [76, 194, 154, 255];
const COL_TARGET_LEAK: Rgba8 = [255, 38, 72, 255];
const COL_LEAK_HALO: Rgba8 = [255, 218, 52, 255];
const COL_OTHER: Rgba8 = [148, 126, 98, 255];
const COL_BAFFLE: Rgba8 = [245, 138, 42, 255];

pub(super) struct SeamFrame {
    pub center: [f32; 3], pub normal: [f32; 3], pub tangent: [f32; 3], pub bitangent: [f32; 3],
    pub t_range: (f32, f32), pub b_range: (f32, f32), pub dist: f32, pub px_per_mm: f32,
}
impl SeamFrame {
    pub(super) fn basis(&self) -> SeamBasis {
        SeamBasis { n: self.normal, t: self.tangent, b: self.bitangent, yaw_pos: self.tangent, pitch_pos: self.bitangent }
    }
}

pub(super) struct RimStation { pub gap_mm: f32, pub pos: [f32; 3], pub verts: Vec<u32> }
pub(super) struct NormalFlipHit { pub part: String, pub dot: f32, pub midpoint: [f32; 3], pub verts: [u32; 2] }
pub(super) struct RimMetrics {
    pub min_gap_mm: f32, pub rim_gap_mm: f32, pub max_pen_mm: f32, pub normal_flips: usize,
    pub flip_hits: Vec<NormalFlipHit>, pub stations: Vec<RimStation>,
}
pub(super) struct TileEval {
    pub tile: Canvas, pub leak_px: u32, pub baffle_px: u32, pub border_step_mm: f32,
    pub signed_step_mm: f32, pub seam_band_step_mm: f32, pub tile_step_mm: f32,
    pub leak_hotspot: Option<SightHotspot>, pub step_hotspot: Option<SightHotspot>,
}

#[inline] fn is_finite3(p: [f32; 3]) -> bool { p[0].is_finite() && p[1].is_finite() && p[2].is_finite() }

fn match_submesh_pattern(asset: &AssetIR, pat: &str) -> Vec<bool> {
    let (p, n) = (pat.trim().to_ascii_lowercase(), asset.geometry.submeshes.len());
    if p.is_empty() || n == 0 { return vec![false; n]; }
    let mat_n = |mi: usize| asset.materials.get(mi).map_or("", |m| m.name.as_str()).to_ascii_lowercase();
    let exact: Vec<bool> = asset.geometry.submeshes.iter().map(|sm| sm.name.to_ascii_lowercase() == p || mat_n(sm.material_index) == p).collect();
    if exact.iter().any(|&b| b) { return exact; }
    asset.geometry.submeshes.iter().map(|sm| sm.name.to_ascii_lowercase().contains(&p) || mat_n(sm.material_index).contains(&p)).collect()
}

pub(super) fn assign_tri_part_ids(asset: &AssetIR, tri_count: usize, part_a: &str, part_b: &str, target: Option<&str>) -> Vec<u8> {
    let mut out = vec![4u8; tri_count];
    let (ma, mb, mt) = (match_submesh_pattern(asset, part_a), match_submesh_pattern(asset, part_b), target.map(|t| match_submesh_pattern(asset, t)));
    for (si, sm) in asset.geometry.submeshes.iter().enumerate() {
        let id = if mt.as_ref().is_some_and(|v| v[si]) { 3 } else if ma[si] { 1 } else if mb[si] { 2 } else { 4 };
        let (s, e) = (((sm.first_index as usize) / 3).min(tri_count), (((sm.first_index as usize) + (sm.index_count as usize)) / 3).min(tri_count));
        for slot in &mut out[s..e] { *slot = id; }
    }
    out
}

pub(super) fn collect_part_tris(pos: &[[f32; 3]], tris: &[[u32; 3]], tri_part: &[u8], zone_box: Option<([f32; 3], [f32; 3])>) -> (Vec<usize>, Vec<usize>, Vec<usize>) {
    let (mut ta, mut tb, mut tt) = (Vec::new(), Vec::new(), Vec::new());
    for (ti, &part) in tri_part.iter().enumerate().take(tris.len()) {
        let t = tris[ti];
        let (a, b, c) = (t[0] as usize, t[1] as usize, t[2] as usize);
        if a >= pos.len() || b >= pos.len() || c >= pos.len() || !is_finite3(pos[a]) || !is_finite3(pos[b]) || !is_finite3(pos[c]) { continue; }
        if let Some((lo, hi)) = zone_box {
            let cen = math3::scale(math3::add(math3::add(pos[a], pos[b]), pos[c]), 1.0 / 3.0);
            if cen[0] < lo[0] || cen[0] > hi[0] || cen[1] < lo[1] || cen[1] > hi[1] || cen[2] < lo[2] || cen[2] > hi[2] { continue; }
        }
        match part { 1 => ta.push(ti), 2 => tb.push(ti), 3 => tt.push(ti), _ => {} }
    }
    (ta, tb, tt)
}

fn tri_centroid_and_normal_sum(pos: &[[f32; 3]], tris: &[[u32; 3]], ids: &[usize]) -> ([f32; 3], [f32; 3]) {
    if ids.is_empty() { return ([0.0; 3], [0.0, 0.0, 1.0]); }
    let (mut c_acc, mut n_acc) = ([0.0f64; 3], [0.0f64; 3]);
    for &ti in ids {
        let t = tris[ti];
        let (pa, pb, pc) = (pos[t[0] as usize], pos[t[1] as usize], pos[t[2] as usize]);
        let rn = math3::tri_normal(pa, pb, pc);
        for k in 0..3 { c_acc[k] += (f64::from(pa[k]) + f64::from(pb[k]) + f64::from(pc[k])) / 3.0; n_acc[k] += f64::from(rn[k]); }
    }
    let inv = 1.0 / ids.len() as f64;
    let cen = [(c_acc[0] * inv) as f32, (c_acc[1] * inv) as f32, (c_acc[2] * inv) as f32];
    let nl = (n_acc[0] * n_acc[0] + n_acc[1] * n_acc[1] + n_acc[2] * n_acc[2]).sqrt();
    (cen, if nl.is_finite() && nl > 1e-12 { [(n_acc[0] / nl) as f32, (n_acc[1] / nl) as f32, (n_acc[2] / nl) as f32] } else { [0.0, 0.0, 1.0] })
}

/// Builds the SE(3)-invariant local OBB seam frame by projecting vertices directly onto
/// `(tangent, bitangent, normal)` (never a world-space AABB that inflates under oblique rotation).
#[allow(clippy::too_many_arguments)]
pub(super) fn build_seam_frame(
    pos: &[[f32; 3]], tris: &[[u32; 3]], tris_a: &[usize], tris_b: &[usize], tris_t: &[usize],
    opts: &SeamConeOptions, tile_size: u32, fov_y_deg: f32,
) -> SeamFrame {
    let ((ca, na), (cb, nb)) = (tri_centroid_and_normal_sum(pos, tris, tris_a), tri_centroid_and_normal_sum(pos, tris, tris_b));
    let mut ab_dir = math3::normalize(math3::sub(cb, ca));
    if math3::dot(ab_dir, ab_dir) < 0.5 { ab_dir = [0.0, -1.0, 0.0]; }
    let mut normal = opts.seam_normal.filter(|v| is_finite3(*v)).map(math3::normalize).filter(|n| math3::dot(*n, *n) > 0.5).unwrap_or_else(|| {
        let n = math3::normalize(math3::add(na, nb)); if math3::dot(n, n) > 0.5 { n } else { [0.0, 0.0, 1.0] }
    });
    if !tris_t.is_empty() && opts.seam_normal.is_none() {
        let (ct, _) = tri_centroid_and_normal_sum(pos, tris, tris_t);
        if math3::dot(math3::sub(math3::scale(math3::add(ca, cb), 0.5), ct), normal) < 0.0 { normal = math3::scale(normal, -1.0); }
    }
    let (tangent, bitangent) = if let Some(t_in) = opts.seam_tangent.filter(|v| is_finite3(*v)) {
        let tp = math3::sub(t_in, math3::scale(normal, math3::dot(t_in, normal)));
        let t = if math3::length(tp) > 1e-4 { math3::normalize(tp) } else { ortho_fallback(normal) };
        let mut b = math3::normalize(math3::cross(normal, t));
        if math3::dot(b, ab_dir) < 0.0 { b = math3::scale(b, -1.0); }
        (math3::normalize(math3::cross(b, normal)), b)
    } else {
        let bp = math3::sub(ab_dir, math3::scale(normal, math3::dot(ab_dir, normal)));
        let b = if math3::length(bp) > 1e-4 { math3::normalize(bp) } else { ortho_fallback(normal) };
        (math3::normalize(math3::cross(b, normal)), b)
    };

    let dot64 = |p: [f32; 3], ax: [f32; 3]| f64::from(p[0]) * f64::from(ax[0]) + f64::from(p[1]) * f64::from(ax[1]) + f64::from(p[2]) * f64::from(ax[2]);
    let (mut t_lo, mut t_hi, mut b_lo, mut b_hi, mut n_lo, mut n_hi) = (f64::INFINITY, f64::NEG_INFINITY, f64::INFINITY, f64::NEG_INFINITY, f64::INFINITY, f64::NEG_INFINITY);
    let mut incl = |p: [f32; 3]| {
        if !is_finite3(p) { return; }
        let (pt, pb, pn) = (dot64(p, tangent), dot64(p, bitangent), dot64(p, normal));
        t_lo = t_lo.min(pt); t_hi = t_hi.max(pt); b_lo = b_lo.min(pb); b_hi = b_hi.max(pb); n_lo = n_lo.min(pn); n_hi = n_hi.max(pn);
    };
    if let Some((lo, hi)) = opts.zone_box {
        for x in [lo[0], hi[0]] { for y in [lo[1], hi[1]] { for z in [lo[2], hi[2]] { incl([x, y, z]); } } }
    } else {
        for &ti in tris_a.iter().chain(tris_b.iter()) { for &vi in &tris[ti] { incl(pos[vi as usize]); } }
    }
    if !t_lo.is_finite() { t_lo = -0.02; t_hi = 0.02; b_lo = -0.02; b_hi = 0.02; n_lo = -0.02; n_hi = 0.02; }
    let (tm, bm, nm) = (0.5 * (t_lo + t_hi), 0.5 * (b_lo + b_hi), 0.5 * (n_lo + n_hi));
    let center = [0, 1, 2].map(|k| (f64::from(tangent[k]) * tm + f64::from(bitangent[k]) * bm + f64::from(normal[k]) * nm) as f32);
    let (span_t, span_b, span_n) = ((t_hi - t_lo).max(0.0) as f32, (b_hi - b_lo).max(0.0) as f32, (n_hi - n_lo).max(0.0) as f32);
    let tan_half = dmath::tan((fov_y_deg * 0.5).to_radians()).max(0.05);
    let dist = (span_t.max(span_b).max(0.004) * 1.25 * 0.5 / tan_half).max(span_n * 0.6 + 0.008);
    SeamFrame { center, normal, tangent, bitangent, t_range: (-0.5 * span_t, 0.5 * span_t), b_range: (-0.5 * span_b, 0.5 * span_b), dist, px_per_mm: tile_size as f32 / (2.0 * dist * tan_half * 1000.0) }
}

pub(super) fn make_cone_camera(frame: &SeamFrame, yaw_deg: f32, pitch_deg: f32, fov_y_deg: f32) -> Camera {
    let ((sy, cy), (sp, cp)) = (dmath::sin_cos(yaw_deg.to_radians()), dmath::sin_cos(pitch_deg.to_radians()));
    let dir = math3::normalize(math3::add(math3::add(math3::scale(frame.normal, cp * cy), math3::scale(frame.tangent, cp * sy)), math3::scale(frame.bitangent, sp)));
    Camera::look_at(math3::add(frame.center, math3::scale(dir, frame.dist)), frame.center, math3::scale(frame.bitangent, -1.0), Projection::Perspective { fov_y_deg, near: (frame.dist * 0.02).clamp(0.001, 0.1), far: (frame.dist * 10.0).max(5.0) })
}

pub(super) fn rasterize_target_area(pos: &[[f32; 3]], tris: &[[u32; 3]], tri_part: &[u8], cam: &Camera, tile_size: u32) -> u32 {
    let (mut c, mut id_buf) = (Canvas::new(tile_size, tile_size, BG), vec![0u32; (tile_size as usize) * (tile_size as usize)]);
    for (ti, &t) in tris.iter().enumerate() {
        if tri_part[ti] != 3 { continue; }
        let (a, b, d) = (t[0] as usize, t[1] as usize, t[2] as usize);
        if a < pos.len() && b < pos.len() && d < pos.len() && is_finite3(pos[a]) && is_finite3(pos[b]) && is_finite3(pos[d]) {
            c.draw_triangle_flat(cam, [pos[a], pos[b], pos[d]], COL_TARGET_LEAK, Some((&mut id_buf, 3)));
        }
    }
    id_buf.into_iter().filter(|&v| v == 3).count() as u32
}

#[allow(clippy::too_many_arguments)]
pub(super) fn rasterize_cone_tile(
    pos: &[[f32; 3]], tris: &[[u32; 3]], tri_part: &[u8], tris_a: &[usize], tris_b: &[usize],
    frame: &SeamFrame, cam: &Camera, tile_size: u32, zone_box: Option<([f32; 3], [f32; 3])>,
    part_names: (&str, &str, Option<&str>), label: &str,
) -> TileEval {
    let (has_target, w, n_px) = (part_names.2.is_some(), tile_size as usize, (tile_size as usize) * (tile_size as usize));
    let (mut tile, mut full_id) = (Canvas::new(tile_size, tile_size, BG), vec![0u32; n_px]);
    let light = math3::normalize(math3::add(math3::scale(cam.forward, -0.78), math3::add(math3::scale(cam.up, 0.45), math3::scale(cam.right, 0.42))));
    for (ti, &t) in tris.iter().enumerate() {
        let (a, b, d) = (t[0] as usize, t[1] as usize, t[2] as usize);
        if a >= pos.len() || b >= pos.len() || d >= pos.len() || !is_finite3(pos[a]) || !is_finite3(pos[b]) || !is_finite3(pos[d]) { continue; }
        let pid = u32::from(tri_part[ti]);
        let base = match pid { 1 => COL_PART_A, 2 => COL_PART_B, 3 => COL_TARGET_LEAK, _ => COL_OTHER };
        let tri = [pos[a], pos[b], pos[d]];
        tile.draw_triangle_flat(cam, tri, shade_tri(tri, base, light), Some((&mut full_id, pid)));
    }

    let (mut leak_px, mut baffle_px, mut leak_hotspot) = (0u32, 0u32, None);
    if has_target {
        let (mut occ_c, mut occ_id) = (Canvas::new(tile_size, tile_size, BG), vec![0u32; n_px]);
        for (ti, &t) in tris.iter().enumerate() {
            let pid = u32::from(tri_part[ti]);
            if pid != 1 && pid != 2 && pid != 3 { continue; }
            let (a, b, d) = (t[0] as usize, t[1] as usize, t[2] as usize);
            if a < pos.len() && b < pos.len() && d < pos.len() && is_finite3(pos[a]) && is_finite3(pos[b]) && is_finite3(pos[d]) {
                occ_c.draw_triangle_flat(cam, [pos[a], pos[b], pos[d]], COL_TARGET_LEAK, Some((&mut occ_id, pid)));
            }
        }
        let (mut leak_mask, mut best_leak, ctr_px) = (vec![false; n_px], None::<(f32, u32, u32, f32)>, (w as f32) * 0.5);
        for y in 0..w { for x in 0..w {
            let i = y * w + x;
            if occ_id[i] == 3 {
                leak_px += 1; leak_mask[i] = true;
                if full_id[i] == 4 { baffle_px += 1; }
                let d = occ_c.depth[i];
                if d.is_finite() {
                    let c2 = (x as f32 - ctr_px) * (x as f32 - ctr_px) + (y as f32 - ctr_px) * (y as f32 - ctr_px);
                    if best_leak.is_none_or(|(bd, _, _, bc)| d < bd - 1e-5 || ((d - bd).abs() <= 1e-5 && c2 < bc)) { best_leak = Some((d, x as u32, y as u32, c2)); }
                }
            }
        } }
        if let Some((d, lx, ly, _)) = best_leak {
            let hit = unproject_pixel(cam, lx, ly, tile_size, tile_size, d).unwrap_or(frame.center);
            let verts = [nearest_part_vert(pos, tris, tris_a, hit), nearest_part_vert(pos, tris, tris_b, hit)].into_iter().flatten().collect();
            leak_hotspot = Some(SightHotspot::new("cone_leak", leak_px as f32, "px", hit, part_names.2.unwrap_or("target")).with_px([lx, ly]).with_view(label).with_verts(verts));
        }
        for y in 0..w { for x in 0..w {
            let i = y * w + x;
            if leak_mask[i] { tile.put_pixel(x as i32, y as i32, if full_id[i] == 4 { COL_BAFFLE } else { COL_TARGET_LEAK }); }
            else if (x > 0 && leak_mask[i - 1]) || (x + 1 < w && leak_mask[i + 1]) || (y > 0 && leak_mask[i - w]) || (y + 1 < w && leak_mask[i + w]) { tile.put_pixel(x as i32, y as i32, COL_LEAK_HALO); }
        } }
    }

    let in_seam_band = |wp: [f32; 3]| -> bool {
        if let Some((lo, hi)) = zone_box {
            return wp[0] >= lo[0] - 0.001 && wp[0] <= hi[0] + 0.001 && wp[1] >= lo[1] - 0.001 && wp[1] <= hi[1] + 0.001 && wp[2] >= lo[2] - 0.001 && wp[2] <= hi[2] + 0.001;
        }
        let rel = math3::sub(wp, frame.center);
        let (t, b) = (math3::dot(rel, frame.tangent), math3::dot(rel, frame.bitangent));
        t >= frame.t_range.0 - 0.002 && t <= frame.t_range.1 + 0.002 && b.abs() <= ((frame.b_range.1 - frame.b_range.0) * 0.35).max(0.004)
    };
    let (mut tile_s, mut seam_s) = (Vec::<(f32, f32, [u32; 2], [f32; 3])>::new(), Vec::new());
    for y in 0..w { for x in 0..w {
        let (i, id0) = (y * w + x, full_id[y * w + x]);
        if id0 != 1 && id0 != 2 { continue; }
        let other = if id0 == 1 { 2 } else { 1 };
        for (nx, ny) in [(x + 1, y), (x, y + 1)] {
            if nx < w && ny < w {
                let j = ny * w + nx;
                if full_id[j] == other && tile.depth[i].is_finite() && tile.depth[j].is_finite() {
                    let (da, db) = if id0 == 1 { (tile.depth[i], tile.depth[j]) } else { (tile.depth[j], tile.depth[i]) };
                    let signed_mm = (da - db) * 1000.0;
                    let wp = unproject_pixel(cam, x as u32, y as u32, tile_size, tile_size, 0.5 * (da + db)).unwrap_or(frame.center);
                    let rec = (signed_mm.abs(), signed_mm, [x as u32, y as u32], wp);
                    tile_s.push(rec);
                    if in_seam_band(wp) { seam_s.push(rec); }
                }
            }
        }
    } }
    tile_s.sort_by(|a, b| a.0.total_cmp(&b.0));
    seam_s.sort_by(|a, b| a.0.total_cmp(&b.0));
    let tile_step_mm = if tile_s.is_empty() { 0.0 } else { percentile_rec(&tile_s, 0.90).0 };
    let seam_band_step_mm = if seam_s.is_empty() { 0.0 } else { percentile_rec(&seam_s, 0.90).0 };
    let (chosen, gate) = if !seam_s.is_empty() { (Some(percentile_rec(&seam_s, 0.90)), "seam_step") } else if !tile_s.is_empty() { (Some(percentile_rec(&tile_s, 0.90)), "tile_step") } else { (None, "seam_step") };
    let step_hotspot = chosen.filter(|r| r.0 > 0.01).map(|r| {
        let verts = [nearest_part_vert(pos, tris, tris_a, r.3), nearest_part_vert(pos, tris, tris_b, r.3)].into_iter().flatten().collect();
        SightHotspot::new(gate, r.1, "mm", r.3, format!("{}|{}", part_names.0, part_names.1)).with_px(r.2).with_view(label).with_verts(verts)
    });
    let badge = if has_target { format!("{label} L:{leak_px}") } else { label.to_owned() };
    tile.draw_label_badge(4, 4, &badge, if leak_px > 0 { [255, 110, 120, 255] } else { [220, 240, 230, 255] }, [10, 12, 18, 215]);
    TileEval { tile, leak_px, baffle_px, border_step_mm: tile_step_mm, signed_step_mm: chosen.map_or(0.0, |r| r.1), seam_band_step_mm, tile_step_mm, leak_hotspot, step_hotspot }
}

pub(super) fn compute_3d_rim_metrics(pos: &[[f32; 3]], tris: &[[u32; 3]], tris_a: &[usize], tris_b: &[usize], frame: &SeamFrame, name_a: &str, name_b: &str) -> RimMetrics {
    if tris_a.is_empty() || tris_b.is_empty() {
        return RimMetrics { min_gap_mm: 0.0, rim_gap_mm: 0.0, max_pen_mm: 0.0, normal_flips: 0, flip_hits: Vec::new(), stations: Vec::new() };
    }
    let range_t = |ids: &[usize]| ids.iter().flat_map(|&ti| tris[ti]).fold((f32::INFINITY, f32::NEG_INFINITY), |(lo, hi), vi| {
        let t = math3::dot(math3::sub(pos[vi as usize], frame.center), frame.tangent); (lo.min(t), hi.max(t))
    });
    let ((ta_lo, ta_hi), (tb_lo, tb_hi)) = (range_t(tris_a), range_t(tris_b));
    let (t_lo, t_hi) = if ta_hi.min(tb_hi) > ta_lo.max(tb_lo) + 1e-5 { (ta_lo.max(tb_lo), ta_hi.min(tb_hi)) } else { (ta_lo.min(tb_lo), ta_hi.max(tb_hi)) };
    let (mut station_gaps, mut stations) = (Vec::with_capacity(20), Vec::with_capacity(20));
    for s in 0..20usize {
        let tk = t_lo + ((s as f32 + 0.5) / 20.0) * (t_hi - t_lo);
        let (pa, pb) = (sample_part_at_tangent_station(pos, tris, tris_a, frame, tk), sample_part_at_tangent_station(pos, tris, tris_b, frame, tk));
        if let (Some(ra), Some(rb)) = (select_front_rim(&pa, frame, true), select_front_rim(&pb, frame, false)) {
            let delta = math3::sub(rb, ra);
            let b_diff = math3::dot(delta, frame.bitangent);
            let gap_mm = if b_diff < -1e-5 { b_diff * 1000.0 } else { math3::length(delta) * 1000.0 };
            let verts = [nearest_part_vert(pos, tris, tris_a, ra), nearest_part_vert(pos, tris, tris_b, rb)].into_iter().flatten().collect();
            station_gaps.push(gap_mm);
            stations.push(RimStation { gap_mm, pos: math3::scale(math3::add(ra, rb), 0.5), verts });
        }
    }
    let box_of = |ids: &[usize]| ids.iter().flat_map(|&ti| tris[ti]).fold(([f32::INFINITY; 3], [f32::NEG_INFINITY; 3]), |(lo, hi), vi| (math3::vmin(lo, pos[vi as usize]), math3::vmax(hi, pos[vi as usize])));
    let ((ba, bb), pad) = ((box_of(tris_a), box_of(tris_b)), [0.005f32; 3]);
    let seam_box = (math3::vmax(math3::sub(ba.0, pad), math3::sub(bb.0, pad)), math3::vmin(math3::add(ba.1, pad), math3::add(bb.1, pad)));
    let filter_near = |ids: &[usize]| ids.iter().filter_map(|&ti| { let t = tris[ti]; let b = tri_aabb([pos[t[0] as usize], pos[t[1] as usize], pos[t[2] as usize]]); aabb_overlaps(b, seam_box, 1e-5).then_some((ti, b)) }).collect::<Vec<_>>();
    let (near_a, near_b) = (filter_near(tris_a), filter_near(tris_b));
    if station_gaps.is_empty() {
        let (mut best, mut best_p, mut best_v) = (f32::INFINITY, frame.center, 0u32);
        let ca: Vec<usize> = if near_a.is_empty() { tris_a.to_vec() } else { near_a.iter().map(|&(ti, _)| ti).collect() };
        let cb: Vec<usize> = if near_b.is_empty() { tris_b.to_vec() } else { near_b.iter().map(|&(ti, _)| ti).collect() };
        for &tia in &ca { let vi = tris[tia][0]; for &tib in &cb { let tb = tris[tib]; let d2 = point_triangle_distance_sq(pos[vi as usize], pos[tb[0] as usize], pos[tb[1] as usize], pos[tb[2] as usize]); if d2 < best { best = d2; best_p = pos[vi as usize]; best_v = vi; } } }
        if best.is_finite() { let g = best.sqrt() * 1000.0; station_gaps.push(g); stations.push(RimStation { gap_mm: g, pos: best_p, verts: vec![best_v] }); }
    }
    let max_pen_m = compute_max_pen_m(pos, tris, &near_a, &near_b, seam_box);
    let mut flip_hits = find_normal_flips(pos, tris, tris_a, name_a);
    flip_hits.extend(find_normal_flips(pos, tris, tris_b, name_b));
    flip_hits.sort_by(|a, b| a.dot.total_cmp(&b.dot).then_with(|| a.verts.cmp(&b.verts)));
    station_gaps.sort_by(f32::total_cmp);
    RimMetrics {
        min_gap_mm: station_gaps.first().copied().unwrap_or(0.0),
        rim_gap_mm: if station_gaps.is_empty() { 0.0 } else { percentile(&station_gaps, 0.90) },
        max_pen_mm: max_pen_m * 1000.0, normal_flips: flip_hits.len(), flip_hits, stations,
    }
}

type TriAabb = (usize, ([f32; 3], [f32; 3]));
type EdgeNormalRec = ([f32; 3], u32, u32);

fn compute_max_pen_m(pos: &[[f32; 3]], tris: &[[u32; 3]], near_a: &[TriAabb], near_b: &[TriAabb], seam_box: ([f32; 3], [f32; 3])) -> f32 {
    if near_a.is_empty() || near_b.is_empty() { return 0.0; }
    let ext = math3::sub(seam_box.1, seam_box.0);
    let inv_c = 1.0 / (ext[0].max(ext[1]).max(ext[2]) / 12.0).max(0.002);
    let to_cell = |p: [f32; 3]| [0, 1, 2].map(|k| dmath::floor((p[k] - seam_box.0[k]) * inv_c) as i32);
    let (mut grid_b, mut overflow_b) = (BTreeMap::<[i32; 3], Vec<usize>>::new(), Vec::new());
    for (bi, &(_, (lo, hi))) in near_b.iter().enumerate() {
        let (c0, c1) = (to_cell(lo), to_cell(hi));
        if c1[0] - c0[0] > 8 || c1[1] - c0[1] > 8 || c1[2] - c0[2] > 8 { overflow_b.push(bi); continue; }
        for x in c0[0]..=c1[0] { for y in c0[1]..=c1[1] { for z in c0[2]..=c1[2] { grid_b.entry([x, y, z]).or_default().push(bi); } } }
    }
    let (mut max_pen_m, mut tested) = (0.0f32, Vec::new());
    for &(tia, ba) in near_a {
        let ia = tris[tia];
        let ta = [pos[ia[0] as usize], pos[ia[1] as usize], pos[ia[2] as usize]];
        tested.clear(); tested.extend_from_slice(&overflow_b);
        let (c0, c1) = (to_cell(ba.0), to_cell(ba.1));
        if c1[0] - c0[0] > 8 || c1[1] - c0[1] > 8 || c1[2] - c0[2] > 8 { tested.extend(0..near_b.len()); }
        else { for x in c0[0]..=c1[0] { for y in c0[1]..=c1[1] { for z in c0[2]..=c1[2] { if let Some(b) = grid_b.get(&[x, y, z]) { tested.extend_from_slice(b); } } } } }
        tested.sort_unstable(); tested.dedup();
        for &bi in &tested {
            let (tib, bb) = near_b[bi];
            if !aabb_overlaps(ba, bb, 1e-5) { continue; }
            let ib = tris[tib];
            if triangles_share_vertex(ia, ib, pos) { continue; }
            if let Some(pen) = tri_tri_intersect_depth(ta, [pos[ib[0] as usize], pos[ib[1] as usize], pos[ib[2] as usize]]) { max_pen_m = max_pen_m.max(pen); }
        }
    }
    max_pen_m
}

fn sample_part_at_tangent_station(pos: &[[f32; 3]], tris: &[[u32; 3]], part_tris: &[usize], frame: &SeamFrame, tk: f32) -> Vec<[f32; 3]> {
    let mut pts = Vec::new();
    for &ti in part_tris {
        let v = tris[ti].map(|i| pos[i as usize]);
        let ts = v.map(|p| math3::dot(math3::sub(p, frame.center), frame.tangent));
        for (i, j) in [(0, 1), (1, 2), (2, 0)] {
            let (a, b) = (ts[i], ts[j]);
            if (a <= tk && tk <= b) || (b <= tk && tk <= a) {
                let d = b - a;
                pts.push(math3::lerp(v[i], v[j], if d.abs() > 1e-7 { ((tk - a) / d).clamp(0.0, 1.0) } else { 0.5 }));
            }
        }
    }
    pts
}

fn select_front_rim(pts: &[[f32; 3]], frame: &SeamFrame, want_max_b: bool) -> Option<[f32; 3]> {
    if pts.is_empty() { return None; }
    let n_floor = pts.iter().map(|&p| math3::dot(math3::sub(p, frame.center), frame.normal)).fold(f32::NEG_INFINITY, f32::max) - 0.0004;
    let mut best: Option<([f32; 3], f32)> = None;
    for &p in pts {
        let rel = math3::sub(p, frame.center);
        if math3::dot(rel, frame.normal) < n_floor { continue; }
        let b = math3::dot(rel, frame.bitangent);
        if best.is_none_or(|(_, cur)| if want_max_b { b > cur } else { b < cur }) { best = Some((p, b)); }
    }
    best.map(|(p, _)| p)
}

fn find_normal_flips(pos: &[[f32; 3]], tris: &[[u32; 3]], part_tris: &[usize], part: &str) -> Vec<NormalFlipHit> {
    if part_tris.len() < 2 { return Vec::new(); }
    let (v2w, wpos) = weld_positions(pos);
    let mut edge_nrms: BTreeMap<(usize, usize), Vec<EdgeNormalRec>> = BTreeMap::new();
    for &ti in part_tris {
        let t = tris[ti];
        let (Some(wa), Some(wb), Some(wc)) = (v2w.get(t[0] as usize).copied().flatten(), v2w.get(t[1] as usize).copied().flatten(), v2w.get(t[2] as usize).copied().flatten()) else { continue };
        let n = math3::normalize(math3::tri_normal(pos[t[0] as usize], pos[t[1] as usize], pos[t[2] as usize]));
        if math3::dot(n, n) < 0.5 { continue; }
        for ((wu, ru), (wv, rv)) in [((wa, t[0]), (wb, t[1])), ((wb, t[1]), (wc, t[2])), ((wc, t[2]), (wa, t[0]))] {
            if wu != wv { edge_nrms.entry(if wu < wv { (wu, wv) } else { (wv, wu) }).or_default().push(if wu < wv { (n, ru, rv) } else { (n, rv, ru) }); }
        }
    }
    edge_nrms.iter().filter(|(_, ns)| ns.len() == 2 && math3::dot(ns[0].0, ns[1].0) < -0.85).map(|(&(wu, wv), ns)| NormalFlipHit {
        part: part.to_owned(), dot: math3::dot(ns[0].0, ns[1].0),
        midpoint: math3::scale(math3::add(wpos[wu], wpos[wv]), 0.5), verts: [ns[0].1, ns[0].2],
    }).collect()
}

fn nearest_part_vert(pos: &[[f32; 3]], tris: &[[u32; 3]], part_tris: &[usize], target: [f32; 3]) -> Option<u32> {
    let mut best: Option<(f32, u32)> = None;
    for &ti in part_tris {
        for &vi in &tris[ti] {
            let p = pos[vi as usize];
            if !is_finite3(p) { continue; }
            let d = math3::sub(p, target); let d2 = math3::dot(d, d);
            if best.is_none_or(|(bd, bv)| d2 < bd - 1e-12 || ((d2 - bd).abs() <= 1e-12 && vi < bv)) { best = Some((d2, vi)); }
        }
    }
    best.map(|(_, vi)| vi)
}

fn unproject_pixel(cam: &Camera, px: u32, py: u32, width: u32, height: u32, depth: f32) -> Option<[f32; 3]> {
    if width == 0 || height == 0 || !depth.is_finite() || depth <= 0.0 { return None; }
    let (w, h) = (width as f32, height as f32);
    let (ndc_x, ndc_y, asp) = (((px as f32 + 0.5) / w) * 2.0 - 1.0, 1.0 - ((py as f32 + 0.5) / h) * 2.0, w / h);
    let (vx, vy) = match cam.projection {
        Projection::Perspective { fov_y_deg, .. } => { let th = dmath::tan((fov_y_deg * 0.5).to_radians()).max(1e-4); (ndc_x * asp * th * depth, ndc_y * th * depth) }
        Projection::Ortho { half_height, .. } => (ndc_x * half_height * asp, ndc_y * half_height),
    };
    let wp = math3::add(cam.eye, math3::add(math3::add(math3::scale(cam.right, vx), math3::scale(cam.up, vy)), math3::scale(cam.forward, depth)));
    is_finite3(wp).then_some(wp)
}

fn shade_tri(tri: [[f32; 3]; 3], base: Rgba8, light_dir: [f32; 3]) -> Rgba8 {
    let shade = (0.34 + 0.66 * math3::dot(math3::normalize(math3::tri_normal(tri[0], tri[1], tri[2])), light_dir).abs()).clamp(0.2, 1.0);
    [dmath::round(f32::from(base[0]) * shade).clamp(0.0, 255.0) as u8, dmath::round(f32::from(base[1]) * shade).clamp(0.0, 255.0) as u8, dmath::round(f32::from(base[2]) * shade).clamp(0.0, 255.0) as u8, base[3]]
}

fn ortho_fallback(n: [f32; 3]) -> [f32; 3] { math3::normalize(math3::cross(if n[1].abs() > 0.9 { [1.0, 0.0, 0.0] } else { [0.0, 1.0, 0.0] }, n)) }
fn percentile(sorted: &[f32], q: f32) -> f32 { if sorted.is_empty() { 0.0 } else { sorted[(dmath::round((sorted.len() - 1) as f32 * q.clamp(0.0, 1.0)) as usize).min(sorted.len() - 1)] } }
fn percentile_rec<T: Copy>(sorted: &[T], q: f32) -> T { sorted[(dmath::round((sorted.len() - 1) as f32 * q.clamp(0.0, 1.0)) as usize).min(sorted.len() - 1)] }
