//! Real-time GPU optical frame analyzer (`optical_audit`) + 3D-projected portrait ROI audit
//! + ray-triangle camera line-of-sight occlusion detector.
//!
//! Strictly deterministic (`specula_core::dmath`, `#![forbid(unsafe_code)]`).

use std::collections::BTreeMap;

use specula_asset_ir::AssetIR;
use specula_core::dmath;
use specula_core::Json;
use specula_model::math3;

use crate::passes::diagnostic_board::RealtimeFrame;

/// Structured optical diagnosis extracted from a rendered Vulkan RGBA8 frame.
#[derive(Clone, Debug, Default)]
pub struct OpticalAuditReport {
    pub fg_pixel_pct: f32,
    pub fg_mean_luma: f32,
    pub fg_p10_luma: f32,
    pub fg_p90_luma: f32,
    pub dynamic_range_pct: f32,
    pub shadow_contrast_ratio: f32,
    pub highlight_clip_pct: f32,
    pub dark_hair_skin_edge_p99: f32,
    pub sclera_upper_shadow_ratio: Option<f32>,
    pub teeth_visible_pixel_pct: Option<f32>,
    pub forehead_warmth_rg: Option<f32>,
    pub midface_warmth_rg: Option<f32>,
    pub lower_third_warmth_rg: Option<f32>,
}

impl OpticalAuditReport {
    pub fn to_json(&self) -> Json {
        let mut fields = vec![
            ("fg_pixel_pct", Json::from(round2(self.fg_pixel_pct))),
            ("fg_mean_luma", Json::from(round2(self.fg_mean_luma))),
            ("fg_p10_luma", Json::from(round2(self.fg_p10_luma))),
            ("fg_p90_luma", Json::from(round2(self.fg_p90_luma))),
            ("dynamic_range_pct", Json::from(round2(self.dynamic_range_pct))),
            ("shadow_contrast_ratio", Json::from(round2(self.shadow_contrast_ratio))),
            ("highlight_clip_pct", Json::from(round2(self.highlight_clip_pct))),
            ("dark_hair_skin_edge_p99", Json::from(round2(self.dark_hair_skin_edge_p99))),
        ];
        if let Some(v) = self.sclera_upper_shadow_ratio {
            fields.push(("sclera_upper_shadow_ratio", Json::from(round2(v))));
        }
        if let Some(v) = self.teeth_visible_pixel_pct {
            fields.push(("teeth_visible_pixel_pct", Json::from(round2(v))));
        }
        if let Some(v) = self.forehead_warmth_rg {
            fields.push(("forehead_warmth_rg", Json::from(round2(v))));
        }
        if let Some(v) = self.midface_warmth_rg {
            fields.push(("midface_warmth_rg", Json::from(round2(v))));
        }
        if let Some(v) = self.lower_third_warmth_rg {
            fields.push(("lower_third_warmth_rg", Json::from(round2(v))));
        }
        Json::obj(fields)
    }
}

/// Audits any rendered Vulkan RGBA8 frame for lighting contrast, shadow depth, highlight clipping,
/// and hair-to-skin luminance edge harshness.
pub fn audit_realtime_frame(frame: RealtimeFrame<'_>) -> OpticalAuditReport {
    audit_frame_inner(frame, false, None)
}

/// Audits a centered portrait close-up RGBA8 frame.
pub fn audit_portrait_frame(frame: RealtimeFrame<'_>) -> OpticalAuditReport {
    audit_frame_inner(frame, true, None)
}

/// Audits a rendered portrait frame using exact 3D camera projection of facial landmarks
/// (`head.eye_l.*`, `head.mouth.*`) — eliminates guessed pixel bands & survivorship bias!
pub fn audit_projected_portrait(
    frame: RealtimeFrame<'_>,
    cam_pos: [f32; 3],
    cam_target: [f32; 3],
    fov_y_deg: f32,
    landmarks: &BTreeMap<String, [f32; 3]>,
) -> OpticalAuditReport {
    audit_frame_inner(frame, true, Some((cam_pos, cam_target, fov_y_deg, landmarks)))
}

