//! Hard-surface crease segmentation, intra-patch G1/G2 curvature audit, and 2-view oblique
//! zebra reflection fairness helpers for [`super::contour_mode`].

use std::collections::{BTreeMap, BTreeSet, VecDeque};

use specula_asset_ir::AssetIR;
use specula_core::dmath;
use specula_model::math3;

use crate::geom::bounds_of_positions;
use crate::passes::quad_topology::{build_tri_submesh_ids, weld_positions};
use crate::raster::{Camera, Canvas, Rgba8};

use super::ContourModeReport;

const BG: Rgba8 = [16, 18, 24, 255];
const BAR_BG: Rgba8 = [12, 14, 20, 255];
const DIVIDER: Rgba8 = [72, 82, 102, 255];
const CREASE_COL: Rgba8 = [72, 224, 248, 225];

pub(super) fn audit_hard_surface(
    asset: &AssetIR,
    pos: &[[f32; 3]],
    crease_angle_deg: f32,
    size: u32,
) -> (Canvas, ContourModeReport) {
    let mut rep = ContourModeReport {
        mode: "hard_surface".to_owned(),
        crease_angle_deg,
        oblique_view_count: 2,
        ..ContourModeReport::default()
    };
    let tris = asset.geometry.indices.as_chunks::<3>().0;
    if pos.is_empty() || tris.is_empty() {
        rep.failure_reasons.push("empty_mesh".to_owned());
        return (Canvas::new(size, size, BG), rep);
    }
    let (v2w, wpos) = weld_positions(pos);
    let tri_sub = build_tri_submesh_ids(asset, tris.len());
    let mut face_nrm = vec![[0.0f32; 3]; tris.len()];
    let mut edge_tris: BTreeMap<(usize, usize), Vec<usize>> = BTreeMap::new();
    for (ti, &t) in tris.iter().enumerate() {
        let (a, b, c) = (t[0] as usize, t[1] as usize, t[2] as usize);
        if a >= pos.len() || b >= pos.len() || c >= pos.len() { continue; }
        let n = math3::normalize(math3::tri_normal(pos[a], pos[b], pos[c]));
        if math3::dot(n, n) < 0.5 { continue; }
        face_nrm[ti] = n;
        if let (Some(wa), Some(wb), Some(wc)) = (v2w[a], v2w[b], v2w[c]) {
            for (u, v) in [(wa, wb), (wb, wc), (wc, wa)] {
                if u != v { edge_tris.entry(if u < v { (u, v) } else { (v, u) }).or_default().push(ti); }
            }
        }
    }

    let mut adj = vec![Vec::<usize>::new(); tris.len()];
    let mut crease_edges = BTreeSet::<(usize, usize)>::new();
    let mut tri_interior_dih = vec![Vec::<f32>::new(); tris.len()];
    let mut max_kink = 0.0f32;

    for (&edge, inc) in &edge_tris {
        if inc.len() != 2 {
            crease_edges.insert(edge);
            continue;
        }
        let (t0, t1) = (inc[0], inc[1]);
        let dih = dmath::acos(math3::dot(face_nrm[t0], face_nrm[t1]).clamp(-1.0, 1.0))
            * (180.0 / core::f32::consts::PI);
        if tri_sub[t0] != tri_sub[t1] || dih > crease_angle_deg {
            crease_edges.insert(edge);
        } else {
            adj[t0].push(t1);
            adj[t1].push(t0);
            max_kink = max_kink.max(dih);
            // Ignore planar triangulation quad diagonals (`< 0.5 deg`) so uniform quad cylinders
            // (24/32 sides) never trigger false intra-patch G2 curvature jumps against 0 deg diagonals.
            if dih >= 0.5 {
                tri_interior_dih[t0].push(dih);
                tri_interior_dih[t1].push(dih);
            }
        }
    }

    let mut patch_of = vec![0u32; tris.len()];
    let mut patch_count = 0u32;
    let mut q = VecDeque::new();
    for ti in 0..tris.len() {
        if patch_of[ti] != 0 || math3::dot(face_nrm[ti], face_nrm[ti]) < 0.5 { continue; }
        patch_count += 1;
        patch_of[ti] = patch_count;
        q.push_back(ti);
        while let Some(cur) = q.pop_front() {
            for &nb in &adj[cur] {
                if patch_of[nb] == 0 {
                    patch_of[nb] = patch_count;
                    q.push_back(nb);
                }
            }
        }
    }

    let mut max_g2_jump = 0.0f32;
    for ds in &tri_interior_dih {
        if ds.len() >= 2 {
            let (mut lo, mut hi) = (f32::INFINITY, f32::NEG_INFINITY);
            for &d in ds { lo = lo.min(d); hi = hi.max(d); }
            max_g2_jump = max_g2_jump.max(hi - lo);
        }
    }

    let mut patch_vnrm: BTreeMap<(u32, usize), [f32; 3]> = BTreeMap::new();
    for (ti, &t) in tris.iter().enumerate() {
        let pid = patch_of[ti];
        if pid == 0 { continue; }
        for &vi in &t {
            if let Some(w) = v2w.get(vi as usize).copied().flatten() {
                let acc = patch_vnrm.entry((pid, w)).or_insert([0.0; 3]);
                *acc = math3::add(*acc, face_nrm[ti]);
            }
        }
    }
    for v in patch_vnrm.values_mut() { *v = math3::normalize(*v); }

    let (_, _, center, radius) = bounds_of_positions(pos);
    let pw = (size / 2).max(64);
    let mut panels = Vec::with_capacity(2);
    let mut max_zebra_kink = 0.0f32;
    for (label, az, el) in [("OBLIQUE_L", -35.0f32, 22.0f32), ("OBLIQUE_R", 35.0f32, 24.0f32)] {
        let cam = Camera::from_orbit(center, radius, az, el, 35.0);
        let (panel, kink_ratio) = render_zebra_panel(
            pos, tris, &v2w, &wpos, &patch_of, &patch_vnrm, &crease_edges, &cam, pw, label,
        );
        max_zebra_kink = max_zebra_kink.max(kink_ratio);
        panels.push(panel);
    }

    rep.smooth_patch_count = patch_count as usize;
    rep.crease_edge_count = crease_edges.len();
    rep.max_intra_patch_kink_deg = max_kink;
    rep.max_intra_patch_g2_jump_deg = max_g2_jump;
    rep.max_zebra_kink_ratio = max_zebra_kink;
    if patch_count == 0 { rep.failure_reasons.push("no_smooth_patches".to_owned()); }
    if max_kink > 16.0 { rep.failure_reasons.push(format!("intra_patch_g1_kink({max_kink:.1}>16.0deg)")); }
    if max_g2_jump > 8.0 { rep.failure_reasons.push(format!("intra_patch_g2_jump({max_g2_jump:.1}>8.0deg)")); }
    if max_zebra_kink > 0.05 {
        rep.failure_reasons.push(format!("zebra_highlight_kink({:.1}%>5.0%)", max_zebra_kink * 100.0));
    }
    rep.passed = rep.failure_reasons.is_empty();

    let (header_h, out_w) = (22u32, pw.saturating_mul(2));
    let out_h = header_h.saturating_add(pw);
    let mut board = Canvas::new(out_w, out_h, BAR_BG);
    board.blit(0, header_h, &panels[0]);
    board.blit(pw, header_h, &panels[1]);
    board.draw_line_2d(0, header_h as i32 - 1, out_w as i32 - 1, header_h as i32 - 1, DIVIDER);
    board.draw_line_2d(pw as i32, header_h as i32, pw as i32, out_h as i32 - 1, DIVIDER);
    let st = if rep.passed { "PASS" } else { "FAIL" };
    let st_col = if rep.passed { [92, 232, 130, 255] } else { [255, 86, 98, 255] };
    board.draw_text(6, 7, "CONTOUR HARD SURFACE", [240, 245, 252, 255], 1);
    let stats = format!("{st} P:{} K:{max_kink:.1}d G2:{max_g2_jump:.1}d", rep.smooth_patch_count);
    board.draw_text((out_w as i32 - (stats.chars().count() as i32) * 6 - 6).max(6), 7, &stats, st_col, 1);
    (board, rep)
}

