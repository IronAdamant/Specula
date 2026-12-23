//! Dual-Mode Organic & Hard-Surface Contour Fairness Pass (`contour_mode`).
//!
//! - [`ContourMode::Organic`]: evaluates an alpha-clear [`Canvas`] (or builds one from `AssetIR`
//!   on `[0,0,0,0]`): adaptive quantile contours (`90%, 75%, 50%, 25%, 10%`), ceiling on
//!   `max |∇α|` inside `α ∈ [0.15, 0.95]`, and multi-octave boundary frequency energy + normalized
//!   spectral entropy using sub-pixel bilinear contour extraction (rejecting both ruler-straight
//!   domes and robotic 1-px periodic sawtooths).
//! - [`ContourMode::HardSurface`]: segments `AssetIR` into smooth patches separated by feature
//!   creases (`dihedral_angle_deg > crease_angle_deg`) and audits intra-patch G1/G2 curvature and
//!   zebra highlight fairness across 2 oblique views.
//!
//! Strictly deterministic (`specula_core::dmath`, `BTreeMap`/`BTreeSet` only, `#![forbid(unsafe_code)]`).

#[path = "contour_mode_hard.rs"]
mod hard_impl;

use specula_asset_ir::{AlphaModeIR, AssetIR};
use specula_core::{dmath, Json};
use specula_model::math3;

use crate::geom::bounds_of_positions;
use crate::raster::{Camera, Canvas, Rgba8};
use crate::SightPassOutput;

const BAR_BG: Rgba8 = [12, 14, 20, 255];
const DIVIDER: Rgba8 = [72, 82, 102, 255];
const QUANTILE_COLS: [Rgba8; 5] = [
    [60, 235, 250, 255],  // 90%
    [85, 235, 130, 255],  // 75%
    [250, 230, 70, 255],  // 50%
    [250, 145, 55, 255],  // 25%
    [235, 75, 215, 255],  // 10%
];

/// Operating mode for [`audit_contour_mode`] and [`run_contour_mode`].
#[derive(Clone, Copy, Debug, PartialEq)]
pub enum ContourMode {
    /// Alpha-feathered organic silhouette mode (hair, fur, foliage, soft garments).
    Organic,
    /// Crease-segmented smooth-patch G1/G2 & multi-view zebra fairness mode.
    HardSurface { crease_angle_deg: f32 },
}

/// Structured dual-mode contour fairness report.
#[derive(Clone, Debug, Default, PartialEq)]
pub struct ContourModeReport {
    pub mode: String,
    pub alpha_quantiles: [f32; 5],
    pub max_alpha_grad: f32,
    pub transition_px_count: u32,
    pub boundary_rms_px: f32,
    pub octave_energies: [f32; 3],
    pub active_octaves: u32,
    pub spectral_entropy: f32,
    pub max_spectral_peak_ratio: f32,
    pub crease_angle_deg: f32,
    pub smooth_patch_count: usize,
    pub crease_edge_count: usize,
    pub max_intra_patch_kink_deg: f32,
    pub max_intra_patch_g2_jump_deg: f32,
    pub oblique_view_count: usize,
    pub max_zebra_kink_ratio: f32,
    pub passed: bool,
    pub failure_reasons: Vec<String>,
}

