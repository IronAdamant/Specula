//! 5-Angle Orthographic Blueprint & Full Deformation Envelope Matrix (`envelope_audit`).
//!
//! 1. `render_five_angle_blueprint`: renders an artist-standard 5-angle orthographic clay sheet
//!    (`Front`, `Left Profile`, `Right Profile`, `3/4 Cheekbone Ogee`, `Overhead + Submental`)
//!    aligned on shared horizontal millimeter datum lines on a pure-CPU [`Canvas`].
//! 2. `audit_deformation_envelope`: evaluates [`audit_facial_elasticity`] across any slice of named
//!    `(pose_name, posed_positions, target_max_strain_pct, target_min_area_ratio)` rows into a
//!    complete pass/fail [`EnvelopeAuditReport`]. Strictly deterministic (`dmath`, zero `unsafe`).

use specula_asset_ir::AssetIR;
use specula_core::{dmath, Json};
use specula_model::math3;

use crate::geom::bounds_of_positions;
use crate::passes::elastic_audit::audit_facial_elasticity;
use crate::passes::semantic_optical::classify_semantic_submesh;
use crate::raster::{Camera, Canvas, Rgba8};

const BG: Rgba8 = [16, 19, 25, 255];
const BAR_BG: Rgba8 = [12, 14, 20, 255];
const GRID_LINE: Rgba8 = [34, 42, 56, 150];
const DIVIDER: Rgba8 = [72, 82, 100, 255];
const BADGE_BG: Rgba8 = [10, 12, 18, 220];
const BADGE_FG: Rgba8 = [240, 245, 252, 255];
const LIGHT_KEY: [f32; 3] = [0.34, 0.72, 0.60];
const LIGHT_RIM: [f32; 3] = [-0.72, 0.25, -0.64];

/// Recommended Phase 6E facial envelope target thresholds `(pose_name, max_strain_pct, min_area_ratio)`.
pub const DEFAULT_FACIAL_ENVELOPE_TARGETS: [(&str, f32, f32); 10] = [
    ("neutral", 5.0, 0.95),
    ("blink", 45.0, 0.50),
    ("squint", 45.0, 0.50),
    ("duchenne_smile", 50.0, 0.45),
    ("shouting_rage", 55.0, 0.42),
    ("surprise", 50.0, 0.45),
    ("sneer_left", 48.0, 0.46),
    ("frown", 45.0, 0.50),
    ("pucker", 50.0, 0.45),
    ("jaw_wide", 55.0, 0.42),
];

/// Configuration for [`render_five_angle_blueprint`].
#[derive(Clone, Debug)]
pub struct BlueprintOptions {
    pub tile_size: u32,
    pub focus_box: Option<([f32; 3], [f32; 3])>,
    pub title: String,
    pub hide_hair_cards: bool,
}

impl Default for BlueprintOptions {
    fn default() -> Self {
        Self {
            tile_size: 256,
            focus_box: None,
            title: "5-ANGLE ORTHOGRAPHIC CLAY BLUEPRINT".to_owned(),
            hide_hair_cards: false,
        }
    }
}

/// One pose entry passed to [`audit_deformation_envelope`].
#[derive(Clone, Copy, Debug)]
pub struct EnvelopePoseRow<'a> {
    pub pose_name: &'a str,
    pub posed_positions: &'a [[f32; 3]],
    pub target_max_strain_pct: f32,
    pub target_min_area_ratio: f32,
}

impl<'a> EnvelopePoseRow<'a> {
    pub const fn new(
        pose_name: &'a str,
        posed_positions: &'a [[f32; 3]],
        target_max_strain_pct: f32,
        target_min_area_ratio: f32,
    ) -> Self {
        Self { pose_name, posed_positions, target_max_strain_pct, target_min_area_ratio }
    }
}

