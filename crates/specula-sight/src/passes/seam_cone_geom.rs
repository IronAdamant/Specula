//! Internal geometry, semantic-ID rasterization, and 3D rim-clearance helpers for [`super::seam_cone`].

use std::collections::BTreeMap;

use specula_asset_ir::AssetIR;
use specula_core::dmath;
use specula_model::math3;

use crate::geom::{
    aabb_overlaps, point_triangle_distance_sq, tri_aabb, tri_tri_intersect_depth,
    triangles_share_vertex,
};
use crate::passes::quad_topology::weld_positions;
use crate::raster::{Camera, Canvas, Projection, Rgba8};

use super::SeamConeOptions;

pub(super) const BG: Rgba8 = [16, 18, 24, 255];
const COL_PART_A: Rgba8 = [74, 152, 218, 255];
const COL_PART_B: Rgba8 = [76, 194, 154, 255];
const COL_TARGET_LEAK: Rgba8 = [255, 38, 72, 255];
const COL_LEAK_HALO: Rgba8 = [255, 218, 52, 255];
const COL_OTHER: Rgba8 = [148, 126, 98, 255];
const COL_BAFFLE: Rgba8 = [245, 138, 42, 255];

pub(super) struct SeamFrame {
    pub center: [f32; 3],
    pub normal: [f32; 3],
    pub tangent: [f32; 3],
    pub bitangent: [f32; 3],
    pub dist: f32,
    pub px_per_mm: f32,
}

pub(super) struct RimMetrics {
    pub min_gap_mm: f32,
    pub rim_gap_mm: f32,
    pub max_pen_mm: f32,
    pub normal_flips: usize,
}

fn match_submesh_pattern(asset: &AssetIR, pat: &str) -> Vec<bool> {
    let p = pat.trim().to_ascii_lowercase();
    let n = asset.geometry.submeshes.len();
    if p.is_empty() || n == 0 { return vec![false; n]; }
    let mat_name = |mi: usize| asset.materials.get(mi).map_or("", |m| m.name.as_str()).to_ascii_lowercase();
    let exact: Vec<bool> = asset.geometry.submeshes.iter().map(|sm| {
        sm.name.to_ascii_lowercase() == p || mat_name(sm.material_index) == p
    }).collect();
    if exact.iter().any(|&b| b) { return exact; }
    asset.geometry.submeshes.iter().map(|sm| {
        sm.name.to_ascii_lowercase().contains(&p) || mat_name(sm.material_index).contains(&p)
    }).collect()
}

pub(super) fn assign_tri_part_ids(asset: &AssetIR, tri_count: usize, part_a: &str, part_b: &str, target: Option<&str>) -> Vec<u8> {
    let mut out = vec![4u8; tri_count];
    let (ma, mb, mt) = (match_submesh_pattern(asset, part_a), match_submesh_pattern(asset, part_b), target.map(|t| match_submesh_pattern(asset, t)));
    for (si, sm) in asset.geometry.submeshes.iter().enumerate() {
        let id = if mt.as_ref().is_some_and(|v| v[si]) { 3 } else if ma[si] { 1 } else if mb[si] { 2 } else { 4 };
        let s = ((sm.first_index as usize) / 3).min(tri_count);
        let e = (((sm.first_index as usize) + (sm.index_count as usize)) / 3).min(tri_count);
        for slot in &mut out[s..e] { *slot = id; }
    }
    out
}

pub(super) fn collect_part_tris(pos: &[[f32; 3]], tris: &[[u32; 3]], tri_part: &[u8], zone_box: Option<([f32; 3], [f32; 3])>) -> (Vec<usize>, Vec<usize>, Vec<usize>) {
    let in_zone = |ti: usize| -> bool {
        let t = tris[ti];
        let (a, b, c) = (t[0] as usize, t[1] as usize, t[2] as usize);
        if a >= pos.len() || b >= pos.len() || c >= pos.len() { return false; }
        let Some((lo, hi)) = zone_box else { return true };
        let cen = math3::scale(math3::add(math3::add(pos[a], pos[b]), pos[c]), 1.0 / 3.0);
        cen[0] >= lo[0] && cen[0] <= hi[0] && cen[1] >= lo[1] && cen[1] <= hi[1] && cen[2] >= lo[2] && cen[2] <= hi[2]
    };
    let (mut ta, mut tb, mut tt) = (Vec::new(), Vec::new(), Vec::new());
    for (ti, &part) in tri_part.iter().enumerate().take(tris.len()) {
        if !in_zone(ti) { continue; }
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
        for k in 0..3 {
            c_acc[k] += (pa[k] as f64 + pb[k] as f64 + pc[k] as f64) / 3.0;
            n_acc[k] += rn[k] as f64;
        }
    }
    let inv = 1.0 / ids.len() as f64;
    let cen = [(c_acc[0] * inv) as f32, (c_acc[1] * inv) as f32, (c_acc[2] * inv) as f32];
    let n = math3::normalize([n_acc[0] as f32, n_acc[1] as f32, n_acc[2] as f32]);
    (cen, if math3::dot(n, n) > 0.5 { n } else { [0.0, 0.0, 1.0] })
}

