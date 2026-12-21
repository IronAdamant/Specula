//! Annotated anatomical loop, topological pole & strain/defect wireframe overlay over neutral
//! clay (`loop_overlay`).
//!
//! Reads `HandleKind::DrivenBy("loop::<name>")` provenance entries (falling back gracefully to
//! submesh or spatial bands when absent), shades neutral clay lightly tinted per loop, traces
//! crisp loop-boundary wireframe edges, highlights failing strain/pinch triangles in vivid
//! crimson/orange, reconstructs welded quad-boundary valence (stripping interior triangulation
//! diagonals, matching `topo_flow_audit`) to mark genuine topological quad poles (`!= 4`,
//! highlighting high-valence `>= 6` poles distinctly in magenta vs 3/5-poles in yellow), and
//! adds a header + swatch footer. Strictly deterministic (`specula_core::dmath`,
//! `BTreeMap`/`BTreeSet` only, zero `unsafe`).

use std::collections::{BTreeMap, BTreeSet};

use specula_asset_ir::{AssetIR, HandleKind};
use specula_core::{dmath, Json};
use specula_model::math3;

use crate::geom::bounds_of_positions;
use crate::passes::quad_topology::{build_tri_submesh_ids, detect_quad_diagonals, weld_positions};
use crate::passes::semantic_optical::classify_semantic_submesh;
use crate::raster::{region_palette, Camera, Canvas, Rgba8};

const BG: Rgba8 = [18, 20, 26, 255];
const BAR_BG: Rgba8 = [13, 15, 21, 255];
const DIVIDER: Rgba8 = [64, 72, 88, 255];
const CLAY_BASE: [u8; 3] = [196, 192, 186];
const HOTSPOT_FILL: Rgba8 = [250, 56, 26, 255];
const HOTSPOT_EDGE: Rgba8 = [255, 205, 55, 255];
const LOOP_EDGE: Rgba8 = [235, 248, 255, 235];
const SUB_EDGE: Rgba8 = [34, 38, 48, 65];
const POLE_FILL: Rgba8 = [255, 224, 48, 255];
const POLE_HIGH_FILL: Rgba8 = [255, 48, 224, 255];
const POLE_RING: Rgba8 = [18, 12, 24, 255];
const LIGHT_DIR: [f32; 3] = [0.36, 0.72, 0.59];

/// Configuration for [`render_loop_overlay`].
#[derive(Clone, Debug)]
pub struct LoopOverlayOptions {
    pub width: u32,
    pub height: u32,
    pub camera: Camera,
    pub highlight_tris: Vec<usize>,
    pub title: String,
    /// When true, omits hair/beard/brow/lash submeshes so underlying face/body loop topology
    /// and strain hotspots are completely unobstructed.
    pub hide_hair_cards: bool,
}

/// Structured summary of anatomical loops, reconstructed quad poles, and highlighted hotspots.
#[derive(Clone, Debug, Default)]
pub struct LoopOverlaySummary {
    pub loop_counts: BTreeMap<String, usize>,
    pub visible_loop_counts: BTreeMap<String, usize>,
    pub pole_count: usize,
    pub visible_pole_count: usize,
    pub high_valence_pole_count: usize,
    pub visible_high_valence_pole_count: usize,
    pub highlighted_tri_count: usize,
}

impl LoopOverlaySummary {
    pub fn to_json(&self) -> Json {
        let loops: Vec<(&str, Json)> = self.loop_counts.iter().map(|(k, &v)| (k.as_str(), Json::from(v))).collect();
        let vis_loops: Vec<(&str, Json)> = self.visible_loop_counts.iter().map(|(k, &v)| (k.as_str(), Json::from(v))).collect();
        Json::obj([
            ("loop_counts", Json::obj(loops)),
            ("visible_loop_counts", Json::obj(vis_loops)),
            ("pole_count", Json::from(self.pole_count)),
            ("visible_pole_count", Json::from(self.visible_pole_count)),
            ("high_valence_pole_count", Json::from(self.high_valence_pole_count)),
            ("visible_high_valence_pole_count", Json::from(self.visible_high_valence_pole_count)),
            ("highlighted_tri_count", Json::from(self.highlighted_tri_count)),
        ])
    }
}