/// Evaluated elastic deformation result for one row in [`EnvelopeAuditReport`].
#[derive(Clone, Debug, Default, PartialEq)]
pub struct EnvelopeRowResult {
    pub pose_name: String,
    pub target_max_strain_pct: f32,
    pub target_min_area_ratio: f32,
    pub max_edge_strain_pct: f32,
    pub p95_edge_strain_pct: f32,
    pub min_tri_area_ratio: f32,
    pub dental_arch_clip_mm: f32,
    pub commissure_over_cheek_strain_ratio: f32,
    pub worst_loop_id: String,
    pub passed: bool,
}

impl EnvelopeRowResult {
    pub fn to_json(&self) -> Json {
        Json::obj([
            ("pose_name", Json::from(self.pose_name.as_str())),
            ("target_max_strain_pct", Json::from(rn(self.target_max_strain_pct, 100.0))),
            ("target_min_area_ratio", Json::from(rn(self.target_min_area_ratio, 1000.0))),
            ("max_edge_strain_pct", Json::from(rn(self.max_edge_strain_pct, 100.0))),
            ("p95_edge_strain_pct", Json::from(rn(self.p95_edge_strain_pct, 100.0))),
            ("min_tri_area_ratio", Json::from(rn(self.min_tri_area_ratio, 1000.0))),
            ("dental_arch_clip_mm", Json::from(rn(self.dental_arch_clip_mm, 100.0))),
            ("commissure_over_cheek_strain_ratio", Json::from(rn(self.commissure_over_cheek_strain_ratio, 100.0))),
            ("worst_loop_id", Json::from(self.worst_loop_id.as_str())),
            ("passed", Json::from(self.passed)),
        ])
    }
}

/// Full pass/fail deformation envelope matrix across all audited poses.
#[derive(Clone, Debug, Default, PartialEq)]
pub struct EnvelopeAuditReport {
    pub rows: Vec<EnvelopeRowResult>,
    pub worst_pose: String,
    pub worst_strain_pct: f32,
    pub passed_count: usize,
    pub total_count: usize,
    pub all_passed: bool,
}

impl EnvelopeAuditReport {
    pub fn to_json(&self) -> Json {
        Json::obj([
            ("rows", Json::arr(self.rows.iter().map(EnvelopeRowResult::to_json))),
            ("worst_pose", Json::from(self.worst_pose.as_str())),
            ("worst_strain_pct", Json::from(rn(self.worst_strain_pct, 100.0))),
            ("passed_count", Json::from(self.passed_count)),
            ("total_count", Json::from(self.total_count)),
            ("all_passed", Json::from(self.all_passed)),
        ])
    }
}