impl ContourModeReport {
    pub fn to_json(&self) -> Json {
        Json::obj([
            ("mode", Json::from(self.mode.as_str())),
            ("alpha_quantiles", Json::arr(self.alpha_quantiles.map(|v| Json::from(rn(v, 1000.0))))),
            ("max_alpha_grad", Json::from(rn(self.max_alpha_grad, 1000.0))),
            ("transition_px_count", Json::from(self.transition_px_count)),
            ("boundary_rms_px", Json::from(rn(self.boundary_rms_px, 1000.0))),
            ("octave_energies", Json::arr(self.octave_energies.map(|v| Json::from(rn(v, 10000.0))))),
            ("active_octaves", Json::from(self.active_octaves)),
            ("spectral_entropy", Json::from(rn(self.spectral_entropy, 1000.0))),
            ("max_spectral_peak_ratio", Json::from(rn(self.max_spectral_peak_ratio, 1000.0))),
            ("crease_angle_deg", Json::from(rn(self.crease_angle_deg, 100.0))),
            ("smooth_patch_count", Json::from(self.smooth_patch_count)),
            ("crease_edge_count", Json::from(self.crease_edge_count)),
            ("max_intra_patch_kink_deg", Json::from(rn(self.max_intra_patch_kink_deg, 100.0))),
            ("max_intra_patch_g2_jump_deg", Json::from(rn(self.max_intra_patch_g2_jump_deg, 100.0))),
            ("oblique_view_count", Json::from(self.oblique_view_count)),
            ("max_zebra_kink_ratio", Json::from(rn(self.max_zebra_kink_ratio, 10000.0))),
            ("passed", Json::from(self.passed)),
            ("failure_reasons", Json::arr(self.failure_reasons.iter().map(|s| Json::from(s.as_str())))),
        ])
    }
}

/// Evaluates [`ContourMode::Organic`] directly on an alpha-clear [`Canvas`] (background `[0,0,0,0]`).
pub fn audit_organic_alpha_canvas(canvas: &Canvas) -> ContourModeReport {
    let (w, h) = (canvas.width as usize, canvas.height as usize);
    let mut rep = ContourModeReport { mode: "organic".to_owned(), ..ContourModeReport::default() };
    if w < 8 || h < 8 {
        rep.failure_reasons.push("canvas_too_small".to_owned());
        return rep;
    }

    let mut alpha = vec![0.0f32; w * h];
    let mut nonzero = Vec::new();
    for i in 0..(w * h) {
        let a = f32::from(canvas.rgba[i * 4 + 3]) / 255.0;
        alpha[i] = a;
        if a > 0.0 { nonzero.push(a); }
    }
    if nonzero.len() < 64 {
        rep.failure_reasons.push(format!("insufficient_foreground({}px)", nonzero.len()));
        return rep;
    }
    nonzero.sort_by(f32::total_cmp);
    rep.alpha_quantiles = [
        percentile(&nonzero, 0.90),
        percentile(&nonzero, 0.75),
        percentile(&nonzero, 0.50),
        percentile(&nonzero, 0.25),
        percentile(&nonzero, 0.10),
    ];

    let (mut max_grad, mut trans_n) = (0.0f32, 0u32);
    for y in 1..(h - 1) {
        for x in 1..(w - 1) {
            let a = alpha[y * w + x];
            if (0.15..=0.95).contains(&a) {
                trans_n += 1;
                let gx = 0.5 * (alpha[y * w + (x + 1)] - alpha[y * w + (x - 1)]);
                let gy = 0.5 * (alpha[(y + 1) * w + x] - alpha[(y - 1) * w + x]);
                max_grad = max_grad.max((gx * gx + gy * gy).sqrt());
            }
        }
    }
    rep.transition_px_count = trans_n;
    rep.max_alpha_grad = if trans_n == 0 { 1.0 } else { max_grad };

    let thresh = (rep.alpha_quantiles[2] * 0.85).clamp(0.35, 0.75);
    let signal = extract_organic_boundary_signal(&alpha, w, h, thresh);
    let (rms, octs, active, entropy, peak_ratio) = analyze_boundary_spectrum(&signal);
    rep.boundary_rms_px = rms;
    rep.octave_energies = octs;
    rep.active_octaves = active;
    rep.spectral_entropy = entropy;
    rep.max_spectral_peak_ratio = peak_ratio;

    if trans_n < 16 {
        rep.failure_reasons.push(format!("hard_cutout_no_feather({trans_n}px)"));
    }
    if rep.max_alpha_grad > 0.48 {
        rep.failure_reasons.push(format!("alpha_gradient_too_steep({:.2}>0.48)", rep.max_alpha_grad));
    }
    if rms < 0.55 || (octs[1] + octs[2]) < 0.08 || active < 2 {
        rep.failure_reasons.push(format!(
            "straight_or_flat_contour(rms={rms:.2}px,oct={active},mid_hi={:.3})",
            octs[1] + octs[2]
        ));
    }
    if entropy < 0.45 || peak_ratio > 0.32 {
        rep.failure_reasons.push(format!(
            "periodic_low_entropy(ent={entropy:.2}<0.45,peak={peak_ratio:.2}>0.32)"
        ));
    }
    rep.passed = rep.failure_reasons.is_empty();
    rep
}

