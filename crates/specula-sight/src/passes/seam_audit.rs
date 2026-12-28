//! Universal Inter-Part Contact, Penetration & Clearance Matrix (`seam_audit`).
//!
//! Works identically across ANY multi-part [`AssetIR`] (humans: hair/brows/mustache/beard/cloth
//! over skin; animals: saddle/mane over body; vehicles: tires/doors/chassis; architecture:
//! roof/walls/terrain) using exact signed normal-projected clearance `dot(p_a - p_b, n_b)`.
//!
//! Strictly deterministic (`specula_core::dmath`, `BTreeMap` only, `#![forbid(unsafe_code)]`).

use specula_asset_ir::AssetIR;
use specula_core::dmath;
use specula_core::Json;
use specula_model::math3;

use crate::geom::bounds_of_positions;
use crate::raster::{region_palette, Camera, Canvas, Rgba8};
use crate::SightPassOutput;

/// Signed clearance & penetration summary for one `(part_a -> part_b)` seam pair, separating
/// true outer-shell burial (`dot(n_a, n_b) > 0.20`) from intentional watertight inner back-faces
/// AND auditing reverse host poke-through (`part_b` poking outside `part_a`'s outer shell).
#[derive(Clone, Debug, Default)]
pub struct SeamPairReport {
    pub pair_name: String,
    pub sample_count: usize,
    pub buried_pct: f32,
    pub max_penetration_mm: f32,
    pub mean_signed_clear_mm: f32,
    pub p95_float_mm: f32,
    pub max_float_mm: f32,
    pub outer_sample_count: usize,
    pub inner_lining_count: usize,
    pub outer_buried_pct: f32,
    pub outer_max_penetration_mm: f32,
    pub outer_mean_clear_mm: f32,
    pub host_poking_out_pct: f32,
    pub host_max_poke_mm: f32,
}

impl SeamPairReport {
    pub fn to_json(&self) -> Json {
        Json::obj([
            ("pair", Json::from(self.pair_name.as_str())),
            ("sample_count", Json::from(self.sample_count)),
            ("buried_pct", Json::from(round2(self.buried_pct))),
            ("max_penetration_mm", Json::from(round2(self.max_penetration_mm))),
            ("mean_signed_clear_mm", Json::from(round2(self.mean_signed_clear_mm))),
            ("p95_float_mm", Json::from(round2(self.p95_float_mm))),
            ("max_float_mm", Json::from(round2(self.max_float_mm))),
            ("outer_sample_count", Json::from(self.outer_sample_count)),
            ("inner_lining_count", Json::from(self.inner_lining_count)),
            ("outer_buried_pct", Json::from(round2(self.outer_buried_pct))),
            ("outer_max_penetration_mm", Json::from(round2(self.outer_max_penetration_mm))),
            ("outer_mean_clear_mm", Json::from(round2(self.outer_mean_clear_mm))),
            ("host_poking_out_pct", Json::from(round2(self.host_poking_out_pct))),
            ("host_max_poke_mm", Json::from(round2(self.host_max_poke_mm))),
        ])
    }
}