/// Renders an annotated neutral-clay overlay showing anatomical loop regions, crisp loop
/// boundaries, highlighted strain/defect triangles, and genuine interior quad poles (`!= 4`,
/// with high-valence `>= 6` poles highlighted in magenta).
pub fn render_loop_overlay(
    asset: &AssetIR,
    posed_pos: &[[f32; 3]],
    opts: &LoopOverlayOptions,
) -> (Canvas, LoopOverlaySummary) {
    let (width, height) = (opts.width.clamp(64, 2048), opts.height.clamp(64, 2048));
    let tris = asset.geometry.indices.as_chunks::<3>().0;
    let skip_tri = if opts.hide_hair_cards { build_hair_tri_mask(asset, tris.len()) } else { vec![false; tris.len()] };
    let (loop_names, tri_loop, loop_counts) = resolve_loop_partition(asset, posed_pos, tris);
    let highlight_set: BTreeSet<usize> = opts
        .highlight_tris
        .iter()
        .copied()
        .filter(|&ti| ti < tris.len() && !skip_tri[ti])
        .collect();
    let highlighted_tri_count = highlight_set.len();

    let nv = posed_pos.len();
    let mut edge_tris: BTreeMap<(u32, u32), Vec<usize>> = BTreeMap::new();
    for (ti, &t) in tris.iter().enumerate() {
        if skip_tri[ti] || (t[0] as usize) >= nv || (t[1] as usize) >= nv || (t[2] as usize) >= nv { continue; }
        for (u, v) in [(t[0], t[1]), (t[1], t[2]), (t[2], t[0])] {
            edge_tris.entry(if u < v { (u, v) } else { (v, u) }).or_default().push(ti);
        }
    }
    let (v2w, quad_diags, poles) = detect_interior_quad_poles(asset, posed_pos, tris, &skip_tri, &loop_names, &tri_loop);
    let high_valence_pole_count = poles.iter().filter(|&&(_, val)| val >= 6).count();

    let header_h = 20u32.min(height / 6);
    let legend_cols = if width >= 480 { 3usize } else { 2usize };
    let legend_h = (((loop_names.len().min(12) + 3).div_ceil(legend_cols) as u32).max(1) * 13 + 10).min(height / 3);
    let view_h = height.saturating_sub(header_h + legend_h).max(32);
    let mut view = Canvas::new(width, view_h, BG);
    let mut tri_id_buf = vec![0u32; (width as usize) * (view_h as usize)];

    for (ti, &t) in tris.iter().enumerate() {
        if skip_tri[ti] { continue; }
        let (a, b, c) = (t[0] as usize, t[1] as usize, t[2] as usize);
        if a >= nv || b >= nv || c >= nv { continue; }
        let col = if highlight_set.contains(&ti) {
            HOTSPOT_FILL
        } else if let Some(li) = tri_loop[ti] {
            tint_clay(region_palette(li))
        } else {
            [CLAY_BASE[0], CLAY_BASE[1], CLAY_BASE[2], 255]
        };
        let tri = [posed_pos[a], posed_pos[b], posed_pos[c]];
        let shaded = shade_tri(tri, col, LIGHT_DIR);
        view.draw_triangle_flat(&opts.camera, tri, shaded, Some((&mut tri_id_buf, (ti + 1) as u32)));
    }

    let mut tri_visible = vec![false; tris.len()];
    for &id in &tri_id_buf {
        if id > 0 {
            let ti = (id - 1) as usize;
            if ti < tris.len() { tri_visible[ti] = true; }
        }
    }
    let mut visible_loop_counts: BTreeMap<String, usize> = BTreeMap::new();
    for (ti, &vis) in tri_visible.iter().enumerate() {
        if vis {
            if let Some(li) = tri_loop[ti] {
                *visible_loop_counts.entry(loop_names[li].clone()).or_insert(0) += 1;
            }
        }
    }

    for (&(u, v), inc) in &edge_tris {
        let touches_hot = inc.iter().any(|ti| highlight_set.contains(ti));
        let is_seam = inc.len() == 1 || inc[1..].iter().any(|&ti| tri_loop[ti] != tri_loop[inc[0]]);
        if !touches_hot && !is_seam {
            if let (Some(wu), Some(wv)) = (v2w[u as usize], v2w[v as usize]) {
                let wk = if wu < wv { (wu, wv) } else { (wv, wu) };
                if quad_diags.contains(&wk) { continue; }
            }
        }
        let (pa, pb) = (posed_pos[u as usize], posed_pos[v as usize]);
        let (col, bias) = if touches_hot { (HOTSPOT_EDGE, 0.0025) } else if is_seam { (LOOP_EDGE, 0.0020) } else { (SUB_EDGE, 0.0012) };
        view.draw_line_3d(&opts.camera, pa, pb, col, true, bias);
    }

    let (mut visible_poles, mut visible_high_poles) = (0usize, 0usize);
    for &(pos, valence) in &poles {
        if let Some(sp) = opts.camera.project(pos, view.width, view.height) {
            let (px, py) = (dmath::round(sp.x) as i32, dmath::round(sp.y) as i32);
            if px >= 1 && py >= 1 && px + 1 < view.width as i32 && py + 1 < view.height as i32
                && sp.depth <= view.depth[py as usize * view.width as usize + px as usize] + 0.004
            {
                let high = valence >= 6;
                draw_pole_marker(&mut view, px, py, high);
                visible_poles += 1;
                if high { visible_high_poles += 1; }
            }
        }
    }

    let mut canvas = Canvas::new(width, height, BAR_BG);
    canvas.blit(0, header_h, &view);
    canvas.draw_line_2d(0, header_h as i32 - 1, width as i32 - 1, header_h as i32 - 1, DIVIDER);
    let footer_y = (header_h + view_h) as i32;
    canvas.draw_line_2d(0, footer_y, width as i32 - 1, footer_y, DIVIDER);

    let legend_counts = if visible_loop_counts.is_empty() { &loop_counts } else { &visible_loop_counts };
    let title = if opts.title.trim().is_empty() { "LOOP OVERLAY" } else { opts.title.as_str() };
    let stats = format!("L:{} P:{} H:{}", legend_counts.len(), visible_poles, highlighted_tri_count);
    let sw = (stats.chars().count() as i32) * 6;
    let max_title_chars = ((width as i32 - sw - 24) / 6).max(6) as usize;
    canvas.draw_text(8, 6, &truncate(title, max_title_chars), [240, 245, 252, 255], 1);
    canvas.draw_text((width as i32 - sw - 8).max(8), 6, &stats, [130, 220, 245, 255], 1);
    draw_legend_footer(&mut canvas, footer_y + 5, width, legend_cols, &loop_names, legend_counts);

    (canvas, LoopOverlaySummary {
        loop_counts,
        visible_loop_counts,
        pole_count: poles.len(),
        visible_pole_count: visible_poles,
        high_valence_pole_count,
        visible_high_valence_pole_count: visible_high_poles,
        highlighted_tri_count,
    })
}