#[allow(clippy::too_many_arguments)]
fn render_zebra_panel(
    pos: &[[f32; 3]],
    tris: &[[u32; 3]],
    v2w: &[Option<usize>],
    wpos: &[[f32; 3]],
    patch_of: &[u32],
    patch_vnrm: &BTreeMap<(u32, usize), [f32; 3]>,
    crease_edges: &BTreeSet<(usize, usize)>,
    cam: &Camera,
    pw: u32,
    label: &str,
) -> (Canvas, f32) {
    let n_px = (pw as usize) * (pw as usize);
    let mut canvas = Canvas::new(pw, pw, BG);
    let mut pid_buf = vec![0u32; n_px];
    let mut refl_buf = vec![[0.0f32; 3]; n_px];
    for (ti, &t) in tris.iter().enumerate() {
        let pid = patch_of[ti];
        if pid == 0 { continue; }
        let (a, b, c) = (t[0] as usize, t[1] as usize, t[2] as usize);
        let (Some(wa), Some(wb), Some(wc)) = (v2w[a], v2w[b], v2w[c]) else { continue };
        let ns = [
            patch_vnrm.get(&(pid, wa)).copied().unwrap_or([0.0, 1.0, 0.0]),
            patch_vnrm.get(&(pid, wb)).copied().unwrap_or([0.0, 1.0, 0.0]),
            patch_vnrm.get(&(pid, wc)).copied().unwrap_or([0.0, 1.0, 0.0]),
        ];
        raster_zebra_tri(&mut canvas, &mut pid_buf, &mut refl_buf, cam, [pos[a], pos[b], pos[c]], ns, pid);
    }

    let w = pw as usize;
    let (mut pairs, mut kinks) = (0usize, 0usize);
    for y in 0..w {
        for x in 0..w {
            let i = y * w + x;
            let pid = pid_buf[i];
            if pid == 0 { continue; }
            for (nx, ny) in [(x + 1, y), (x, y + 1)] {
                if nx < w && ny < w {
                    let j = ny * w + nx;
                    if pid_buf[j] == pid {
                        pairs += 1;
                        if math3::length(math3::sub(refl_buf[i], refl_buf[j])) > 0.35 { kinks += 1; }
                    }
                }
            }
        }
    }
    for &(u, v) in crease_edges {
        if u < wpos.len() && v < wpos.len() {
            canvas.draw_line_3d(cam, wpos[u], wpos[v], CREASE_COL, true, 0.002);
        }
    }
    canvas.draw_label_badge(4, 4, label, [240, 245, 252, 255], [10, 12, 18, 215]);
    (canvas, if pairs > 0 { kinks as f32 / pairs as f32 } else { 0.0 })
}