/// Renders a deterministic diagnostic visualizer [`Canvas`] for [`ContourMode::Organic`],
/// drawing quantile isolines (`90%, 75%, 50%, 25%, 10%`) over the alpha silhouette.
pub fn render_organic_contour_canvas(alpha_canvas: &Canvas, report: &ContourModeReport) -> Canvas {
    let (w, h, header_h) = (alpha_canvas.width, alpha_canvas.height, 22u32);
    let mut out = Canvas::new(w, h.saturating_add(header_h), BAR_BG);
    let (wu, hu) = (w as usize, h as usize);
    for y in 0..hu {
        for x in 0..wu {
            let px = alpha_canvas.get_pixel(x as u32, y as u32);
            let chk = if ((x / 8) + (y / 8)) % 2 == 0 { 24u8 } else { 32u8 };
            let (a, inv) = (u32::from(px[3]), 255 - u32::from(px[3]));
            let c = [
                ((u32::from(px[0]) * a + u32::from(chk) * inv + 127) / 255) as u8,
                ((u32::from(px[1]) * a + u32::from(chk) * inv + 127) / 255) as u8,
                ((u32::from(px[2]) * a + u32::from(chk) * inv + 127) / 255) as u8,
                255,
            ];
            out.put_pixel(x as i32, (y as u32 + header_h) as i32, c);
        }
    }
    for (qi, &q) in report.alpha_quantiles.iter().enumerate() {
        let thr = (q * 255.0).clamp(1.0, 254.0) as u8;
        let col = QUANTILE_COLS[qi];
        for y in 1..(hu.saturating_sub(1)) {
            for x in 1..(wu.saturating_sub(1)) {
                let a = alpha_canvas.rgba[(y * wu + x) * 4 + 3];
                if a >= thr
                    && (alpha_canvas.rgba[(y * wu + x - 1) * 4 + 3] < thr
                        || alpha_canvas.rgba[(y * wu + x + 1) * 4 + 3] < thr
                        || alpha_canvas.rgba[((y - 1) * wu + x) * 4 + 3] < thr
                        || alpha_canvas.rgba[((y + 1) * wu + x) * 4 + 3] < thr)
                {
                    out.put_pixel(x as i32, (y as u32 + header_h) as i32, col);
                }
            }
        }
    }
    out.draw_line_2d(0, header_h as i32 - 1, w as i32 - 1, header_h as i32 - 1, DIVIDER);
    let st = if report.passed { "PASS" } else { "FAIL" };
    let st_col = if report.passed { [92, 232, 130, 255] } else { [255, 86, 98, 255] };
    out.draw_text(6, 7, "CONTOUR ORGANIC", [240, 245, 252, 255], 1);
    let stats = format!("{st} H:{:.2} G:{:.2}", report.spectral_entropy, report.max_alpha_grad);
    out.draw_text((w as i32 - (stats.chars().count() as i32) * 6 - 6).max(6), 7, &stats, st_col, 1);
    out
}

/// Runs [`ContourMode::Organic`] or [`ContourMode::HardSurface`] on `asset` at `posed_pos`,
/// returning both the deterministic visualizer [`Canvas`] and structured [`ContourModeReport`].
pub fn audit_contour_mode(
    asset: &AssetIR,
    posed_pos: &[[f32; 3]],
    mode: ContourMode,
    size: u32,
) -> (Canvas, ContourModeReport) {
    let sz = size.clamp(96, 1024);
    match mode {
        ContourMode::Organic => {
            let alpha_canvas = render_asset_alpha_canvas(asset, posed_pos, sz);
            let report = audit_organic_alpha_canvas(&alpha_canvas);
            (render_organic_contour_canvas(&alpha_canvas, &report), report)
        }
        ContourMode::HardSurface { crease_angle_deg } => {
            hard_impl::audit_hard_surface(asset, posed_pos, crease_angle_deg.clamp(5.0, 89.0), sz)
        }
    }
}