/// Renders the 5-angle orthographic clay blueprint (`Front`, `Left Profile`, `Right Profile`,
/// `3/4 Cheekbone Ogee`, and stacked `Overhead + Submental`) on a deterministic [`Canvas`].
pub fn render_five_angle_blueprint(
    asset: &AssetIR,
    posed_pos: &[[f32; 3]],
    opts: &BlueprintOptions,
) -> Canvas {
    let ts = opts.tile_size.clamp(96, 768);
    let header_h = 22u32;
    let out_w = ts.saturating_mul(5);
    let out_h = header_h.saturating_add(ts);
    let tris = asset.geometry.indices.as_chunks::<3>().0;
    let skip = if opts.hide_hair_cards { hair_tri_mask(asset, tris.len()) } else { vec![false; tris.len()] };
    let v_nrms = compute_smooth_normals(posed_pos, tris, &skip);

    let (center, half_h, dist) = match opts.focus_box {
        Some((lo, hi)) => {
            let c = math3::scale(math3::add(lo, hi), 0.5);
            let ext = math3::sub(hi, lo);
            let hh = (ext[1].max(ext[0]).max(ext[2]) * 0.58).max(0.03);
            (c, hh, (hh * 8.0).max(1.2))
        }
        None => {
            let (lo, hi, c, r) = bounds_of_positions(posed_pos);
            let ext = math3::sub(hi, lo);
            let hh = (ext[1] * 0.56).max(r * 0.62).max(0.03);
            (c, hh, (r * 6.0).max(1.2))
        }
    };

    let mut sheet = Canvas::new(out_w, out_h, BAR_BG);
    let title = if opts.title.trim().is_empty() { "5-ANGLE ORTHOGRAPHIC CLAY BLUEPRINT" } else { opts.title.as_str() };
    sheet.draw_text(8, 7, title, BADGE_FG, 1);
    sheet.draw_line_2d(0, header_h as i32 - 1, out_w as i32 - 1, header_h as i32 - 1, DIVIDER);

    let standing: [(&str, f32, f32); 4] = [
        ("01 FRONT", 0.0, 0.0),
        ("02 LEFT PROFILE", 90.0, 0.0),
        ("03 RIGHT PROFILE", -90.0, 0.0),
        ("04 3/4 OGEE", 38.0, 6.0),
    ];
    for (idx, &(label, az, el)) in standing.iter().enumerate() {
        let cam = Camera::from_orbit_ortho(center, half_h, dist, az, el);
        let mut tile = Canvas::new(ts, ts, BG);
        draw_blueprint_grid(&mut tile, 6);
        raster_clay_mesh(&mut tile, &cam, posed_pos, &v_nrms, tris, &skip);
        tile.draw_label_badge(6, 6, label, BADGE_FG, BADGE_BG);
        sheet.blit((idx as u32) * ts, header_h, &tile);
    }

    // Tile 5: stacked Overhead (top half) + Submental jaw-to-neck (bottom half).
    let half_tile = (ts / 2).max(48);
    let bot_h = ts.saturating_sub(half_tile).max(48);
    let cam_over = Camera::from_orbit_ortho(center, half_h * 0.92, dist, 0.0, 82.0);
    let cam_sub = Camera::from_orbit_ortho(center, half_h * 0.92, dist, 0.0, -72.0);
    let mut t_over = Canvas::new(ts, half_tile, BG);
    draw_blueprint_grid(&mut t_over, 3);
    raster_clay_mesh(&mut t_over, &cam_over, posed_pos, &v_nrms, tris, &skip);
    t_over.draw_label_badge(6, 5, "05A OVERHEAD", BADGE_FG, BADGE_BG);

    let mut t_sub = Canvas::new(ts, bot_h, BG);
    draw_blueprint_grid(&mut t_sub, 3);
    raster_clay_mesh(&mut t_sub, &cam_sub, posed_pos, &v_nrms, tris, &skip);
    t_sub.draw_label_badge(6, 5, "05B SUBMENTAL", BADGE_FG, BADGE_BG);

    let x5 = 4 * ts;
    sheet.blit(x5, header_h, &t_over);
    sheet.blit(x5, header_h + half_tile, &t_sub);
    sheet.draw_line_2d(x5 as i32, (header_h + half_tile) as i32, out_w as i32 - 1, (header_h + half_tile) as i32, DIVIDER);

    for c in 1..5 {
        let x = (c * ts) as i32;
        sheet.draw_line_2d(x, header_h as i32, x, out_h as i32 - 1, DIVIDER);
    }
    sheet
}