/// Evaluates signed normal clearance of every vertex in `part_a` against the nearest vertex in
/// `part_b` (optionally bounded to `zone_box = Some((min_m, max_m))`).
///
/// `match_a` / `match_b` receive `(submesh_name_lower, material_name_lower)` and return `true`
/// for submeshes belonging to part A or part B respectively.
pub fn audit_part_pair<FA, FB>(
    asset: &AssetIR,
    posed_pos: &[[f32; 3]],
    pair_name: &str,
    match_a: FA,
    match_b: FB,
    zone_box: Option<([f32; 3], [f32; 3])>,
) -> SeamPairReport
where
    FA: Fn(&str, &str) -> bool,
    FB: Fn(&str, &str) -> bool,
{
    let nv = posed_pos.len();
    let mut rep = SeamPairReport { pair_name: pair_name.to_owned(), ..SeamPairReport::default() };
    if nv == 0 {
        return rep;
    }

    let mut in_a = vec![false; nv];
    let mut in_b = vec![false; nv];
    let idx = &asset.geometry.indices;
    for sm in &asset.geometry.submeshes {
        let sn = sm.name.to_ascii_lowercase();
        let mn = asset
            .materials
            .get(sm.material_index)
            .map_or("", |m| m.name.as_str())
            .to_ascii_lowercase();
        let a_ok = match_a(&sn, &mn);
        let b_ok = match_b(&sn, &mn);
        if !a_ok && !b_ok {
            continue;
        }
        let s = sm.first_index as usize;
        let e = (s + sm.index_count as usize).min(idx.len());
        for &vi in &idx[s..e] {
            let v = vi as usize;
            if v < nv {
                if a_ok { in_a[v] = true; }
                if b_ok { in_b[v] = true; }
            }
        }
    }

    let tris: &[[u32; 3]] = idx.as_chunks::<3>().0;
    let nrms = compute_normals(posed_pos, tris);
    let in_box = |p: [f32; 3], pad: f32| -> bool {
        let Some((lo, hi)) = zone_box else { return true };
        p[0] >= lo[0] - pad
            && p[0] <= hi[0] + pad
            && p[1] >= lo[1] - pad
            && p[1] <= hi[1] + pad
            && p[2] >= lo[2] - pad
            && p[2] <= hi[2] + pad
    };

    let b_pts: Vec<([f32; 3], [f32; 3])> = (0..nv)
        .filter(|&i| in_b[i] && in_box(posed_pos[i], 0.03))
        .map(|i| (posed_pos[i], nrms[i]))
        .collect();
    if b_pts.is_empty() {
        return rep;
    }

    let a_ids: Vec<usize> = (0..nv)
        .filter(|&i| in_a[i] && !in_b[i] && in_box(posed_pos[i], 0.0))
        .collect();
    if a_ids.is_empty() {
        return rep;
    }

    let stride_a = (a_ids.len() / 2000).max(1);
    let stride_b = (b_pts.len() / 4000).max(1);
    let mut vals = Vec::with_capacity(a_ids.len() / stride_a + 1);
    // Stores `(outer_pos, outer_nrm, host_nrm_at_outer)` for true outward-facing covering shell
    // surfaces (`dot(na, bn) > 0.50`), excluding perpendicular ribbon thickness side-walls so
    // reverse host poke-through checks never ray-cast sideways/downward into distant cavities.
    let mut outer_pts: Vec<([f32; 3], [f32; 3], [f32; 3])> = Vec::new();
    let mut sum = 0.0f64;
    let mut buried = 0usize;
    let mut max_pen = 0.0f32;
    let mut max_float = f32::NEG_INFINITY;
    let mut outer_n = 0usize;
    let mut inner_n = 0usize;
    let mut outer_buried = 0usize;
    let mut outer_max_pen = 0.0f32;
    let mut outer_sum = 0.0f64;

    let mut ia = 0usize;
    while ia < a_ids.len() {
        let vi = a_ids[ia];
        let p = posed_pos[vi];
        let na = nrms[vi];
        let mut best_d2 = f32::INFINITY;
        let mut best_k = 0usize;
        let mut kb = 0usize;
        while kb < b_pts.len() {
            let d = math3::sub(p, b_pts[kb].0);
            let d2 = math3::dot(d, d);
            if d2 < best_d2 {
                best_d2 = d2;
                best_k = kb;
            }
            kb += stride_b;
        }
        if best_d2.is_finite() {
            let (bp, bn) = b_pts[best_k];
            let sc_mm = math3::dot(math3::sub(p, bp), bn) * 1000.0;
            vals.push(sc_mm);
            sum += sc_mm as f64;
            if sc_mm < -0.2 {
                buried += 1;
                max_pen = max_pen.max(-sc_mm);
            }
            max_float = max_float.max(sc_mm);
            // Outer-surface vs. intentional watertight inner back-face classification.
            let align = math3::dot(na, bn);
            if align > 0.20 {
                outer_n += 1;
                outer_sum += sc_mm as f64;
                if sc_mm < -0.2 {
                    outer_buried += 1;
                    outer_max_pen = outer_max_pen.max(-sc_mm);
                }
                if align > 0.38 {
                    outer_pts.push((p, na, bn));
                }
            } else {
                inner_n += 1;
            }
        }
        ia += stride_a;
    }

    if vals.is_empty() {
        return rep;
    }
    vals.sort_by(|a, b| a.total_cmp(b));
    rep.sample_count = vals.len();
    rep.buried_pct = (buried as f32 / vals.len() as f32) * 100.0;
    rep.max_penetration_mm = max_pen;
    rep.mean_signed_clear_mm = (sum / vals.len() as f64) as f32;
    rep.p95_float_mm = percentile(&vals, 0.95);
    rep.max_float_mm = if max_float.is_finite() { max_float } else { 0.0 };
    rep.outer_sample_count = outer_n;
    rep.inner_lining_count = inner_n;
    if outer_n > 0 {
        rep.outer_buried_pct = (outer_buried as f32 / outer_n as f32) * 100.0;
        rep.outer_max_penetration_mm = outer_max_pen;
        rep.outer_mean_clear_mm = (outer_sum / outer_n as f64) as f32;
    }

    // Reverse host poke-through audit: check whether host vertices (`part_b`) immediately beneath
    // `part_a`'s outer shell protrude OUTSIDE `part_a` (`dot(p_b - p_a, n_a) > 0.4 mm`).
    if !outer_pts.is_empty() {
        let mut a_min = [f32::INFINITY; 3];
        let mut a_max = [f32::NEG_INFINITY; 3];
        for &(op, _, _) in &outer_pts {
            a_min = math3::vmin(a_min, op);
            a_max = math3::vmax(a_max, op);
        }
        let pad = 0.014f32;
        let stride_o = (outer_pts.len() / 600).max(1);
        let mut covered_host = 0usize;
        let mut poked_host = 0usize;
        let mut max_poke = 0.0f32;
        let mut kb = 0usize;
        while kb < b_pts.len() {
            let (bp, bn) = b_pts[kb];
            kb += stride_b;
            if bp[0] < a_min[0] - pad || bp[0] > a_max[0] + pad
                || bp[1] < a_min[1] - pad || bp[1] > a_max[1] + pad
                || bp[2] < a_min[2] - pad || bp[2] > a_max[2] + pad
            {
                continue;
            }
            let mut best_d2 = f32::INFINITY;
            let mut best_o = 0usize;
            let mut ko = 0usize;
            while ko < outer_pts.len() {
                let d = math3::sub(bp, outer_pts[ko].0);
                let d2 = math3::dot(d, d);
                if d2 < best_d2 {
                    best_d2 = d2;
                    best_o = ko;
                }
                ko += stride_o;
            }
            if best_d2 <= 0.014 * 0.014 {
                let (op, on, host_n) = outer_pts[best_o];
                // Require host vertex `bp` to align with both the covering shell's outward normal
                // `on` AND the host surface normal `host_n` directly beneath `op`, preventing
                // opposite/downward-facing internal cavities (e.g. `face.eye_socket` 10-12 mm below
                // a furrowed brow) from falsely registering as poking through `part_a`.
                if math3::dot(bn, on) > 0.35 && math3::dot(bn, host_n) > 0.25 {
                    let delta = math3::sub(bp, op);
                    // Project along both the host outward normal `bn` AND the covering shell's
                    // outward normal `on`: a host vertex genuinely pokes THROUGH `part_a` only
                    // when it sits on the positive side of BOTH (`dn > 0.4 mm` AND `dn_o > 0.2 mm`),
                    // preventing recessed eye-socket/crease skin vertices sitting millimeters
                    // behind a brow card from falsely triggering a poke alert.
                    let dn = math3::dot(delta, bn);
                    let dn_o = math3::dot(delta, on);
                    let tangent_sq = (best_d2 - dn * dn).max(0.0);
                    if tangent_sq <= 0.0045 * 0.0045 && dn.abs() <= 0.014 {
                        covered_host += 1;
                        let poke_mm = dn * 1000.0;
                        if poke_mm > 0.4 && dn_o > 0.0002 {
                            poked_host += 1;
                            max_poke = max_poke.max(poke_mm);
                        }
                    }
                }
            }
        }
        if covered_host > 0 {
            rep.host_poking_out_pct = (poked_host as f32 / covered_host as f32) * 100.0;
            rep.host_max_poke_mm = max_poke;
        }
    }
    rep
}