/// Runs [`audit_contour_mode`] and packages the result as a [`SightPassOutput`].
pub fn run_contour_mode(asset: &AssetIR, mode: ContourMode, size: u32) -> SightPassOutput {
    let (canvas, report) = audit_contour_mode(asset, &asset.geometry.positions, mode, size);
    SightPassOutput::from_canvas("contour_mode", &canvas, report.to_json())
}

/// Default entry point used by `PassKind::ContourMode`.
pub fn run_default(asset: &AssetIR, size: u32) -> SightPassOutput {
    let has_alpha_mat = asset.materials.iter().any(|m| {
        matches!(m.alpha_mode, AlphaModeIR::Blend | AlphaModeIR::Mask { .. })
            || m.base_color_factor[3] < 0.99
            || m.name.to_ascii_lowercase().contains("hair")
    });
    let mode = if has_alpha_mat {
        ContourMode::Organic
    } else {
        ContourMode::HardSurface { crease_angle_deg: 35.0 }
    };
    run_contour_mode(asset, mode, size)
}

fn render_asset_alpha_canvas(asset: &AssetIR, pos: &[[f32; 3]], size: u32) -> Canvas {
    let (_, _, center, radius) = bounds_of_positions(pos);
    let cam = Camera::from_orbit(center, radius, 0.0, 0.0, 35.0);
    let mut canvas = Canvas::new(size, size, [0, 0, 0, 0]);
    let tris = asset.geometry.indices.as_chunks::<3>().0;
    let uvs = asset.geometry.uv_channels.first().filter(|ch| ch.len() == pos.len());
    let mut tri_mat = vec![0usize; tris.len()];
    for sm in &asset.geometry.submeshes {
        let s = ((sm.first_index as usize) / 3).min(tris.len());
        let e = (((sm.first_index as usize) + (sm.index_count as usize)) / 3).min(tris.len());
        for slot in &mut tri_mat[s..e] { *slot = sm.material_index; }
    }
    let light = math3::normalize([0.35, 0.65, 0.68]);
    let (mut opaque, mut alpha_tris) = (Vec::new(), Vec::new());
    for (ti, &t) in tris.iter().enumerate() {
        let (a, b, c) = (t[0] as usize, t[1] as usize, t[2] as usize);
        if a >= pos.len() || b >= pos.len() || c >= pos.len() { continue; }
        let mat = asset.materials.get(tri_mat[ti]);
        let has_tex = mat.and_then(|m| m.base_color_texture).and_then(|i| asset.textures.get(i)).is_some_and(|tx| tx.width > 0 && tx.height > 0 && !tx.rgba8.is_empty());
        let is_blend = mat.is_some_and(|m| matches!(m.alpha_mode, AlphaModeIR::Blend | AlphaModeIR::Mask { .. }) || m.base_color_factor[3] < 0.99 || has_tex);
        if is_blend {
            let depth = (cam.to_view(pos[a])[2] + cam.to_view(pos[b])[2] + cam.to_view(pos[c])[2]) / 3.0;
            alpha_tris.push((depth, ti));
        } else {
            opaque.push(ti);
        }
    }
    for ti in opaque {
        raster_alpha_tri(&mut canvas, &cam, asset, pos, uvs, tris[ti], tri_mat[ti], light, true);
    }
    alpha_tris.sort_by(|a, b| b.0.total_cmp(&a.0).then(a.1.cmp(&b.1)));
    for (_, ti) in alpha_tris {
        raster_alpha_tri(&mut canvas, &cam, asset, pos, uvs, tris[ti], tri_mat[ti], light, false);
    }
    canvas
}