fn build_hair_tri_mask(asset: &AssetIR, tri_count: usize) -> Vec<bool> {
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

fn shade_tri(tri: [[f32; 3]; 3], base: Rgba8, light_dir: [f32; 3]) -> Rgba8 {
    let n = math3::normalize(math3::tri_normal(tri[0], tri[1], tri[2]));
    let l = math3::normalize(light_dir);
    let ndl = math3::dot(n, l).abs();
    let hemi = 0.28 + 0.14 * (n[1] * 0.5 + 0.5);
    let shade = (hemi + 0.62 * ndl).clamp(0.15, 1.0);
    [
        dmath::round(f32::from(base[0]) * shade).clamp(0.0, 255.0) as u8,
        dmath::round(f32::from(base[1]) * shade).clamp(0.0, 255.0) as u8,
        dmath::round(f32::from(base[2]) * shade).clamp(0.0, 255.0) as u8,
        base[3],
    ]
}

/// Extracts `DrivenBy("loop::<name>")` provenance ranges; falls back to submeshes or Y-bands.
fn resolve_loop_partition(
    asset: &AssetIR,
    posed_pos: &[[f32; 3]],
    tris: &[[u32; 3]],
) -> (Vec<String>, Vec<Option<usize>>, BTreeMap<String, usize>) {
    let tc = tris.len();
    let mut entries: Vec<(String, Vec<(u32, u32)>)> = Vec::new();
    if let Some(prov) = &asset.provenance {
        for e in &prov.entries {
            if let HandleKind::DrivenBy(s) = &e.handle {
                if let Some(name) = s.strip_prefix("loop::") {
                    entries.push((name.to_owned(), e.triangle_ranges.clone()));
                }
            }
        }
    }
    entries.sort_by(|a, b| a.0.cmp(&b.0));

    let (mut tri_loop, mut names) = (vec![None; tc], Vec::new());
    if !entries.is_empty() {
        for (li, (name, ranges)) in entries.into_iter().enumerate() {
            names.push(name);
            for (s, e) in ranges {
                for slot in &mut tri_loop[(s as usize).min(tc)..(e as usize).min(tc)] {
                    if slot.is_none() { *slot = Some(li); }
                }
            }
        }
    } else if !asset.geometry.submeshes.is_empty() {
        for (si, sm) in asset.geometry.submeshes.iter().enumerate() {
            names.push(if sm.name.is_empty() { format!("submesh_{si}") } else { sm.name.clone() });
            let a = ((sm.first_index as usize) / 3).min(tc);
            let b = ((sm.first_index as usize + sm.index_count as usize) / 3).min(tc);
            for slot in &mut tri_loop[a..b] { if slot.is_none() { *slot = Some(si); } }
        }
    } else if tc > 0 && !posed_pos.is_empty() {
        let (bmin, bmax, _, _) = bounds_of_positions(posed_pos);
        let span = (bmax[1] - bmin[1]).max(1e-4);
        names.extend(["lower".into(), "mid".into(), "upper".into()]);
        for (ti, &t) in tris.iter().enumerate() {
            let (a, b, c) = (t[0] as usize, t[1] as usize, t[2] as usize);
            if a < posed_pos.len() && b < posed_pos.len() && c < posed_pos.len() {
                let frac = ((posed_pos[a][1] + posed_pos[b][1] + posed_pos[c][1]) / 3.0 - bmin[1]) / span;
                tri_loop[ti] = Some(if frac < 0.333 { 0 } else if frac < 0.667 { 1 } else { 2 });
            }
        }
    }
    let mut counts = BTreeMap::new();
    for &slot in &tri_loop {
        if let Some(li) = slot { *counts.entry(names[li].clone()).or_insert(0) += 1; }
    }
    (names, tri_loop, counts)
}

type QuadPoleInfo = (Vec<Option<usize>>, BTreeSet<(usize, usize)>, Vec<([f32; 3], usize)>);

/// Reconstructs welded quad-boundary valence (stripping interior quad diagonals via the shared
/// `quad_topology` detector) and returns `(vertex_to_weld, quad_diagonals, genuine interior poles)`.
fn detect_interior_quad_poles(
    asset: &AssetIR,
    posed_pos: &[[f32; 3]],
    tris: &[[u32; 3]],
    skip_tri: &[bool],
    loop_names: &[String],
    tri_loop: &[Option<usize>],
) -> QuadPoleInfo {
    let (v2w, wpos) = weld_positions(posed_pos);
    let nw = wpos.len();
    let mut wtris = Vec::with_capacity(tris.len());
    let mut edge_to_wtris: BTreeMap<(usize, usize), Vec<usize>> = BTreeMap::new();
    for (ti, &t) in tris.iter().enumerate() {
        if skip_tri[ti] { continue; }
        let (Some(a), Some(b), Some(c)) = (
            v2w.get(t[0] as usize).copied().flatten(),
            v2w.get(t[1] as usize).copied().flatten(),
            v2w.get(t[2] as usize).copied().flatten(),
        ) else { continue };
        if a == b || b == c || c == a { continue; }
        let rn = math3::tri_normal(wpos[a], wpos[b], wpos[c]);
        let nl = math3::length(rn);
        if nl <= 1e-12 { continue; }
        let wti = wtris.len();
        wtris.push((ti, [a, b, c], math3::scale(rn, 1.0 / nl)));
        for (u, v) in [(a, b), (b, c), (c, a)] {
            edge_to_wtris.entry(if u < v { (u, v) } else { (v, u) }).or_default().push(wti);
        }
    }
    let tri_sub = build_tri_submesh_ids(asset, tris.len());
    let tri_groups: Vec<(u32, Option<&str>)> = (0..tris.len())
        .map(|ti| (tri_sub[ti], tri_loop[ti].and_then(|li| loop_names.get(li).map(String::as_str))))
        .collect();
    let quad_diags = detect_quad_diagonals(&wpos, &wtris, &tri_groups, &edge_to_wtris);
    let (mut deg, mut border) = (vec![0usize; nw], vec![false; nw]);
    for (&(u, v), inc) in &edge_to_wtris {
        if inc.len() == 1 { border[u] = true; border[v] = true; }
        if quad_diags.contains(&(u, v)) { continue; }
        deg[u] += 1;
        deg[v] += 1;
    }
    let poles = (0..nw)
        .filter(|&w| !border[w] && deg[w] > 0 && deg[w] != 4)
        .map(|w| (wpos[w], deg[w]))
        .collect();
    (v2w, quad_diags, poles)
}

fn tint_clay(p: Rgba8) -> Rgba8 {
    let mix = |c: u8, q: u8| ((u16::from(c) * 72 + u16::from(q) * 28) / 100) as u8;
    [mix(CLAY_BASE[0], p[0]), mix(CLAY_BASE[1], p[1]), mix(CLAY_BASE[2], p[2]), 255]
}

fn draw_pole_marker(view: &mut Canvas, cx: i32, cy: i32, high_valence: bool) {
    let (fill, r) = if high_valence { (POLE_HIGH_FILL, 3i32) } else { (POLE_FILL, 2i32) };
    for dy in -r..=r {
        for dx in -r..=r {
            let d = dx.abs() + dy.abs();
            if d == r { view.put_pixel(cx + dx, cy + dy, POLE_RING); }
            else if d < r { view.put_pixel(cx + dx, cy + dy, fill); }
        }
    }
}

fn draw_legend_footer(canvas: &mut Canvas, y0: i32, width: u32, cols: usize, names: &[String], counts: &BTreeMap<String, usize>) {
    let mut order: Vec<usize> = (0..names.len())
        .filter(|&i| counts.get(&names[i]).copied().unwrap_or(0) > 0)
        .collect();
    order.sort_by(|&a, &b| {
        counts.get(&names[b]).copied().unwrap_or(0)
            .cmp(&counts.get(&names[a]).copied().unwrap_or(0))
            .then_with(|| names[a].cmp(&names[b]))
    });
    let max_loops = if cols >= 3 { 12 } else { 6 };
    order.truncate(max_loops);
    let mut items: Vec<(Rgba8, String)> = order.into_iter().map(|i| (region_palette(i), names[i].clone())).collect();
    items.push((POLE_FILL, "POLE(!4)".into()));
    items.push((POLE_HIGH_FILL, "POLE(>=6)".into()));
    items.push((HOTSPOT_FILL, "HOTSPOT".into()));
    let col_w = (width / cols.max(1) as u32).max(56) as i32;
    let max_ch = ((col_w - 20) / 6).max(4) as usize;
    for (slot, (sw, label)) in items.into_iter().enumerate() {
        let (lx, ly) = (8 + (slot % cols) as i32 * col_w, y0 + (slot / cols) as i32 * 13);
        if ly + 9 >= canvas.height as i32 { break; }
        canvas.fill_rect(lx, ly, 9, 8, sw);
        canvas.draw_rect_outline(lx, ly, 9, 8, [220, 226, 236, 255]);
        canvas.draw_text(lx + 13, ly + 1, &truncate(&label, max_ch), [224, 230, 240, 255], 1);
    }
}

fn truncate(s: &str, max_chars: usize) -> String {
    if s.chars().count() <= max_chars { s.to_owned() } else { s.chars().take(max_chars).collect() }
}

#[cfg(test)]
mod tests {
    use super::*;
    use specula_asset_ir::ir::GeometryIR;
    use specula_asset_ir::provenance::{ProvenanceEntry, ProvenanceTableIR};
    use crate::raster::Projection;

    fn front_cam() -> Camera {
        Camera::look_at([0.0, 0.0, 1.5], [0.0; 3], [0.0, 1.0, 0.0], Projection::Ortho { half_height: 0.65, near: 0.01, far: 5.0 })
    }

    fn build_loop_wheel() -> (AssetIR, Vec<[f32; 3]>) {
        let mut g = GeometryIR::default();
        g.positions.push([0.0, 0.0, 0.05]);
        for i in 0..5 {
            let (s, c) = dmath::sin_cos((i as f32 / 5.0) * 2.0 * core::f32::consts::PI);
            g.positions.push([0.45 * c, 0.45 * s, 0.0]);
        }
        for i in 0..5u32 { g.indices.extend_from_slice(&[0, 1 + i, 1 + ((i + 1) % 5)]); }
        let pos = g.positions.clone();
        let mut asset = AssetIR::new("wheel_loop_test");
        asset.geometry = g;
        asset.provenance = Some(ProvenanceTableIR {
            entries: vec![
                ProvenanceEntry { handle: HandleKind::DrivenBy("loop::orbicularis".into()), triangle_ranges: vec![(0, 3)], vertex_ranges: vec![(0, 5)], triangle_count: 3, vertex_count: 5 },
                ProvenanceEntry { handle: HandleKind::DrivenBy("loop::nasolabial".into()), triangle_ranges: vec![(3, 5)], vertex_ranges: vec![(0, 6)], triangle_count: 2, vertex_count: 6 },
            ],
        });
        (asset, pos)
    }

    #[test]
    fn loop_overlay_is_deterministic_counts_loops_poles_and_hotspots() {
        let (asset, pos) = build_loop_wheel();
        let opts = LoopOverlayOptions { width: 192, height: 192, camera: front_cam(), highlight_tris: vec![1], title: "FACIAL LOOPS".into(), hide_hair_cards: false };
        let (c1, s1) = render_loop_overlay(&asset, &pos, &opts);
        let (c2, s2) = render_loop_overlay(&asset, &pos, &opts);
        assert_eq!(c1.rgba, c2.rgba);
        let png = c1.to_png();
        let dec = specula_core::png::decode(&png).expect("valid PNG");
        assert_eq!((dec.width, dec.height), (192, 192));
        assert_eq!(s1.loop_counts.get("orbicularis").copied(), Some(3));
        assert_eq!(s1.loop_counts.get("nasolabial").copied(), Some(2));
        assert_eq!(s1.visible_loop_counts.get("orbicularis").copied(), Some(3));
        assert_eq!(s1.visible_loop_counts.get("nasolabial").copied(), Some(2));
        assert_eq!(s1.pole_count, 1);
        assert_eq!(s1.highlighted_tri_count, 1);
        assert_eq!(s1.to_json(), s2.to_json());
        let hot_px = c1.rgba.as_chunks::<4>().0.iter().filter(|p| p[0] > 180 && p[2] < 60 && p[1] < 95).count();
        assert!(hot_px > 20, "expected vivid crimson hotspot pixels, got {hot_px}");
    }

    #[test]
    fn loop_overlay_falls_back_gracefully_without_loop_provenance() {
        let (mut asset, pos) = build_loop_wheel();
        asset.provenance = None;
        let opts = LoopOverlayOptions { width: 160, height: 160, camera: front_cam(), highlight_tris: vec![], title: String::new(), hide_hair_cards: false };
        let (canvas, summary) = render_loop_overlay(&asset, &pos, &opts);
        assert_eq!(summary.loop_counts.values().sum::<usize>(), 5);
        assert_eq!(summary.visible_loop_counts.values().sum::<usize>(), 5);
        assert!(!canvas.to_png().is_empty());
    }

    #[test]
    fn loop_overlay_visible_legend_excludes_offscreen_and_hidden_hair() {
        use specula_asset_ir::ir::SubmeshIR;
        let (mut asset, mut pos) = build_loop_wheel();
        // Add a large off-screen loop at x = 8.0 (outside front_cam frustum) with 12 triangles.
        let off_base = pos.len() as u32;
        pos.push([8.0, 0.0, 0.0]);
        for i in 0..12 {
            let (s, c) = dmath::sin_cos((i as f32 / 12.0) * 2.0 * core::f32::consts::PI);
            pos.push([8.0 + 0.4 * c, 0.4 * s, 0.0]);
        }
        for i in 0..12u32 { asset.geometry.indices.extend_from_slice(&[off_base, off_base + 1 + i, off_base + 1 + ((i + 1) % 12)]); }
        // Add a giant front hair card covering the wheel at z = 0.25.
        let hair_v = pos.len() as u32;
        pos.extend_from_slice(&[[-0.6, -0.6, 0.25], [0.6, -0.6, 0.25], [0.6, 0.6, 0.25], [-0.6, 0.6, 0.25]]);
        asset.geometry.indices.extend_from_slice(&[hair_v, hair_v + 1, hair_v + 2, hair_v, hair_v + 2, hair_v + 3]);
        asset.geometry.positions = pos.clone();
        asset.geometry.submeshes = vec![
            SubmeshIR { name: "body".into(), material_index: 0, first_index: 0, index_count: 51, zone_bit: None },
            SubmeshIR { name: "hair".into(), material_index: 0, first_index: 51, index_count: 6, zone_bit: None },
        ];
        asset.provenance = Some(ProvenanceTableIR {
            entries: vec![
                ProvenanceEntry { handle: HandleKind::DrivenBy("loop::hand.palm".into()), triangle_ranges: vec![(0, 5)], vertex_ranges: vec![], triangle_count: 5, vertex_count: 6 },
                ProvenanceEntry { handle: HandleKind::DrivenBy("loop::face.cranium".into()), triangle_ranges: vec![(5, 17)], vertex_ranges: vec![], triangle_count: 12, vertex_count: 13 },
            ],
        });
        let opts = LoopOverlayOptions { width: 192, height: 192, camera: front_cam(), highlight_tris: vec![], title: "HAND".into(), hide_hair_cards: true };
        let (_, summary) = render_loop_overlay(&asset, &pos, &opts);
        assert_eq!(summary.loop_counts.get("face.cranium").copied(), Some(12));
        assert!(!summary.visible_loop_counts.contains_key("face.cranium"), "off-screen face.cranium must not appear in visible_loop_counts");
        assert_eq!(summary.visible_loop_counts.get("hand.palm").copied(), Some(5), "hide_hair_cards must uncover hand.palm");
    }

    #[test]
    fn alternating_diagonal_quad_grid_and_uv_seams_have_zero_false_poles() {
        let mut g = GeometryIR::default();
        // 5x5 grid of vertices (4x4 quads) with alternating triangulation diagonals.
        // Without quad-diagonal stripping, interior vertices alternate tri_valence 4/8!
        for iy in 0..5 {
            for ix in 0..5 {
                g.positions.push([-0.4 + ix as f32 * 0.2, -0.4 + iy as f32 * 0.2, 0.0]);
            }
        }
        // Duplicate the middle column (ix == 2) as a UV seam split to verify welding.
        let seam_base = g.positions.len() as u32;
        for iy in 0..5 {
            g.positions.push([0.0, -0.4 + iy as f32 * 0.2, 0.0]);
        }
        let v_at = |ix: u32, iy: u32, right_half: bool| -> u32 {
            if right_half && ix == 2 { seam_base + iy } else { iy * 5 + ix }
        };
        for iy in 0..4u32 {
            for ix in 0..4u32 {
                let rh = ix >= 2;
                let (v00, v10, v11, v01) = (v_at(ix, iy, rh), v_at(ix + 1, iy, rh), v_at(ix + 1, iy + 1, rh), v_at(ix, iy + 1, rh));
                if (ix + iy) % 2 == 0 {
                    g.indices.extend_from_slice(&[v00, v10, v11, v00, v11, v01]);
                } else {
                    g.indices.extend_from_slice(&[v00, v10, v01, v10, v11, v01]);
                }
            }
        }
        let pos = g.positions.clone();
        let mut asset = AssetIR::new("alt_quad_grid");
        asset.geometry = g;
        let opts = LoopOverlayOptions { width: 192, height: 192, camera: front_cam(), highlight_tris: vec![], title: "QUAD GRID".into(), hide_hair_cards: false };
        let (_, summary) = render_loop_overlay(&asset, &pos, &opts);
        assert_eq!(summary.pole_count, 0, "regular quad grid must have zero topological poles");
        assert_eq!(summary.visible_pole_count, 0);
        assert_eq!(summary.high_valence_pole_count, 0);
    }

    #[test]
    fn high_valence_pole_is_highlighted_distinctly_from_regular_5_pole() {
        let mut g = GeometryIR::default();
        // Left: 5-pole wheel centered at x = -0.25.
        let add_wheel = |g: &mut GeometryIR, cx: f32, sides: u32| {
            let base = g.positions.len() as u32;
            g.positions.push([cx, 0.0, 0.03]);
            for i in 0..sides {
                let (s, c) = dmath::sin_cos((i as f32 / sides as f32) * 2.0 * core::f32::consts::PI);
                g.positions.push([cx + 0.18 * c, 0.18 * s, 0.0]);
            }
            for i in 0..sides { g.indices.extend_from_slice(&[base, base + 1 + i, base + 1 + ((i + 1) % sides)]); }
        };
        add_wheel(&mut g, -0.25, 5);
        add_wheel(&mut g, 0.25, 7);
        let pos = g.positions.clone();
        let mut asset = AssetIR::new("pole_contrast");
        asset.geometry = g;
        let opts = LoopOverlayOptions { width: 256, height: 256, camera: front_cam(), highlight_tris: vec![], title: "POLES".into(), hide_hair_cards: false };
        let (canvas, summary) = render_loop_overlay(&asset, &pos, &opts);
        assert_eq!(summary.pole_count, 2);
        assert_eq!(summary.visible_pole_count, 2);
        assert_eq!(summary.high_valence_pole_count, 1);
        assert_eq!(summary.visible_high_valence_pole_count, 1);
        // Verify both yellow (5-pole) and vivid magenta (7-pole) pixels appear in the viewport (excluding footer).
        let view_px = &canvas.rgba[20 * 256 * 4..200 * 256 * 4];
        let yellow_px = view_px.as_chunks::<4>().0.iter().filter(|p| **p == POLE_FILL).count();
        let magenta_px = view_px.as_chunks::<4>().0.iter().filter(|p| **p == POLE_HIGH_FILL).count();
        assert!(yellow_px >= 5, "expected yellow 5-pole marker, got {yellow_px}");
        assert!(magenta_px >= 10, "expected magenta >=6 high-valence marker, got {magenta_px}");
        // Verify a 52-char header title fits completely without truncating its final 'S' at width 640.
        let wide_title = "SIGHT V2 :: RIGHT HAND 24MM SPEAR LOOPS & QUAD POLES";
        let (wide_c, _) = render_loop_overlay(&asset, &pos, &LoopOverlayOptions { width: 640, height: 192, camera: front_cam(), highlight_tris: vec![], title: wide_title.into(), hide_hair_cards: false });
        let wr = &wide_c.rgba;
        let last_ch_px = (6..13usize).flat_map(|y| (314..319usize).map(move |x| wr[(y * 640 + x) * 4])).filter(|&r| r > 200).count();
        assert!(last_ch_px >= 5, "52-char title truncated final 'S' at x=314..319");
    }
}