/// Casts a deterministic 5-ray bundle from `cam_pos` to a sphere of `target_radius_m` around
/// `target_pos` against `posed_pos` triangles, returning the percentage (`0..100`) of rays
/// occluded by nearer geometry (`t < dist - clearance_m`). Catches arm/torso-blocked cameras!
pub fn check_camera_visibility(
    asset: &AssetIR,
    posed_pos: &[[f32; 3]],
    cam_pos: [f32; 3],
    target_pos: [f32; 3],
    clearance_m: f32,
) -> f32 {
    let dir_c = math3::sub(target_pos, cam_pos);
    let dist_c = math3::length(dir_c);
    if dist_c < 1e-4 {
        return 0.0;
    }
    let fwd = math3::scale(dir_c, 1.0 / dist_c);
    let up_ref = if fwd[1].abs() > 0.95 { [1.0, 0.0, 0.0] } else { [0.0, 1.0, 0.0] };
    let right = math3::normalize(math3::cross(fwd, up_ref));
    let up = math3::cross(right, fwd);
    let off = (clearance_m * 0.65).clamp(0.01, 0.04);
    let targets = [
        target_pos,
        math3::add(target_pos, math3::scale(right, off)),
        math3::add(target_pos, math3::scale(right, -off)),
        math3::add(target_pos, math3::scale(up, off)),
        math3::add(target_pos, math3::scale(up, -off)),
    ];
    let tris: &[[u32; 3]] = asset.geometry.indices.as_chunks::<3>().0;
    let mut blocked = 0u32;
    for tgt in targets {
        let rv = math3::sub(tgt, cam_pos);
        let rlen = math3::length(rv);
        let rd = math3::scale(rv, 1.0 / rlen.max(1e-5));
        let max_t = (rlen - clearance_m).max(0.02);
        let mut hit = false;
        for &t in tris {
            let (a, b, c) = (t[0] as usize, t[1] as usize, t[2] as usize);
            if a >= posed_pos.len() || b >= posed_pos.len() || c >= posed_pos.len() { continue; }
            if let Some(th) = ray_tri(cam_pos, rd, posed_pos[a], posed_pos[b], posed_pos[c]) {
                if th > 0.02 && th < max_t {
                    hit = true;
                    break;
                }
            }
        }
        if hit {
            blocked += 1;
        }
    }
    (blocked as f32 / targets.len() as f32) * 100.0
}

fn ray_tri(o: [f32; 3], d: [f32; 3], v0: [f32; 3], v1: [f32; 3], v2: [f32; 3]) -> Option<f32> {
    let e1 = math3::sub(v1, v0);
    let e2 = math3::sub(v2, v0);
    let p = math3::cross(d, e2);
    let det = math3::dot(e1, p);
    if det.abs() < 1e-8 {
        return None;
    }
    let inv = 1.0 / det;
    let tv = math3::sub(o, v0);
    let u = math3::dot(tv, p) * inv;
    if !(0.0..=1.0).contains(&u) {
        return None;
    }
    let q = math3::cross(tv, e1);
    let v = math3::dot(d, q) * inv;
    if v < 0.0 || u + v > 1.0 {
        return None;
    }
    let t = math3::dot(e2, q) * inv;
    if t > 0.0 { Some(t) } else { None }
}

type ProjCtx<'a> = ([f32; 3], [f32; 3], f32, &'a BTreeMap<String, [f32; 3]>);

fn project_pt(p: [f32; 3], eye: [f32; 3], target: [f32; 3], fov_y_deg: f32, w: usize, h: usize) -> Option<(usize, usize)> {
    let fwd = math3::normalize(math3::sub(target, eye));
    let right = math3::normalize(math3::cross(fwd, [0.0, 1.0, 0.0]));
    let up = math3::cross(right, fwd);
    let rel = math3::sub(p, eye);
    let z = math3::dot(rel, fwd);
    if z <= 0.02 {
        return None;
    }
    let x = math3::dot(rel, right);
    let y = math3::dot(rel, up);
    let half_rad = (fov_y_deg * 0.5).to_radians();
    let (sh, ch) = dmath::sin_cos(half_rad);
    let tan_h = (sh / ch.max(1e-5)).max(1e-4);
    let aspect = (w as f32) / (h.max(1) as f32);
    let ndc_x = x / (z * tan_h * aspect);
    let ndc_y = y / (z * tan_h);
    let px = dmath::round((ndc_x * 0.5 + 0.5) * (w as f32 - 1.0));
    let py = dmath::round((0.5 - ndc_y * 0.5) * (h as f32 - 1.0));
    if px >= 0.0 && py >= 0.0 && (px as usize) < w && (py as usize) < h {
        Some((px as usize, py as usize))
    } else {
        None
    }
}