/// Evaluates [`audit_facial_elasticity`] across every pose row and summarizes worst-case strain & pass/fail.
pub fn audit_deformation_envelope(
    asset: &AssetIR,
    rest_pos: &[[f32; 3]],
    poses: &[EnvelopePoseRow<'_>],
) -> EnvelopeAuditReport {
    let mut rows = Vec::with_capacity(poses.len());
    let (mut worst_pose, mut worst_strain) = (String::new(), -1.0f32);
    let mut passed_count = 0usize;

    for row in poses {
        let rep = audit_facial_elasticity(asset, rest_pos, row.posed_positions);
        let passed = rep.max_edge_strain_pct <= row.target_max_strain_pct
            && rep.min_tri_area_ratio >= row.target_min_area_ratio
            && rep.dental_arch_clip_mm <= 0.5;
        if passed { passed_count += 1; }
        let worst_loop = rep.top_hotspots.first().map_or_else(String::new, |h| h.loop_id.clone());
        if rep.max_edge_strain_pct > worst_strain {
            worst_strain = rep.max_edge_strain_pct;
            worst_pose = row.pose_name.to_owned();
        }
        rows.push(EnvelopeRowResult {
            pose_name: row.pose_name.to_owned(),
            target_max_strain_pct: row.target_max_strain_pct,
            target_min_area_ratio: row.target_min_area_ratio,
            max_edge_strain_pct: rep.max_edge_strain_pct,
            p95_edge_strain_pct: rep.p95_edge_strain_pct,
            min_tri_area_ratio: rep.min_tri_area_ratio,
            dental_arch_clip_mm: rep.dental_arch_clip_mm,
            commissure_over_cheek_strain_ratio: rep.commissure_over_cheek_strain_ratio,
            worst_loop_id: worst_loop,
            passed,
        });
    }

    let total_count = rows.len();
    EnvelopeAuditReport {
        rows,
        worst_pose,
        worst_strain_pct: if worst_strain < 0.0 { 0.0 } else { worst_strain },
        passed_count,
        total_count,
        all_passed: passed_count == total_count,
    }
}

fn draw_blueprint_grid(tile: &mut Canvas, divisions: u32) {
    let (w, h) = (tile.width as i32, tile.height as i32);
    for k in 1..divisions {
        let y = ((tile.height * k) / divisions) as i32;
        tile.draw_line_2d(0, y, w - 1, y, GRID_LINE);
    }
    tile.draw_line_2d(w / 2, 0, w / 2, h - 1, GRID_LINE);
}

fn compute_smooth_normals(pos: &[[f32; 3]], tris: &[[u32; 3]], skip: &[bool]) -> Vec<[f32; 3]> {
    let mut acc = vec![[0.0f64; 3]; pos.len()];
    for (ti, &t) in tris.iter().enumerate() {
        if skip[ti] { continue; }
        let (a, b, c) = (t[0] as usize, t[1] as usize, t[2] as usize);
        if a >= pos.len() || b >= pos.len() || c >= pos.len() { continue; }
        let n = math3::tri_normal(pos[a], pos[b], pos[c]);
        for i in [a, b, c] { for k in 0..3 { acc[i][k] += f64::from(n[k]); } }
    }
    acc.into_iter().map(|v| {
        let l = (v[0] * v[0] + v[1] * v[1] + v[2] * v[2]).sqrt();
        if l > 1e-16 { [(v[0] / l) as f32, (v[1] / l) as f32, (v[2] / l) as f32] } else { [0.0, 1.0, 0.0] }
    }).collect()
}

fn raster_clay_mesh(
    tile: &mut Canvas,
    cam: &Camera,
    pos: &[[f32; 3]],
    nrms: &[[f32; 3]],
    tris: &[[u32; 3]],
    skip: &[bool],
) {
    let (w, h) = (tile.width, tile.height);
    let lk = math3::normalize(LIGHT_KEY);
    let lr = math3::normalize(LIGHT_RIM);
    for (ti, &t) in tris.iter().enumerate() {
        if skip[ti] { continue; }
        let (ia, ib, ic) = (t[0] as usize, t[1] as usize, t[2] as usize);
        if ia >= pos.len() || ib >= pos.len() || ic >= pos.len() { continue; }
        let (Some(p0), Some(p1), Some(p2)) = (cam.project(pos[ia], w, h), cam.project(pos[ib], w, h), cam.project(pos[ic], w, h)) else { continue };
        let area = edge_fn(p0.x, p0.y, p1.x, p1.y, p2.x, p2.y);
        if area.abs() < 1e-5 || !area.is_finite() { continue; }
        let (a, b, c, na, nb, nc, inv_a) = if area > 0.0 {
            (p0, p1, p2, nrms[ia], nrms[ib], nrms[ic], 1.0 / area)
        } else {
            (p0, p2, p1, nrms[ia], nrms[ic], nrms[ib], -1.0 / area)
        };
        let min_x = dmath::floor(a.x.min(b.x).min(c.x)).max(0.0) as i32;
        let max_x = dmath::ceil(a.x.max(b.x).max(c.x)).min((w as i32 - 1) as f32) as i32;
        let min_y = dmath::floor(a.y.min(b.y).min(c.y)).max(0.0) as i32;
        let max_y = dmath::ceil(a.y.max(b.y).max(c.y)).min((h as i32 - 1) as f32) as i32;
        for py in min_y..=max_y {
            let (fy, row) = (py as f32 + 0.5, py as usize * w as usize);
            for px in min_x..=max_x {
                let fx = px as f32 + 0.5;
                let w0 = edge_fn(b.x, b.y, c.x, c.y, fx, fy);
                if w0 < 0.0 { continue; }
                let w1 = edge_fn(c.x, c.y, a.x, a.y, fx, fy);
                if w1 < 0.0 { continue; }
                let w2 = edge_fn(a.x, a.y, b.x, b.y, fx, fy);
                if w2 < 0.0 { continue; }
                let (l0, l1, l2) = (w0 * inv_a, w1 * inv_a, w2 * inv_a);
                let z = l0 * a.depth + l1 * b.depth + l2 * c.depth;
                let idx = row + px as usize;
                if z >= tile.depth[idx] { continue; }
                tile.depth[idx] = z;
                let n = math3::normalize([
                    l0 * na[0] + l1 * nb[0] + l2 * nc[0],
                    l0 * na[1] + l1 * nb[1] + l2 * nc[1],
                    l0 * na[2] + l1 * nb[2] + l2 * nc[2],
                ]);
                let key = math3::dot(n, lk).abs();
                let rim = math3::dot(n, lr).max(0.0);
                let hemi = 0.24 + 0.14 * (n[1] * 0.5 + 0.5);
                let r = ((hemi + 0.62 * key + 0.16 * rim) * 204.0).clamp(0.0, 255.0);
                let g = ((hemi + 0.61 * key + 0.20 * rim) * 198.0).clamp(0.0, 255.0);
                let bl = ((hemi + 0.58 * key + 0.28 * rim) * 192.0).clamp(0.0, 255.0);
                tile.put_pixel(px, py, [dmath::round(r) as u8, dmath::round(g) as u8, dmath::round(bl) as u8, 255]);
            }
        }
    }
}

fn hair_tri_mask(asset: &AssetIR, tri_count: usize) -> Vec<bool> {
    let mut mask = vec![false; tri_count];
    for sm in &asset.geometry.submeshes {
        let mat = asset.materials.get(sm.material_index).map_or("", |m| m.name.as_str());
        if classify_semantic_submesh(&sm.name, mat).is_alpha_hair() {
            let s = ((sm.first_index as usize) / 3).min(tri_count);
            let e = (((sm.first_index as usize) + (sm.index_count as usize)) / 3).min(tri_count);
            for slot in &mut mask[s..e] { *slot = true; }
        }
    }
    mask
}

#[inline] fn edge_fn(ax: f32, ay: f32, bx: f32, by: f32, px: f32, py: f32) -> f32 {
    (px - ax) * (by - ay) - (py - ay) * (bx - ax)
}
#[inline] fn rn(v: f32, s: f32) -> f64 { if !v.is_finite() { 0.0 } else { (dmath::round(v * s) / s) as f64 } }