#[allow(clippy::too_many_arguments)]
pub(super) fn build_seam_frame(
    pos: &[[f32; 3]],
    tris: &[[u32; 3]],
    tris_a: &[usize],
    tris_b: &[usize],
    tris_t: &[usize],
    opts: &SeamConeOptions,
    tile_size: u32,
    fov_y_deg: f32,
) -> SeamFrame {
    let (ca, na) = tri_centroid_and_normal_sum(pos, tris, tris_a);
    let (cb, nb) = tri_centroid_and_normal_sum(pos, tris, tris_b);
    let mut ab_dir = math3::normalize(math3::sub(cb, ca));
    if math3::dot(ab_dir, ab_dir) < 0.5 {
        ab_dir = [0.0, -1.0, 0.0];
    }
    let mut normal = opts.seam_normal.map(math3::normalize).filter(|n| math3::dot(*n, *n) > 0.5).unwrap_or_else(|| {
        let n = math3::normalize(math3::add(na, nb));
        if math3::dot(n, n) > 0.5 { n } else { [0.0, 0.0, 1.0] }
    });
    if !tris_t.is_empty() && opts.seam_normal.is_none() {
        let (ct, _) = tri_centroid_and_normal_sum(pos, tris, tris_t);
        let mid = math3::scale(math3::add(ca, cb), 0.5);
        if math3::dot(math3::sub(mid, ct), normal) < 0.0 {
            normal = math3::scale(normal, -1.0);
        }
    }
    let (tangent, bitangent) = if let Some(t_in) = opts.seam_tangent {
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

    let (bmin, bmax) = if let Some(zb) = opts.zone_box {
        zb
    } else {
        let (mut lo, mut hi) = ([f32::INFINITY; 3], [f32::NEG_INFINITY; 3]);
        for &ti in tris_a.iter().chain(tris_b.iter()) {
            for &vi in &tris[ti] {
                let p = pos[vi as usize];
                lo = math3::vmin(lo, p);
                hi = math3::vmax(hi, p);
            }
        }
        if !lo[0].is_finite() { ([-0.02; 3], [0.02; 3]) } else { (lo, hi) }
    };
    let center = math3::scale(math3::add(bmin, bmax), 0.5);
    let ext = math3::sub(bmax, bmin);
    let span_t = ext[0] * tangent[0].abs() + ext[1] * tangent[1].abs() + ext[2] * tangent[2].abs();
    let span_b = ext[0] * bitangent[0].abs() + ext[1] * bitangent[1].abs() + ext[2] * bitangent[2].abs();
    let span_n = ext[0] * normal[0].abs() + ext[1] * normal[1].abs() + ext[2] * normal[2].abs();
    let frame_span = span_t.max(span_b).max(0.012);
    let tan_half = dmath::tan((fov_y_deg * 0.5).to_radians()).max(0.05);
    let dist = (frame_span * 1.25 * 0.5 / tan_half).max(span_n * 0.6 + 0.04);
    let px_per_mm = tile_size as f32 / (2.0 * dist * tan_half * 1000.0);
    SeamFrame { center, normal, tangent, bitangent, dist, px_per_mm }
}

pub(super) fn make_cone_camera(frame: &SeamFrame, yaw_deg: f32, pitch_deg: f32, fov_y_deg: f32) -> Camera {
    let (sy, cy) = dmath::sin_cos(yaw_deg.to_radians());
    let (sp, cp) = dmath::sin_cos(pitch_deg.to_radians());
    let dir = math3::normalize(math3::add(
        math3::add(math3::scale(frame.normal, cp * cy), math3::scale(frame.tangent, cp * sy)),
        math3::scale(frame.bitangent, sp),
    ));
    let eye = math3::add(frame.center, math3::scale(dir, frame.dist));
    let near = (frame.dist * 0.02).clamp(0.002, 0.1);
    let far = (frame.dist * 10.0).max(5.0);
    Camera::look_at(
        eye,
        frame.center,
        math3::scale(frame.bitangent, -1.0),
        Projection::Perspective { fov_y_deg, near, far },
    )
}

pub(super) fn rasterize_target_area(
    pos: &[[f32; 3]],
    tris: &[[u32; 3]],
    tri_part: &[u8],
    cam: &Camera,
    tile_size: u32,
) -> u32 {
    let mut c = Canvas::new(tile_size, tile_size, BG);
    let mut id_buf = vec![0u32; (tile_size as usize) * (tile_size as usize)];
    for (ti, &t) in tris.iter().enumerate() {
        if tri_part[ti] != 3 { continue; }
        let (a, b, d) = (t[0] as usize, t[1] as usize, t[2] as usize);
        if a < pos.len() && b < pos.len() && d < pos.len() {
            c.draw_triangle_flat(cam, [pos[a], pos[b], pos[d]], COL_TARGET_LEAK, Some((&mut id_buf, 3)));
        }
    }
    id_buf.into_iter().filter(|&v| v == 3).count() as u32
}

pub(super) fn rasterize_cone_tile(
    pos: &[[f32; 3]],
    tris: &[[u32; 3]],
    tri_part: &[u8],
    cam: &Camera,
    tile_size: u32,
    has_target: bool,
    label: &str,
) -> (Canvas, u32, u32, f32) {
    let n_px = (tile_size as usize) * (tile_size as usize);
    let mut tile = Canvas::new(tile_size, tile_size, BG);
    let mut full_id = vec![0u32; n_px];
    let light = math3::normalize(math3::add(
        math3::scale(cam.forward, -0.78),
        math3::add(math3::scale(cam.up, 0.45), math3::scale(cam.right, 0.42)),
    ));

    for (ti, &t) in tris.iter().enumerate() {
        let (a, b, d) = (t[0] as usize, t[1] as usize, t[2] as usize);
        if a >= pos.len() || b >= pos.len() || d >= pos.len() { continue; }
        let pid = u32::from(tri_part[ti]);
        let base = match pid { 1 => COL_PART_A, 2 => COL_PART_B, 3 => COL_TARGET_LEAK, _ => COL_OTHER };
        let tri = [pos[a], pos[b], pos[d]];
        tile.draw_triangle_flat(cam, tri, shade_tri(tri, base, light), Some((&mut full_id, pid)));
    }

    let (mut leak_px, mut baffle_px) = (0u32, 0u32);
    let w = tile_size as usize;
    if has_target {
        let mut occ_c = Canvas::new(tile_size, tile_size, BG);
        let mut occ_id = vec![0u32; n_px];
        for (ti, &t) in tris.iter().enumerate() {
            let pid = u32::from(tri_part[ti]);
            if pid != 1 && pid != 2 && pid != 3 { continue; }
            let (a, b, d) = (t[0] as usize, t[1] as usize, t[2] as usize);
            if a < pos.len() && b < pos.len() && d < pos.len() {
                occ_c.draw_triangle_flat(cam, [pos[a], pos[b], pos[d]], COL_TARGET_LEAK, Some((&mut occ_id, pid)));
            }
        }
        let mut leak_mask = vec![false; n_px];
        for i in 0..n_px {
            if occ_id[i] == 3 {
                leak_px += 1;
                leak_mask[i] = true;
                if full_id[i] == 4 { baffle_px += 1; }
            }
        }
        for y in 0..w {
            for x in 0..w {
                let i = y * w + x;
                if leak_mask[i] {
                    tile.put_pixel(x as i32, y as i32, if full_id[i] == 4 { COL_BAFFLE } else { COL_TARGET_LEAK });
                } else if (x > 0 && leak_mask[i - 1])
                    || (x + 1 < w && leak_mask[i + 1])
                    || (y > 0 && leak_mask[i - w])
                    || (y + 1 < w && leak_mask[i + w])
                {
                    tile.put_pixel(x as i32, y as i32, COL_LEAK_HALO);
                }
            }
        }
    }

    let mut steps_mm = Vec::new();
    for y in 0..w {
        for x in 0..w {
            let i = y * w + x;
            let id0 = full_id[i];
            if id0 != 1 && id0 != 2 { continue; }
            let other = if id0 == 1 { 2 } else { 1 };
            for (nx, ny) in [(x + 1, y), (x, y + 1)] {
                if nx < w && ny < w {
                    let j = ny * w + nx;
                    if full_id[j] == other && tile.depth[i].is_finite() && tile.depth[j].is_finite() {
                        steps_mm.push((tile.depth[i] - tile.depth[j]).abs() * 1000.0);
                    }
                }
            }
        }
    }
    steps_mm.sort_by(f32::total_cmp);
    let border_step_mm = if steps_mm.is_empty() { 0.0 } else { percentile(&steps_mm, 0.90) };
    let badge = if has_target { format!("{label} L:{leak_px}") } else { label.to_owned() };
    let fg = if leak_px > 0 { [255, 110, 120, 255] } else { [220, 240, 230, 255] };
    tile.draw_label_badge(4, 4, &badge, fg, [10, 12, 18, 215]);
    (tile, leak_px, baffle_px, border_step_mm)
}

pub(super) fn compute_3d_rim_metrics(
    pos: &[[f32; 3]],
    tris: &[[u32; 3]],
    tris_a: &[usize],
    tris_b: &[usize],
    frame: &SeamFrame,
) -> RimMetrics {
    if tris_a.is_empty() || tris_b.is_empty() {
        return RimMetrics { min_gap_mm: 0.0, rim_gap_mm: 0.0, max_pen_mm: 0.0, normal_flips: 0 };
    }
    let range_t = |ids: &[usize]| -> (f32, f32) {
        let (mut lo, mut hi) = (f32::INFINITY, f32::NEG_INFINITY);
        for &ti in ids {
            for &vi in &tris[ti] {
                let t = math3::dot(math3::sub(pos[vi as usize], frame.center), frame.tangent);
                lo = lo.min(t);
                hi = hi.max(t);
            }
        }
        (lo, hi)
    };
    let ((ta_lo, ta_hi), (tb_lo, tb_hi)) = (range_t(tris_a), range_t(tris_b));
    let (ov_lo, ov_hi) = (ta_lo.max(tb_lo), ta_hi.min(tb_hi));
    let (t_lo, t_hi) = if ov_hi > ov_lo + 1e-5 { (ov_lo, ov_hi) } else { (ta_lo.min(tb_lo), ta_hi.max(tb_hi)) };

    let mut station_gaps = Vec::with_capacity(20);
    for s in 0..20usize {
        let tk = t_lo + ((s as f32 + 0.5) / 20.0) * (t_hi - t_lo);
        let pts_a = sample_part_at_tangent_station(pos, tris, tris_a, frame, tk);
        let pts_b = sample_part_at_tangent_station(pos, tris, tris_b, frame, tk);
        if let (Some(ra), Some(rb)) = (select_front_rim(&pts_a, frame, true), select_front_rim(&pts_b, frame, false)) {
            let delta = math3::sub(rb, ra);
            let b_diff = math3::dot(delta, frame.bitangent);
            let gap_mm = if b_diff < -1e-5 { b_diff * 1000.0 } else { math3::length(delta) * 1000.0 };
            station_gaps.push(gap_mm);
        }
    }

    let box_of = |ids: &[usize]| -> ([f32; 3], [f32; 3]) {
        let (mut lo, mut hi) = ([f32::INFINITY; 3], [f32::NEG_INFINITY; 3]);
        for &ti in ids {
            let t = tris[ti];
            for &vi in &t {
                lo = math3::vmin(lo, pos[vi as usize]);
                hi = math3::vmax(hi, pos[vi as usize]);
            }
        }
        (lo, hi)
    };
    let (ba_all, bb_all) = (box_of(tris_a), box_of(tris_b));
    let pad = [0.005f32; 3];
    let seam_lo = math3::vmax(math3::sub(ba_all.0, pad), math3::sub(bb_all.0, pad));
    let seam_hi = math3::vmin(math3::add(ba_all.1, pad), math3::add(bb_all.1, pad));
    let seam_box = (seam_lo, seam_hi);

    type TriBox = (usize, ([f32; 3], [f32; 3]));
    let filter_near = |ids: &[usize]| -> Vec<TriBox> {
        ids.iter().filter_map(|&ti| {
            let t = tris[ti];
            let b = tri_aabb([pos[t[0] as usize], pos[t[1] as usize], pos[t[2] as usize]]);
            aabb_overlaps(b, seam_box, 1e-5).then_some((ti, b))
        }).collect()
    };
    let (near_a, near_b) = (filter_near(tris_a), filter_near(tris_b));

    if station_gaps.is_empty() {
        let mut best = f32::INFINITY;
        let cand_a: Vec<usize> = if near_a.is_empty() { tris_a.to_vec() } else { near_a.iter().map(|&(ti, _)| ti).collect() };
        let cand_b: Vec<usize> = if near_b.is_empty() { tris_b.to_vec() } else { near_b.iter().map(|&(ti, _)| ti).collect() };
        for &tia in &cand_a {
            let va = pos[tris[tia][0] as usize];
            for &tib in &cand_b {
                let tb = tris[tib];
                best = best.min(point_triangle_distance_sq(va, pos[tb[0] as usize], pos[tb[1] as usize], pos[tb[2] as usize]));
            }
        }
        if best.is_finite() { station_gaps.push(best.sqrt() * 1000.0); }
    }

    let mut max_pen_m = 0.0f32;
    if !near_a.is_empty() && !near_b.is_empty() {
        let ext = math3::sub(seam_hi, seam_lo);
        let cell = (ext[0].max(ext[1]).max(ext[2]) / 12.0).max(0.002);
        let inv_c = 1.0 / cell;
        let to_cell = |p: [f32; 3]| -> [i32; 3] {
            [
                dmath::floor((p[0] - seam_lo[0]) * inv_c) as i32,
                dmath::floor((p[1] - seam_lo[1]) * inv_c) as i32,
                dmath::floor((p[2] - seam_lo[2]) * inv_c) as i32,
            ]
        };
        let mut grid_b: BTreeMap<[i32; 3], Vec<usize>> = BTreeMap::new();
        let mut overflow_b = Vec::new();
        for (bi, &(_, (lo, hi))) in near_b.iter().enumerate() {
            let (c0, c1) = (to_cell(lo), to_cell(hi));
            if c1[0] - c0[0] > 8 || c1[1] - c0[1] > 8 || c1[2] - c0[2] > 8 {
                overflow_b.push(bi);
                continue;
            }
            for x in c0[0]..=c1[0] {
                for y in c0[1]..=c1[1] {
                    for z in c0[2]..=c1[2] {
                        grid_b.entry([x, y, z]).or_default().push(bi);
                    }
                }
            }
        }
        let mut tested = Vec::new();
        for &(tia, ba) in &near_a {
            let ia = tris[tia];
            let ta = [pos[ia[0] as usize], pos[ia[1] as usize], pos[ia[2] as usize]];
            tested.clear();
            tested.extend_from_slice(&overflow_b);
            let (c0, c1) = (to_cell(ba.0), to_cell(ba.1));
            if c1[0] - c0[0] > 8 || c1[1] - c0[1] > 8 || c1[2] - c0[2] > 8 {
                tested.extend(0..near_b.len());
            } else {
                for x in c0[0]..=c1[0] {
                    for y in c0[1]..=c1[1] {
                        for z in c0[2]..=c1[2] {
                            if let Some(bucket) = grid_b.get(&[x, y, z]) { tested.extend_from_slice(bucket); }
                        }
                    }
                }
            }
            tested.sort_unstable();
            tested.dedup();
            for &bi in &tested {
                let (tib, bb) = near_b[bi];
                if !aabb_overlaps(ba, bb, 1e-5) { continue; }
                let ib = tris[tib];
                if triangles_share_vertex(ia, ib, pos) { continue; }
                let tb = [pos[ib[0] as usize], pos[ib[1] as usize], pos[ib[2] as usize]];
                if let Some(pen) = tri_tri_intersect_depth(ta, tb) {
                    max_pen_m = max_pen_m.max(pen);
                }
            }
        }
    }
    let normal_flips = count_normal_flips(pos, tris, tris_a) + count_normal_flips(pos, tris, tris_b);
    station_gaps.sort_by(f32::total_cmp);
    let min_gap_mm = station_gaps.first().copied().unwrap_or(0.0);
    let rim_gap_mm = if station_gaps.is_empty() { 0.0 } else { percentile(&station_gaps, 0.90) };
    RimMetrics { min_gap_mm, rim_gap_mm, max_pen_mm: max_pen_m * 1000.0, normal_flips }
}

fn sample_part_at_tangent_station(
    pos: &[[f32; 3]],
    tris: &[[u32; 3]],
    part_tris: &[usize],
    frame: &SeamFrame,
    tk: f32,
) -> Vec<[f32; 3]> {
    let mut pts = Vec::new();
    for &ti in part_tris {
        let t = tris[ti];
        let v = [pos[t[0] as usize], pos[t[1] as usize], pos[t[2] as usize]];
        let ts = [
            math3::dot(math3::sub(v[0], frame.center), frame.tangent),
            math3::dot(math3::sub(v[1], frame.center), frame.tangent),
            math3::dot(math3::sub(v[2], frame.center), frame.tangent),
        ];
        for (i, j) in [(0, 1), (1, 2), (2, 0)] {
            let (a, b) = (ts[i], ts[j]);
            if (a <= tk && tk <= b) || (b <= tk && tk <= a) {
                let d = b - a;
                let u = if d.abs() > 1e-7 { ((tk - a) / d).clamp(0.0, 1.0) } else { 0.5 };
                pts.push(math3::lerp(v[i], v[j], u));
            }
        }
    }
    pts
}

fn select_front_rim(pts: &[[f32; 3]], frame: &SeamFrame, want_max_b: bool) -> Option<[f32; 3]> {
    if pts.is_empty() { return None; }
    let max_n = pts.iter().map(|&p| math3::dot(math3::sub(p, frame.center), frame.normal)).fold(f32::NEG_INFINITY, f32::max);
    let n_floor = max_n - 0.0004;
    let mut best: Option<([f32; 3], f32)> = None;
    for &p in pts {
        let rel = math3::sub(p, frame.center);
        if math3::dot(rel, frame.normal) < n_floor { continue; }
        let b = math3::dot(rel, frame.bitangent);
        if best.is_none_or(|(_, cur)| if want_max_b { b > cur } else { b < cur }) {
            best = Some((p, b));
        }
    }
    best.map(|(p, _)| p)
}

fn count_normal_flips(pos: &[[f32; 3]], tris: &[[u32; 3]], part_tris: &[usize]) -> usize {
    if part_tris.len() < 2 { return 0; }
    let (v2w, _) = weld_positions(pos);
    let mut edge_nrms: BTreeMap<(usize, usize), Vec<[f32; 3]>> = BTreeMap::new();
    for &ti in part_tris {
        let t = tris[ti];
        let (Some(wa), Some(wb), Some(wc)) = (
            v2w.get(t[0] as usize).copied().flatten(),
            v2w.get(t[1] as usize).copied().flatten(),
            v2w.get(t[2] as usize).copied().flatten(),
        ) else { continue };
        let n = math3::normalize(math3::tri_normal(pos[t[0] as usize], pos[t[1] as usize], pos[t[2] as usize]));
        if math3::dot(n, n) < 0.5 { continue; }
        for (u, v) in [(wa, wb), (wb, wc), (wc, wa)] {
            if u != v { edge_nrms.entry(if u < v { (u, v) } else { (v, u) }).or_default().push(n); }
        }
    }
    edge_nrms.values().filter(|ns| ns.len() == 2 && math3::dot(ns[0], ns[1]) < -0.85).count()
}

fn shade_tri(tri: [[f32; 3]; 3], base: Rgba8, light_dir: [f32; 3]) -> Rgba8 {
    let n = math3::normalize(math3::tri_normal(tri[0], tri[1], tri[2]));
    let shade = (0.34 + 0.66 * math3::dot(n, light_dir).abs()).clamp(0.2, 1.0);
    [
        dmath::round(f32::from(base[0]) * shade).clamp(0.0, 255.0) as u8,
        dmath::round(f32::from(base[1]) * shade).clamp(0.0, 255.0) as u8,
        dmath::round(f32::from(base[2]) * shade).clamp(0.0, 255.0) as u8,
        base[3],
    ]
}

fn ortho_fallback(n: [f32; 3]) -> [f32; 3] {
    let ref_v = if n[1].abs() > 0.9 { [1.0, 0.0, 0.0] } else { [0.0, 1.0, 0.0] };
    math3::normalize(math3::cross(ref_v, n))
}

fn percentile(sorted: &[f32], q: f32) -> f32 {
    if sorted.is_empty() { return 0.0; }
    let idx = dmath::round((sorted.len() - 1) as f32 * q.clamp(0.0, 1.0)) as usize;
    sorted[idx.min(sorted.len() - 1)]
}