/// Runs the standard human multi-part seam matrix (hair/brows/beard/cloth over skin).
pub fn audit_character_seams(asset: &AssetIR, posed_pos: &[[f32; 3]]) -> Vec<SeamPairReport> {
    let is_skin = |sn: &str, mn: &str| {
        (sn.contains("body") || sn.contains("head") || sn.contains("skin") || mn.contains("skin") || mn.contains("clay_neutral"))
            && !sn.contains("hair")
            && !sn.contains("beard")
            && !sn.contains("brow")
            && !sn.contains("eye")
            && !sn.contains("oral")
            && !sn.contains("cloth")
            && !sn.contains("loincloth")
            && !mn.contains("hair")
            && !mn.contains("beard")
    };
    type PartMatcher = fn(&str, &str) -> bool;
    let pairs: [(&str, PartMatcher); 4] = [
        ("hair_over_skin", |sn, mn| (sn.contains("hair") || mn.contains("hair")) && !sn.contains("brow") && !sn.contains("beard")),
        ("brows_over_skin", |sn, _| sn.contains("brow")),
        ("beard_over_skin", |sn, mn| sn.contains("beard") || sn.contains("mustache") || mn.contains("beard")),
        ("cloth_over_skin", |sn, mn| sn.contains("cloth") || sn.contains("loincloth") || mn.contains("linen") || mn.contains("cloth")),
    ];
    let mut out = Vec::new();
    for (name, pred) in pairs {
        let r = audit_part_pair(asset, posed_pos, name, pred, is_skin, None);
        if r.sample_count > 0 {
            out.push(r);
        }
    }
    out
}