#[allow(clippy::too_many_arguments)]
fn raster_alpha_tri(
    canvas: &mut Canvas, cam: &Camera, asset: &AssetIR, pos: &[[f32; 3]], uvs: Option<&Vec<[f32; 2]>>,
    t: [u32; 3], mat_idx: usize, light: [f32; 3], write_depth: bool,
) {
    let (ia, ib, ic) = (t[0] as usize, t[1] as usize, t[2] as usize);
    let (Some(p0), Some(p1), Some(p2)) = (cam.project(pos[ia], canvas.width, canvas.height), cam.project(pos[ib], canvas.width, canvas.height), cam.project(pos[ic], canvas.width, canvas.height)) else { return };
    let area = (p2.x - p0.x) * (p1.y - p0.y) - (p2.y - p0.y) * (p1.x - p0.x);
    if area.abs() < 1e-6 || !area.is_finite() { return; }
    let (a, b, c, ua, ub, uc, inv) = if area > 0.0 {
        (p0, p1, p2, uvs.map_or([0.0; 2], |u| u[ia]), uvs.map_or([0.0; 2], |u| u[ib]), uvs.map_or([0.0; 2], |u| u[ic]), 1.0 / area)
    } else {
        (p0, p2, p1, uvs.map_or([0.0; 2], |u| u[ia]), uvs.map_or([0.0; 2], |u| u[ic]), uvs.map_or([0.0; 2], |u| u[ib]), -1.0 / area)
    };
    let n = math3::normalize(math3::tri_normal(pos[ia], pos[ib], pos[ic]));
    let shade = (0.38 + 0.62 * math3::dot(n, light).abs()).clamp(0.25, 1.0);
    let mat = asset.materials.get(mat_idx);
    let fac = mat.map_or([0.8, 0.78, 0.75, 1.0], |m| m.base_color_factor);
    let cutoff = match mat.map(|m| m.alpha_mode) { Some(AlphaModeIR::Mask { cutoff }) => Some(cutoff), _ => None };
    let tex = mat.and_then(|m| m.base_color_texture).and_then(|i| asset.textures.get(i)).filter(|tx| tx.width > 0 && tx.height > 0 && tx.rgba8.len() >= (tx.width as usize * tx.height as usize * 4));
    let (min_x, max_x) = (dmath::floor(a.x.min(b.x).min(c.x)).max(0.0) as i32, dmath::ceil(a.x.max(b.x).max(c.x)).min((canvas.width as i32 - 1) as f32) as i32);
    let (min_y, max_y) = (dmath::floor(a.y.min(b.y).min(c.y)).max(0.0) as i32, dmath::ceil(a.y.max(b.y).max(c.y)).min((canvas.height as i32 - 1) as f32) as i32);
    for py in min_y..=max_y {
        let fy = py as f32 + 0.5;
        let row = py as usize * canvas.width as usize;
        for px in min_x..=max_x {
            let fx = px as f32 + 0.5;
            let (w0, w1, w2) = ((fx - b.x) * (c.y - b.y) - (fy - b.y) * (c.x - b.x), (fx - c.x) * (a.y - c.y) - (fy - c.y) * (a.x - c.x), (fx - a.x) * (b.y - a.y) - (fy - a.y) * (b.x - a.x));
            if w0 < 0.0 || w1 < 0.0 || w2 < 0.0 { continue; }
            let (l0, l1, l2) = (w0 * inv, w1 * inv, w2 * inv);
            let z = l0 * a.depth + l1 * b.depth + l2 * c.depth;
            let idx = row + px as usize;
            if z >= canvas.depth[idx] { continue; }
            let (mut sr, mut sg, mut sb, mut sa) = (fac[0], fac[1], fac[2], fac[3]);
            if let Some(tx) = tex {
                let u = l0 * ua[0] + l1 * ub[0] + l2 * uc[0];
                let v = l0 * ua[1] + l1 * ub[1] + l2 * uc[1];
                let s = sample_tex_bilinear(tx, u, v);
                sr *= s[0]; sg *= s[1]; sb *= s[2]; sa *= s[3];
            }
            sa = sa.clamp(0.0, 1.0);
            if let Some(cut) = cutoff { if sa < cut { continue; } }
            if sa <= 1e-4 { continue; }
            if write_depth { canvas.depth[idx] = z; }
            let off = idx * 4;
            let da = f32::from(canvas.rgba[off + 3]) / 255.0;
            let oa = (sa + da * (1.0 - sa)).clamp(0.0, 1.0);
            let (fr, fg, fb) = ((sr * shade).clamp(0.0, 1.0), (sg * shade).clamp(0.0, 1.0), (sb * shade).clamp(0.0, 1.0));
            let mix_c = |sc: f32, dc_u8: u8| -> u8 {
                let dc = f32::from(dc_u8) / 255.0;
                let v = if oa > 1e-5 { (sc * sa + dc * da * (1.0 - sa)) / oa } else { 0.0 };
                dmath::round(v.clamp(0.0, 1.0) * 255.0).clamp(0.0, 255.0) as u8
            };
            canvas.rgba[off] = mix_c(fr, canvas.rgba[off]);
            canvas.rgba[off + 1] = mix_c(fg, canvas.rgba[off + 1]);
            canvas.rgba[off + 2] = mix_c(fb, canvas.rgba[off + 2]);
            canvas.rgba[off + 3] = dmath::round(oa * 255.0).clamp(0.0, 255.0) as u8;
        }
    }
}