#[allow(clippy::too_many_arguments)]
fn raster_zebra_tri(
    canvas: &mut Canvas,
    pid_buf: &mut [u32],
    refl_buf: &mut [[f32; 3]],
    cam: &Camera,
    tri: [[f32; 3]; 3],
    nrms: [[f32; 3]; 3],
    pid: u32,
) {
    let (Some(p0), Some(p1), Some(p2)) = (
        cam.project(tri[0], canvas.width, canvas.height),
        cam.project(tri[1], canvas.width, canvas.height),
        cam.project(tri[2], canvas.width, canvas.height),
    ) else { return };
    let area = (p2.x - p0.x) * (p1.y - p0.y) - (p2.y - p0.y) * (p1.x - p0.x);
    if area.abs() < 1e-6 || !area.is_finite() { return; }
    let (a, b, c, na, nb, nc, inv) = if area > 0.0 {
        (p0, p1, p2, nrms[0], nrms[1], nrms[2], 1.0 / area)
    } else {
        (p0, p2, p1, nrms[0], nrms[2], nrms[1], -1.0 / area)
    };
    let min_x = dmath::floor(a.x.min(b.x).min(c.x)).max(0.0) as i32;
    let max_x = dmath::ceil(a.x.max(b.x).max(c.x)).min(((canvas.width as i32) - 1) as f32) as i32;
    let min_y = dmath::floor(a.y.min(b.y).min(c.y)).max(0.0) as i32;
    let max_y = dmath::ceil(a.y.max(b.y).max(c.y)).min(((canvas.height as i32) - 1) as f32) as i32;
    let v_dir = math3::scale(cam.forward, -1.0);
    for py in min_y..=max_y {
        let fy = py as f32 + 0.5;
        let row = py as usize * canvas.width as usize;
        for px in min_x..=max_x {
            let fx = px as f32 + 0.5;
            let w0 = (fx - b.x) * (c.y - b.y) - (fy - b.y) * (c.x - b.x);
            let w1 = (fx - c.x) * (a.y - c.y) - (fy - c.y) * (a.x - c.x);
            let w2 = (fx - a.x) * (b.y - a.y) - (fy - a.y) * (b.x - a.x);
            if w0 >= 0.0 && w1 >= 0.0 && w2 >= 0.0 {
                let (l0, l1, l2) = (w0 * inv, w1 * inv, w2 * inv);
                let z = l0 * a.depth + l1 * b.depth + l2 * c.depth;
                let idx = row + px as usize;
                if z < canvas.depth[idx] {
                    canvas.depth[idx] = z;
                    pid_buf[idx] = pid;
                    let n = math3::normalize([
                        l0 * na[0] + l1 * nb[0] + l2 * nc[0],
                        l0 * na[1] + l1 * nb[1] + l2 * nc[1],
                        l0 * na[2] + l1 * nb[2] + l2 * nc[2],
                    ]);
                    let r = math3::sub(math3::scale(n, 2.0 * math3::dot(n, v_dir)), v_dir);
                    refl_buf[idx] = r;
                    let s = dmath::sin((r[1] * 0.78 + r[0] * 0.45) * 10.0 * core::f32::consts::PI);
                    let lum = if s >= 0.0 { 232u8 } else { 36u8 };
                    canvas.put_pixel(px, py, [lum, lum, lum.saturating_add(6), 255]);
                }
            }
        }
    }
}