/// Default `PassKind::SeamAudit` entry point: runs character seam pairs (or generic pairwise
/// submesh seam audits on multi-part non-human assets) and renders a deterministic region-coded
/// clay diagnostic [`Canvas`].
pub fn run(asset: &AssetIR, size: u32) -> SightPassOutput {
    let sz = size.clamp(128, 2048);
    let pos = &asset.geometry.positions;
    let mut reports = audit_character_seams(asset, pos);
    if reports.is_empty() && asset.geometry.submeshes.len() >= 2 {
        let n = asset.geometry.submeshes.len().min(4);
        for i in 0..n {
            for j in (i + 1)..n {
                let na = asset.geometry.submeshes[i].name.to_ascii_lowercase();
                let nb = asset.geometry.submeshes[j].name.to_ascii_lowercase();
                if na.is_empty() || nb.is_empty() || na == nb { continue; }
                let pair_label = format!("{na}_over_{nb}");
                let r = audit_part_pair(
                    asset,
                    pos,
                    &pair_label,
                    |sn, _| sn == na,
                    |sn, _| sn == nb,
                    None,
                );
                if r.sample_count > 0 {
                    reports.push(r);
                }
            }
        }
    }

    let (_, _, center, radius) = bounds_of_positions(pos);
    let cam = Camera::from_orbit(center, radius, 30.0, 16.0, 35.0);
    let header_h = 22u32;
    let view_h = sz.saturating_sub(header_h).max(64);
    let mut view = Canvas::new(sz, view_h, [16, 18, 24, 255]);
    let light = math3::normalize([0.38, 0.72, 0.58]);
    let tris = asset.geometry.indices.as_chunks::<3>().0;
    let mut tri_sm = vec![0usize; tris.len()];
    for (si, sm) in asset.geometry.submeshes.iter().enumerate() {
        let s = ((sm.first_index as usize) / 3).min(tris.len());
        let e = (((sm.first_index as usize) + (sm.index_count as usize)) / 3).min(tris.len());
        for slot in &mut tri_sm[s..e] { *slot = si; }
    }
    for (ti, &t) in tris.iter().enumerate() {
        let (a, b, c) = (t[0] as usize, t[1] as usize, t[2] as usize);
        if a < pos.len() && b < pos.len() && c < pos.len() {
            let base: Rgba8 = if asset.geometry.submeshes.len() > 1 {
                region_palette(tri_sm[ti])
            } else {
                [188, 184, 178, 255]
            };
            view.draw_triangle_lit(&cam, [pos[a], pos[b], pos[c]], base, light);
        }
    }

    let mut worst_pen = 0.0f32;
    let mut worst_float = 0.0f32;
    for r in &reports {
        worst_pen = worst_pen.max(r.outer_max_penetration_mm.max(r.max_penetration_mm));
        worst_float = worst_float.max(r.p95_float_mm);
    }

    let mut canvas = Canvas::new(sz, sz, [12, 14, 20, 255]);
    canvas.blit(0, header_h, &view);
    canvas.draw_line_2d(0, header_h as i32 - 1, sz as i32 - 1, header_h as i32 - 1, [72, 82, 102, 255]);
    canvas.draw_text(6, 7, "SEAM AUDIT", [240, 245, 252, 255], 1);
    let stats = format!("P:{} PEN:{:.1} FLT:{:.1}", reports.len(), worst_pen, worst_float);
    canvas.draw_text((sz as i32 - (stats.chars().count() as i32) * 6 - 6).max(6), 7, &stats, [130, 224, 245, 255], 1);

    let metrics = Json::obj([
        ("pass", Json::from("seam_audit")),
        ("pair_count", Json::from(reports.len())),
        ("worst_penetration_mm", Json::from(round2(worst_pen))),
        ("worst_p95_float_mm", Json::from(round2(worst_float))),
        ("pairs", Json::arr(reports.iter().map(SeamPairReport::to_json))),
    ]);
    SightPassOutput::from_canvas("seam_audit", &canvas, metrics)
}