fn sample_tex_bilinear(tx: &specula_asset_ir::TextureIR, u: f32, v: f32) -> [f32; 4] {
    let (w, h) = (tx.width as usize, tx.height as usize);
    let fu = (u - dmath::floor(u)).clamp(0.0, 0.999999) * (w.saturating_sub(1) as f32);
    let fv = (v - dmath::floor(v)).clamp(0.0, 0.999999) * (h.saturating_sub(1) as f32);
    let (x0, y0) = (dmath::floor(fu) as usize, dmath::floor(fv) as usize);
    let (x1, y1, tx_f, ty_f) = ((x0 + 1).min(w - 1), (y0 + 1).min(h - 1), fu - x0 as f32, fv - y0 as f32);
    let px = |x: usize, y: usize| { let o = (y * w + x) * 4; [f32::from(tx.rgba8[o]) / 255.0, f32::from(tx.rgba8[o + 1]) / 255.0, f32::from(tx.rgba8[o + 2]) / 255.0, f32::from(tx.rgba8[o + 3]) / 255.0] };
    let (c00, c10, c01, c11) = (px(x0, y0), px(x1, y0), px(x0, y1), px(x1, y1));
    [0, 1, 2, 3].map(|k| (c00[k] * (1.0 - tx_f) + c10[k] * tx_f) * (1.0 - ty_f) + (c01[k] * (1.0 - tx_f) + c11[k] * tx_f) * ty_f)
}

fn sample_alpha_bilinear(alpha: &[f32], w: usize, h: usize, x: f32, y: f32) -> f32 {
    let fx = (x - 0.5).clamp(0.0, (w - 1) as f32);
    let fy = (y - 0.5).clamp(0.0, (h - 1) as f32);
    let x0 = dmath::floor(fx) as usize;
    let y0 = dmath::floor(fy) as usize;
    let x1 = (x0 + 1).min(w - 1);
    let y1 = (y0 + 1).min(h - 1);
    let tx = fx - x0 as f32;
    let ty = fy - y0 as f32;
    let a00 = alpha[y0 * w + x0];
    let a10 = alpha[y0 * w + x1];
    let a01 = alpha[y1 * w + x0];
    let a11 = alpha[y1 * w + x1];
    (a00 * (1.0 - tx) + a10 * tx) * (1.0 - ty) + (a01 * (1.0 - tx) + a11 * tx) * ty
}