fn audit_frame_inner(frame: RealtimeFrame<'_>, is_portrait: bool, proj: Option<ProjCtx<'_>>) -> OpticalAuditReport {
    let w = frame.width as usize;
    let h = frame.height as usize;
    if w < 8 || h < 8 || frame.rgba.len() < w * h * 4 {
        return OpticalAuditReport::default();
    }

    let sample_rgb = |x: usize, y: usize| -> [f32; 3] {
        let i = (y * w + x) * 4;
        [frame.rgba[i] as f32, frame.rgba[i + 1] as f32, frame.rgba[i + 2] as f32]
    };
    let mut is_fg = vec![false; w * h];
    let mut lumas = Vec::with_capacity((w * h) / 3);
    let mut sum_luma = 0.0f64;
    let mut clipped = 0u64;
    let mut fg_y_min = h;
    let mut fg_y_max = 0usize;
    let mut fg_x_min = w;
    let mut fg_x_max = 0usize;

    for y in 0..h {
        let bl = sample_rgb(1, y);
        let br = sample_rgb(w - 2, y);
        let bg = [0.5 * (bl[0] + br[0]), 0.5 * (bl[1] + br[1]), 0.5 * (bl[2] + br[2])];
        for x in 0..w {
            let rgb = sample_rgb(x, y);
            let db = (rgb[0] - bg[0]).abs() + (rgb[1] - bg[1]).abs() + (rgb[2] - bg[2]).abs();
            if db > 18.0 {
                let idx = y * w + x;
                is_fg[idx] = true;
                let l = luma(rgb);
                lumas.push(l);
                sum_luma += l as f64;
                if l >= 248.0 {
                    clipped += 1;
                }
                fg_y_min = fg_y_min.min(y);
                fg_y_max = fg_y_max.max(y);
                fg_x_min = fg_x_min.min(x);
                fg_x_max = fg_x_max.max(x);
            }
        }
    }
    if lumas.len() < 32 {
        return OpticalAuditReport::default();
    }

    let fg_count = lumas.len() as f32;
    let fg_mean_luma = (sum_luma / lumas.len() as f64) as f32;
    lumas.sort_by(|a, b| a.total_cmp(b));
    let p05 = percentile(&lumas, 0.05);
    let p10 = percentile(&lumas, 0.10);
    let p90 = percentile(&lumas, 0.90);
    let p95 = percentile(&lumas, 0.95);

    let mut hair_skin_steps = Vec::new();
    for y in 1..h - 1 {
        for x in 1..w - 1 {
            let idx = y * w + x;
            if !is_fg[idx] || !is_fg[idx + 1] || !is_fg[idx + w] {
                continue;
            }
            let l0 = luma(sample_rgb(x, y));
            for (nx, ny) in [(x + 1, y), (x, y + 1)] {
                let l1 = luma(sample_rgb(nx, ny));
                let lo = l0.min(l1);
                let hi = l0.max(l1);
                if lo < 58.0 && hi > 92.0 {
                    hair_skin_steps.push(hi - lo);
                }
            }
        }
    }
    hair_skin_steps.sort_by(|a, b| a.total_cmp(b));
    let dark_hair_skin_edge_p99 = percentile(&hair_skin_steps, 0.99);

    let mut rep = OpticalAuditReport {
        fg_pixel_pct: (fg_count / (w * h) as f32) * 100.0,
        fg_mean_luma,
        fg_p10_luma: p10,
        fg_p90_luma: p90,
        dynamic_range_pct: ((p95 - p05) / 255.0) * 100.0,
        shadow_contrast_ratio: p90 / p10.max(4.0),
        highlight_clip_pct: (clipped as f32 / fg_count) * 100.0,
        dark_hair_skin_edge_p99,
        ..OpticalAuditReport::default()
    };

    if is_portrait && fg_y_max > fg_y_min + 20 && fg_x_max > fg_x_min + 20 {
        // 1. Exact 3D-projected eye & mouth pixel ROIs (eliminates survivorship bias!).
        if let Some((eye, target, fov, lm)) = proj {
            if let (Some(&ei), Some(&eo), Some(&eu), Some(&el)) = (
                lm.get("head.eye_l.inner"),
                lm.get("head.eye_l.outer"),
                lm.get("head.eye_l.upper"),
                lm.get("head.eye_l.lower"),
            ) {
                if let (Some((x0, _)), Some((x1, _)), Some((_, y0)), Some((_, y1))) = (
                    project_pt(ei, eye, target, fov, w, h),
                    project_pt(eo, eye, target, fov, w, h),
                    project_pt(eu, eye, target, fov, w, h),
                    project_pt(el, eye, target, fov, w, h),
                ) {
                    let (xa, xb) = (x0.min(x1), x0.max(x1));
                    let (ya, yb) = (y0.min(y1), y0.max(y1));
                    if yb >= ya + 3 && xb > xa + 2 {
                        let cut = ya + ((yb - ya) / 3).max(1);
                        let (mut ts, mut tn, mut ms, mut mn) = (0.0f64, 0u32, 0.0f64, 0u32);
                        for y in ya..=yb {
                            for x in xa..=xb {
                                let rgb = sample_rgb(x, y);
                                let max_c = rgb[0].max(rgb[1]).max(rgb[2]);
                                let min_c = rgb[0].min(rgb[1]).min(rgb[2]);
                                let sat = if max_c > 1.0 { (max_c - min_c) / max_c } else { 0.0 };
                                let l = luma(rgb);
                                // Low-saturation eyeball pixels down to shadowed luma 42 (no >=120 bias!).
                                if l >= 42.0 && sat <= 0.24 {
                                    if y <= cut { ts += l as f64; tn += 1; } else { ms += l as f64; mn += 1; }
                                }
                            }
                        }
                        if tn > 0 && mn > 0 {
                            let tm = (ts / tn as f64) as f32;
                            let mm = (ms / mn as f64) as f32;
                            if mm > 10.0 {
                                rep.sclera_upper_shadow_ratio = Some(tm / mm);
                            }
                        }
                    }
                }
            }
            if let (Some(&cl), Some(&cr), Some(&ul), Some(&men)) = (
                lm.get("head.mouth.corner_l"),
                lm.get("head.mouth.corner_r"),
                lm.get("head.mouth.upper_mid"),
                lm.get("head.face.menton"),
            ) {
                if let (Some((x0, _)), Some((x1, _)), Some((_, y0)), Some((_, y1))) = (
                    project_pt(cl, eye, target, fov, w, h),
                    project_pt(cr, eye, target, fov, w, h),
                    project_pt(ul, eye, target, fov, w, h),
                    project_pt(men, eye, target, fov, w, h),
                ) {
                    let (xa, xb) = (x0.min(x1), x0.max(x1));
                    let (ya, yb) = (y0.min(y1), y0.max(y1));
                    let area = ((xb - xa + 1) * (yb - ya + 1)) as f32;
                    if area > 20.0 {
                        let mut teeth_px = 0u32;
                        for y in ya..=yb {
                            for x in xa..=xb {
                                let rgb = sample_rgb(x, y);
                                let max_c = rgb[0].max(rgb[1]).max(rgb[2]);
                                let min_c = rgb[0].min(rgb[1]).min(rgb[2]);
                                let sat = if max_c > 1.0 { (max_c - min_c) / max_c } else { 0.0 };
                                // Bright neutral enamel pixels inside the projected mouth box.
                                if luma(rgb) >= 135.0 && sat <= 0.22 {
                                    teeth_px += 1;
                                }
                            }
                        }
                        rep.teeth_visible_pixel_pct = Some((teeth_px as f32 / area) * 100.0);
                    }
                }
            }
        }

        // 2. Three-zone facial skin chroma warmth `(R - G)` on skin-toned pixels.
        let fh = (fg_y_max - fg_y_min) as f32;
        let fw = (fg_x_max - fg_x_min) as f32;
        let ex_lo = fg_x_min + dmath::round(fw * 0.22) as usize;
        let ex_hi = (fg_x_min + dmath::round(fw * 0.78) as usize).min(w - 1);
        let zone_rg = |f_lo: f32, f_hi: f32| -> Option<f32> {
            let y0 = fg_y_min + dmath::round(fh * f_lo) as usize;
            let y1 = (fg_y_min + dmath::round(fh * f_hi) as usize).min(h - 1);
            let mut sum = 0.0f64;
            let mut cnt = 0u32;
            for y in y0..=y1 {
                for x in ex_lo..=ex_hi {
                    if !is_fg[y * w + x] { continue; }
                    let rgb = sample_rgb(x, y);
                    let l = luma(rgb);
                    if (75.0..=235.0).contains(&l) && rgb[0] > rgb[1] + 6.0 && rgb[1] > rgb[2] + 4.0 {
                        sum += (rgb[0] - rgb[1]) as f64;
                        cnt += 1;
                    }
                }
            }
            if cnt >= 24 { Some((sum / cnt as f64) as f32) } else { None }
        };
        rep.forehead_warmth_rg = zone_rg(0.20, 0.36);
        rep.midface_warmth_rg = zone_rg(0.45, 0.65);
        rep.lower_third_warmth_rg = zone_rg(0.68, 0.85);
    }

    rep
}

#[inline]
fn luma(rgb: [f32; 3]) -> f32 {
    0.2126 * rgb[0] + 0.7152 * rgb[1] + 0.0722 * rgb[2]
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