fn compute_normals(pos: &[[f32; 3]], tris: &[[u32; 3]]) -> Vec<[f32; 3]> {
    let mut acc = vec![[0.0f32; 3]; pos.len()];
    for &t in tris {
        let (a, b, c) = (t[0] as usize, t[1] as usize, t[2] as usize);
        if a < pos.len() && b < pos.len() && c < pos.len() {
            let n = math3::cross(math3::sub(pos[b], pos[a]), math3::sub(pos[c], pos[a]));
            acc[a] = math3::add(acc[a], n);
            acc[b] = math3::add(acc[b], n);
            acc[c] = math3::add(acc[c], n);
        }
    }
    acc.into_iter().map(math3::normalize).collect()
}

fn percentile(sorted: &[f32], q: f32) -> f32 {
    if sorted.is_empty() {
        return 0.0;
    }
    let idx = dmath::round((sorted.len() - 1) as f32 * q.clamp(0.0, 1.0)) as usize;
    sorted[idx.min(sorted.len() - 1)]
}

#[inline]
fn round2(v: f32) -> f64 {
    if !v.is_finite() {
        return 0.0;
    }
    (dmath::round(v * 100.0) / 100.0) as f64
}

#[cfg(test)]
mod tests {
    use super::*;
    use specula_asset_ir::{GeometryIR, SubmeshIR};

    fn make_quad(pos: &mut Vec<[f32; 3]>, idx: &mut Vec<u32>, pts: [[f32; 3]; 4]) {
        let b = pos.len() as u32;
        pos.extend_from_slice(&pts);
        idx.extend_from_slice(&[b, b + 1, b + 2, b, b + 2, b + 3]);
    }

    #[test]
    fn host_poke_catches_real_protrusion_and_ignores_distant_eye_socket_cavity() {
        let (mut pos, mut idx) = (Vec::new(), Vec::new());
        // Host skin: anterior brow patch (+Z normal) + recessed downward-facing eye-socket ceiling
        // 10 mm below the brow (`y = -0.010`, normal `-Y`).
        let skin_start = idx.len() as u32;
        make_quad(
            &mut pos,
            &mut idx,
            [[-0.01, -0.002, 0.0025], [0.01, -0.002, 0.0025], [0.01, 0.004, 0.0025], [-0.01, 0.004, 0.0025]],
        );
        make_quad(
            &mut pos,
            &mut idx,
            [[-0.01, -0.010, -0.005], [0.01, -0.010, -0.005], [0.01, -0.010, 0.002], [-0.01, -0.010, 0.002]],
        );
        let skin_count = idx.len() as u32 - skin_start;

        // Brow strip: front face at `z = 0.001` (so skin at `z = 0.0025` genuinely pokes +1.5 mm!)
        // plus a downward-facing bottom rim (`on = -Y`).
        let brow_start = idx.len() as u32;
        make_quad(
            &mut pos,
            &mut idx,
            [[-0.01, -0.002, 0.001], [0.01, -0.002, 0.001], [0.01, 0.004, 0.001], [-0.01, 0.004, 0.001]],
        );
        make_quad(
            &mut pos,
            &mut idx,
            [[-0.01, -0.002, -0.001], [0.01, -0.002, -0.001], [0.01, -0.002, 0.001], [-0.01, -0.002, 0.001]],
        );
        let brow_count = idx.len() as u32 - brow_start;

        let mut asset = AssetIR::new("seam_poke_test");
        asset.geometry = GeometryIR {
            positions: pos.clone(),
            indices: idx,
            submeshes: vec![
                SubmeshIR { name: "skin_body".into(), material_index: 0, first_index: skin_start, index_count: skin_count, zone_bit: None },
                SubmeshIR { name: "brows".into(), material_index: 1, first_index: brow_start, index_count: brow_count, zone_bit: None },
            ],
            ..GeometryIR::default()
        };

        // 1. Real +1.5 mm anterior skin poke is detected cleanly!
        let r_poke = audit_part_pair(&asset, &pos, "brows_over_skin", |s, _| s == "brows", |s, _| s == "skin_body", None);
        assert!(r_poke.host_poking_out_pct >= 50.0, "expected real poke caught, got {:?}", r_poke);
        assert!(r_poke.host_max_poke_mm >= 1.4 && r_poke.host_max_poke_mm <= 1.6, "max poke {}", r_poke.host_max_poke_mm);

        // 2. When skin sits cleanly behind the brow (`z = 0.0`), the downward-facing socket ceiling
        //    10 mm below must NOT falsely trigger a brow poke!
        for p in &mut pos[0..4] {
            p[2] = 0.0;
        }
        let r_clean = audit_part_pair(&asset, &pos, "brows_over_skin", |s, _| s == "brows", |s, _| s == "skin_body", None);
        assert_eq!(r_clean.host_poking_out_pct, 0.0, "socket cavity falsely triggered brow poke: {:?}", r_clean);
    }
}