fn extract_organic_boundary_signal(alpha: &[f32], w: usize, h: usize, thresh: f32) -> Vec<f32> {
    const N: usize = 128;
    let (mut min_x, mut max_x, mut min_y, mut max_y) = (w, 0usize, h, 0usize);
    let (mut sx, mut sy, mut cnt) = (0.0f64, 0.0f64, 0usize);
    for y in 0..h {
        for x in 0..w {
            if alpha[y * w + x] >= thresh {
                min_x = min_x.min(x); max_x = max_x.max(x);
                min_y = min_y.min(y); max_y = max_y.max(y);
                sx += x as f64 + 0.5; sy += y as f64 + 0.5;
                cnt += 1;
            }
        }
    }
    if cnt < 16 { return vec![0.0; N]; }

    if min_x <= 2 && max_x + 3 >= w && (min_y <= 2 || max_y + 3 >= h) {
        let from_top = min_y <= 2;
        let mut raw = Vec::with_capacity(w);
        for x in 0..w {
            let mut edge_y = if from_top { 0.0f32 } else { (h - 1) as f32 };
            for y in 0..h {
                let yy = if from_top { h - 1 - y } else { y };
                if alpha[yy * w + x] >= thresh {
                    edge_y = yy as f32 + 0.5;
                    break;
                }
            }
            raw.push(edge_y);
        }
        let mut sig = resample_linear(&raw, N);
        detrend_linear(&mut sig);
        return sig;
    }

    // Sub-pixel bilinear outer-crossing radial extraction with 6-step bisection refinement.
    let (cx, cy) = ((sx / cnt as f64) as f32, (sy / cnt as f64) as f32);
    let max_r = ((w * w + h * h) as f32).sqrt() * 0.52;
    let steps = dmath::ceil(max_r * 2.0).max(16.0) as usize;
    let mut rad = Vec::with_capacity(N);
    for k in 0..N {
        let (sa, ca) = dmath::sin_cos((2.0 * core::f32::consts::PI) * (k as f32 / N as f32));
        let mut r_in = 0.0f32;
        for s in (1..=steps).rev() {
            let r = (s as f32) * 0.5;
            let (px, py) = (cx + ca * r, cy + sa * r);
            if px >= 0.5 && py >= 0.5 && px < w as f32 - 0.5 && py < h as f32 - 0.5
                && sample_alpha_bilinear(alpha, w, h, px, py) >= thresh
            {
                r_in = r;
                break;
            }
        }
        let (mut lo, mut hi) = (r_in, (r_in + 1.0).min(max_r));
        for _ in 0..6 {
            let mid = 0.5 * (lo + hi);
            let (px, py) = (cx + ca * mid, cy + sa * mid);
            let a = if px >= 0.5 && py >= 0.5 && px < w as f32 - 0.5 && py < h as f32 - 0.5 {
                sample_alpha_bilinear(alpha, w, h, px, py)
            } else {
                0.0
            };
            if a >= thresh { lo = mid; } else { hi = mid; }
        }
        rad.push(0.5 * (lo + hi));
    }
    remove_low_harmonics(&mut rad, 2);
    rad
}

fn resample_linear(src: &[f32], n: usize) -> Vec<f32> {
    if src.is_empty() { return vec![0.0; n]; }
    if src.len() == 1 { return vec![src[0]; n]; }
    let max_i = (src.len() - 1) as f32;
    (0..n)
        .map(|k| {
            let pos = (k as f32 / (n - 1).max(1) as f32) * max_i;
            let i0 = (dmath::floor(pos) as usize).min(src.len() - 1);
            let i1 = (i0 + 1).min(src.len() - 1);
            let frac = pos - i0 as f32;
            src[i0] * (1.0 - frac) + src[i1] * frac
        })
        .collect()
}

fn detrend_linear(sig: &mut [f32]) {
    let n = sig.len() as f64;
    if n < 2.0 { return; }
    let xm = (n - 1.0) * 0.5;
    let ym = sig.iter().map(|&v| v as f64).sum::<f64>() / n;
    let (mut num, mut den) = (0.0f64, 0.0f64);
    for (i, &v) in sig.iter().enumerate() {
        let dx = i as f64 - xm;
        num += dx * (v as f64 - ym);
        den += dx * dx;
    }
    let slope = if den > 1e-12 { num / den } else { 0.0 };
    for (i, v) in sig.iter_mut().enumerate() { *v -= (ym + slope * (i as f64 - xm)) as f32; }
}