#[cfg(test)]
mod tests {
    use super::*;
    use specula_asset_ir::{HandleKind, MaterialSlotIR, ProvenanceEntry, ProvenanceTableIR, SubmeshIR};

    fn make_face_mesh() -> (AssetIR, Vec<[f32; 3]>) {
        let mut a = AssetIR::new("envelope_face");
        let (mut pos, mut idx) = (Vec::new(), Vec::new());
        for iy in 0..=2 { for ix in 0..=4 { pos.push([0.02 + ix as f32 * 0.01, 1.56 + iy as f32 * 0.01, 0.08 + (ix as f32 * 0.002)]); } }
        for iy in 0..2u32 { for ix in 0..4u32 { let v = iy * 5 + ix; idx.extend_from_slice(&[v, v + 1, v + 6, v, v + 6, v + 5]); } }
        let ic = idx.len() as u32;
        a.geometry.positions = pos.clone();
        a.geometry.indices = idx;
        a.geometry.submeshes = vec![SubmeshIR { name: "head_skin".into(), material_index: 0, first_index: 0, index_count: ic, zone_bit: None }];
        a.materials = vec![MaterialSlotIR { name: "skin".into(), ..MaterialSlotIR::default() }];
        a.provenance = Some(ProvenanceTableIR {
            entries: vec![ProvenanceEntry {
                handle: HandleKind::DrivenBy("loop::face.mouth_commissure".into()),
                triangle_ranges: vec![(0, ic / 3)], vertex_ranges: vec![],
                triangle_count: (ic / 3) as usize, vertex_count: pos.len(),
            }],
        });
        (a, pos)
    }