fn remove_low_harmonics(sig: &mut [f32], max_k: usize) {
    let n = sig.len();
    if n < 8 { return; }
    let nf = n as f64;
    let mut rem = vec![0.0f64; n];
    for k in 0..=max_k {
        let (mut re, mut im) = (0.0f64, 0.0f64);
        for (i, &v) in sig.iter().enumerate() {
            let (s, c) = dmath::sin_cos_f64(2.0 * core::f64::consts::PI * (k * i) as f64 / nf);
            re += (v as f64) * c;
            im -= (v as f64) * s;
        }
        let scale = if k == 0 { 1.0 / nf } else { 2.0 / nf };
        let (ak, bk) = (re * scale, -im * scale);
        for (i, slot) in rem.iter_mut().enumerate() {
            let (s, c) = dmath::sin_cos_f64(2.0 * core::f64::consts::PI * (k * i) as f64 / nf);
            *slot += ak * c + bk * s;
        }
    }
    for (v, r) in sig.iter_mut().zip(rem) { *v -= r as f32; }
}

fn analyze_boundary_spectrum(sig: &[f32]) -> (f32, [f32; 3], u32, f32, f32) {
    let n = sig.len();
    if n < 16 { return (0.0, [0.0; 3], 0, 0.0, 0.0); }
    let rms = (sig.iter().map(|&v| (v as f64) * (v as f64)).sum::<f64>() / n as f64).sqrt() as f32;
    let (nf, k_lo, k_hi) = (n as f64, 3usize, n / 2);
    let mut powers = Vec::with_capacity(k_hi - k_lo + 1);
    let (mut octs, mut total_p, mut max_p) = ([0.0f64; 3], 0.0f64, 0.0f64);
    for k in k_lo..=k_hi {
        let (mut re, mut im) = (0.0f64, 0.0f64);
        for (i, &v) in sig.iter().enumerate() {
            let (s, c) = dmath::sin_cos_f64(2.0 * core::f64::consts::PI * (k * i) as f64 / nf);
            re += (v as f64) * c;
            im -= (v as f64) * s;
        }
        let p = (re * re + im * im) * (2.0 / (nf * nf));
        powers.push(p);
        total_p += p;
        max_p = max_p.max(p);
        if k <= 8 { octs[0] += p; } else if k <= 24 { octs[1] += p; } else { octs[2] += p; }
    }
    if total_p <= 1e-12 { return (rms, [0.0; 3], 0, 0.0, 0.0); }
    let mut ent = 0.0f64;
    for &p in &powers {
        if p > 1e-15 {
            let prob = p / total_p;
            ent -= prob * dmath::ln_f64(prob);
        }
    }
    let h_norm = (ent / dmath::ln_f64(powers.len() as f64).max(1e-9)).clamp(0.0, 1.0) as f32;
    let peak_ratio = (max_p / total_p).clamp(0.0, 1.0) as f32;
    let oct_f = [octs[0] as f32, octs[1] as f32, octs[2] as f32];
    let active = oct_f.iter().filter(|&&e| e >= 0.04).count() as u32;
    (rms, oct_f, active, h_norm, peak_ratio)
}

fn percentile(sorted: &[f32], q: f32) -> f32 {
    if sorted.is_empty() { return 0.0; }
    let idx = dmath::round((sorted.len() - 1) as f32 * q.clamp(0.0, 1.0)) as usize;
    sorted[idx.min(sorted.len() - 1)]
}

#[inline]
fn rn(v: f32, scale: f32) -> f64 {
    if !v.is_finite() { 0.0 } else { (dmath::round(v * scale) / scale) as f64 }
}

#[cfg(test)]
#[path = "contour_mode_tests.rs"]
mod tests;