    #[test]
    fn five_angle_blueprint_renders_deterministic_5x1_png() {
        let (asset, pos) = make_face_mesh();
        let opts = BlueprintOptions { tile_size: 112, ..BlueprintOptions::default() };
        let c1 = render_five_angle_blueprint(&asset, &pos, &opts);
        let c2 = render_five_angle_blueprint(&asset, &pos, &opts);
        assert_eq!(c1.rgba, c2.rgba);
        let dec = specula_core::png::decode(&c1.to_png()).expect("valid PNG");
        assert_eq!((dec.width, dec.height), (560, 134));
    }

    #[test]
    fn deformation_envelope_passes_clean_poses_and_identifies_worst_failing_pose() {
        let (asset, rest) = make_face_mesh();
        let blink: Vec<[f32; 3]> = rest.iter().map(|&p| [0.02 + (p[0] - 0.02) * 1.15, p[1], 0.08 + (p[2] - 0.08) * 1.15]).collect();
        let smile: Vec<[f32; 3]> = rest.iter().map(|&p| [0.02 + (p[0] - 0.02) * 1.30, p[1], 0.08 + (p[2] - 0.08) * 1.30]).collect();
        let mut shout = rest.clone();
        shout[0][0] -= 0.015; // localized 150% strain tearing

        let ok_rows = [
            EnvelopePoseRow::new("neutral", &rest, 5.0, 0.95),
            EnvelopePoseRow::new("blink", &blink, 45.0, 0.50),
            EnvelopePoseRow::new("duchenne_smile", &smile, 50.0, 0.45),
        ];
        let r_ok = audit_deformation_envelope(&asset, &rest, &ok_rows);
        assert!(r_ok.all_passed && r_ok.passed_count == 3 && r_ok.worst_pose == "duchenne_smile");
        assert!((r_ok.worst_strain_pct - 30.0).abs() < 0.5);

        let bad_rows = [
            EnvelopePoseRow::new("blink", &blink, 45.0, 0.50),
            EnvelopePoseRow::new("shouting_rage", &shout, 55.0, 0.42),
        ];
        let r_bad = audit_deformation_envelope(&asset, &rest, &bad_rows);
        assert!(!r_bad.all_passed && r_bad.passed_count == 1 && r_bad.total_count == 2);
        assert_eq!(r_bad.worst_pose, "shouting_rage");
        assert!(r_bad.worst_strain_pct > 100.0);
        assert_eq!(r_bad.rows[1].worst_loop_id, "loop::face.mouth_commissure");
        assert_eq!(r_bad.to_json().get("all_passed").and_then(Json::as_bool), Some(false));
    }
}
