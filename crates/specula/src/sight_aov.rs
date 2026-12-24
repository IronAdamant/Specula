//! Worker-side AOV plausibility auditor and contact-sheet composer (`sight_aov`).
//!
//! Operates strictly on in-memory RGBA8/ID slices captured from a frozen scene snapshot.
//! Zero GPU calls, zero disk I/O, zero PNG encoding — pure deterministic math.

use specula_core::math::Vec3;
use specula_core::Json;

/// Canonical AOV channel names supported by `sight_aov_bundle`.
pub const AOV_CHANNELS: [&str; 10] = [
    "pbr", "geo_clay", "clay", "geo_normals", "normals", "albedo", "albedo_no_alpha", "orm", "diffuse_sss", "specular",
];

/// Input RGBA8 / ID slices for an AOV bundle plausibility audit.
#[derive(Clone, Copy, Debug, Default)]
pub struct AovBundleInput<'a> {
    pub width: u32,
    pub height: u32,
    pub pbr: Option<&'a [u8]>,
    pub geo_clay: Option<&'a [u8]>,
    pub clay: Option<&'a [u8]>,
    pub geo_normals: Option<&'a [u8]>,
    pub normals: Option<&'a [u8]>,
    pub albedo: Option<&'a [u8]>,
    pub albedo_no_alpha: Option<&'a [u8]>,
    pub orm: Option<&'a [u8]>,
    pub diffuse_sss: Option<&'a [u8]>,
    pub specular: Option<&'a [u8]>,
    pub mask_ids: Option<&'a [u32]>,
}

/// Structured physical plausibility audit over an AOV bundle.
#[derive(Clone, Debug, PartialEq)]
pub struct AovPlausibilityReport {
    pub foreground_px: u64,
    pub albedo_luma_mean: f32,
    pub albedo_luma_p05: f32,
    pub albedo_luma_p95: f32,
    pub albedo_energy_clipped_pct: f32,
    pub orm_ao_mean: f32,
    pub orm_rough_mean: f32,
    pub orm_rough_std: f32,
    pub orm_metal_mean: f32,
    pub normal_map_delta_mean: f32,
    pub normal_map_delta_p95: f32,
    pub flipped_normal_pct: f32,
    pub clay_lit_silhouette_iou: f32,
    pub diffuse_vs_spec_energy_ratio: f32,
    pub preset: Option<String>,
    pub passed: bool,
    pub warnings: Vec<String>,
    pub failures: Vec<String>,
}

impl AovPlausibilityReport {
    /// Serializes this plausibility audit into deterministic JSON.
    pub fn to_json(&self) -> Json {
        let mut obj = Json::obj([
            ("foreground_px", Json::from(self.foreground_px)),
            ("albedo_luma_mean", Json::from(round4(self.albedo_luma_mean))),
            ("albedo_luma_p05", Json::from(round4(self.albedo_luma_p05))),
            ("albedo_luma_p95", Json::from(round4(self.albedo_luma_p95))),
            ("albedo_energy_clipped_pct", Json::from(round3(self.albedo_energy_clipped_pct))),
            ("orm_ao_mean", Json::from(round4(self.orm_ao_mean))),
            ("orm_rough_mean", Json::from(round4(self.orm_rough_mean))),
            ("orm_rough_std", Json::from(round4(self.orm_rough_std))),
            ("orm_metal_mean", Json::from(round4(self.orm_metal_mean))),
            ("normal_map_delta_mean", Json::from(round3(self.normal_map_delta_mean))),
            ("normal_map_delta_p95", Json::from(round3(self.normal_map_delta_p95))),
            ("flipped_normal_pct", Json::from(round3(self.flipped_normal_pct))),
            ("clay_lit_silhouette_iou", Json::from(round4(self.clay_lit_silhouette_iou))),
            ("diffuse_vs_spec_energy_ratio", Json::from(round3(self.diffuse_vs_spec_energy_ratio))),
            ("passed", Json::from(self.passed)),
            ("warnings", Json::arr(self.warnings.iter().map(|s| Json::from(s.as_str())))),
            ("failures", Json::arr(self.failures.iter().map(|s| Json::from(s.as_str())))),
        ]);
        if let Some(ref p) = self.preset {
            obj.set("preset", Json::from(p.as_str()));
        }
        obj
    }
}

/// Runs domain-general physical plausibility checks across the supplied AOV buffers.
/// When `preset == Some("human_portrait")`, adds opt-in portrait skin/roughness/SSS range checks.
pub fn audit_aov_bundle(input: &AovBundleInput<'_>, preset: Option<&str>) -> AovPlausibilityReport {
    let n_px = (input.width as usize).saturating_mul(input.height as usize);
    let min_bytes = n_px.saturating_mul(4);
    let (pbr, geo_clay, clay) = (slice_ok(input.pbr, min_bytes), slice_ok(input.geo_clay, min_bytes), slice_ok(input.clay, min_bytes));
    let (geo_normals, normals) = (slice_ok(input.geo_normals, min_bytes), slice_ok(input.normals, min_bytes));
    let albedo_no_alpha = slice_ok(input.albedo_no_alpha, min_bytes);
    let (albedo, orm) = (slice_ok(input.albedo, min_bytes).or(albedo_no_alpha), slice_ok(input.orm, min_bytes));
    let (diffuse_sss, specular) = (slice_ok(input.diffuse_sss, min_bytes), slice_ok(input.specular, min_bytes));
    let mask_ids = input.mask_ids.filter(|m| m.len() >= n_px);

    let fg_ref = geo_clay.or(clay).or(albedo).or(albedo_no_alpha).or(orm).or(geo_normals).or(normals).or(pbr);
    let fg_indices: Vec<usize> = (0..n_px)
        .filter(|&i| mask_ids.map_or_else(|| fg_ref.is_some_and(|b| !is_form_bg(rgba_at(b, i))), |ids| ids[i] != 0))
        .collect();
    let fg = fg_indices.len() as u64;
    let (mut warnings, mut failures) = (Vec::new(), Vec::new());

    // 1. Albedo energy conservation audit (sRGB RGBA8 -> linear Rec.709 luma).
    let (mut alb_mean, mut alb_p05, mut alb_p95, mut alb_clip) = (0.0, 0.0, 0.0, 0.0);
    if let (Some(buf), true) = (albedo, fg > 0) {
        let mut lumas = Vec::with_capacity(fg_indices.len());
        let (mut sum, mut clipped) = (0.0f64, 0u64);
        for &i in &fg_indices {
            let l = linear_luma(rgba_at(buf, i));
            lumas.push(l);
            sum += f64::from(l);
            if !(0.015..=0.92).contains(&l) {
                clipped += 1;
            }
        }
        alb_mean = (sum / fg as f64) as f32;
        alb_p05 = percentile(&mut lumas, 0.05);
        alb_p95 = percentile(&mut lumas, 0.95);
        alb_clip = (clipped as f64 * 100.0 / fg as f64) as f32;
        if alb_clip > 15.0 {
            failures.push(format!("albedo energy out of [0.015, 0.92] on {alb_clip:.1}% of foreground pixels"));
        } else if alb_clip > 5.0 {
            warnings.push(format!("albedo energy out of [0.015, 0.92] on {alb_clip:.1}% of foreground pixels"));
        }
        if alb_p95 > 0.92 {
            failures.push(format!("albedo p95 linear luminance {alb_p95:.3} exceeds physical 0.92 ceiling"));
        }
    }

    // 2. ORM packed channel audit (`form_orm` writes linear R=ao, G=rough, B=metal in 0..255).
    let (mut orm_ao, mut orm_r, mut orm_r_std, mut orm_m) = (0.0, 0.0, 0.0, 0.0);
    if let (Some(buf), true) = (orm, fg > 0) {
        let (mut s_ao, mut s_r, mut s_r2, mut s_m) = (0.0f64, 0.0f64, 0.0f64, 0.0f64);
        for &i in &fg_indices {
            let px = rgba_at(buf, i);
            let (ao, r, m) = (f64::from(px[0]) / 255.0, f64::from(px[1]) / 255.0, f64::from(px[2]) / 255.0);
            s_ao += ao;
            s_r += r;
            s_r2 += r * r;
            s_m += m;
        }
        let inv = 1.0 / fg as f64;
        orm_ao = (s_ao * inv) as f32;
        let rm = s_r * inv;
        orm_r = rm as f32;
        orm_r_std = (s_r2 * inv - rm * rm).max(0.0).sqrt() as f32;
        orm_m = (s_m * inv) as f32;
        if fg >= 16 && orm_r_std < 0.005 {
            let msg = format!("flat constant roughness detected (std={orm_r_std:.4}, mean={orm_r:.3})");
            if preset == Some("human_portrait") {
                failures.push(msg);
            } else {
                warnings.push(msg);
            }
        }
        if orm_ao < 0.15 {
            warnings.push(format!("very dark cavity AO mean ({orm_ao:.3})"));
        }
    }

    // 3. Normal-map angular delta (`geo_normals` vs `normals`) & red backface stain (`geo_clay`/`clay`).
    let (mut n_mean, mut n_p95) = (0.0, 0.0);
    if let (Some(gn), Some(sn), true) = (geo_normals, normals, fg > 0) {
        let mut deltas = Vec::with_capacity(fg_indices.len());
        let mut sum = 0.0f64;
        for &i in &fg_indices {
            let deg = decode_normal(rgba_at(gn, i)).dot(decode_normal(rgba_at(sn, i))).clamp(-1.0, 1.0).acos().to_degrees();
            deltas.push(deg);
            sum += f64::from(deg);
        }
        n_mean = (sum / fg as f64) as f32;
        n_p95 = percentile(&mut deltas, 0.95);
        if n_p95 > 55.0 {
            warnings.push(format!("extreme normal-map perturbation (p95={n_p95:.1} deg)"));
        }
    }

    let mut flipped_pct = 0.0f32;
    if let (Some(clay_buf), true) = (geo_clay.or(clay), fg > 0) {
        let red_px = fg_indices.iter().filter(|&&i| is_backface_red_stain(rgba_at(clay_buf, i))).count() as u64;
        flipped_pct = (red_px as f64 * 100.0 / fg as f64) as f32;
        if flipped_pct > 2.0 {
            failures.push(format!("inside-out / flipped normals on {flipped_pct:.1}% of foreground pixels"));
        } else if flipped_pct > 0.25 {
            warnings.push(format!("flipped normals detected on {flipped_pct:.2}% of foreground pixels"));
        }
    }

    // 4. Clay vs PBR silhouette IoU (flags vanishing alpha/hair cards or cull mismatch).
    let mut iou = 1.0f32;
    if let (Some(pbr_buf), Some(clay_buf), true) = (pbr, clay.or(geo_clay), n_px > 0) {
        let pbr_bg = estimate_bg_color(pbr_buf, input.width, input.height);
        let (mut inter, mut uni) = (0u64, 0u64);
        for i in 0..n_px {
            let c_fg = !is_form_bg(rgba_at(clay_buf, i));
            let p_px = rgba_at(pbr_buf, i);
            let p_fg = !is_form_bg(p_px) && !near_rgb(p_px, pbr_bg, 8);
            inter += u64::from(c_fg && p_fg);
            uni += u64::from(c_fg || p_fg);
        }
        if uni > 0 {
            iou = (inter as f64 / uni as f64) as f32;
            if uni >= 16 && iou < 0.75 {
                failures.push(format!("clay vs lit silhouette IoU {iou:.3} < 0.75 (vanishing alpha/hair cards or cull mismatch)"));
            } else if uni >= 16 && iou < 0.90 {
                warnings.push(format!("clay vs lit silhouette IoU {iou:.3} < 0.90"));
            }
        }
    }

    // 5. Diffuse+SSS vs Specular energy balance.
    let mut diff_spec_ratio = 0.0f32;
    if let (Some(diff_buf), Some(spec_buf), true) = (diffuse_sss, specular, fg > 0) {
        let s_diff: f64 = fg_indices.iter().map(|&i| f64::from(linear_luma(rgba_at(diff_buf, i)))).sum();
        let s_spec: f64 = fg_indices.iter().map(|&i| f64::from(linear_luma(rgba_at(spec_buf, i)))).sum();
        diff_spec_ratio = if s_spec > 1e-6 { (s_diff / s_spec) as f32 } else if s_diff > 1e-6 { 999.0 } else { 0.0 };
        if s_diff > 1e-4 && diff_spec_ratio < 0.15 {
            warnings.push(format!("specular dominates diffuse/SSS (ratio={diff_spec_ratio:.2})"));
        }
    }

    // 6. Optional opt-in domain preset checks (`"human_portrait"`).
    if preset == Some("human_portrait") && fg > 0 {
        if albedo.is_some() && !(0.04..=0.75).contains(&alb_mean) {
            warnings.push(format!("human_portrait albedo mean {alb_mean:.3} outside [0.04, 0.75]"));
        }
        if orm.is_some() && !(0.25..=0.85).contains(&orm_r) {
            warnings.push(format!("human_portrait roughness mean {orm_r:.3} outside [0.25, 0.85]"));
        }
        if diffuse_sss.is_some() && specular.is_some() && diff_spec_ratio > 0.0 && diff_spec_ratio < 0.5 {
            warnings.push(format!("human_portrait diffuse/specular ratio {diff_spec_ratio:.2} < 0.50"));
        }
    }

    AovPlausibilityReport {
        foreground_px: fg,
        albedo_luma_mean: alb_mean,
        albedo_luma_p05: alb_p05,
        albedo_luma_p95: alb_p95,
        albedo_energy_clipped_pct: alb_clip,
        orm_ao_mean: orm_ao,
        orm_rough_mean: orm_r,
        orm_rough_std: orm_r_std,
        orm_metal_mean: orm_m,
        normal_map_delta_mean: n_mean,
        normal_map_delta_p95: n_p95,
        flipped_normal_pct: flipped_pct,
        clay_lit_silhouette_iou: iou,
        diffuse_vs_spec_energy_ratio: diff_spec_ratio,
        preset: preset.map(str::to_owned),
        passed: failures.is_empty(),
        warnings,
        failures,
    }
}

/// Composes equal-sized RGBA8 AOV tiles into a compact grid contact sheet with 2 px dark borders.
/// Pure CPU buffer copy; returns `(out_w, out_h, rgba)` ready for worker-side PNG encoding.
pub fn compose_aov_strip(tiles: &[(&str, &[u8])], tile_w: u32, tile_h: u32) -> (u32, u32, Vec<u8>) {
    if tiles.is_empty() || tile_w == 0 || tile_h == 0 {
        return (0, 0, Vec::new());
    }
    let count = tiles.len() as u32;
    let cols = if count <= 4 { count } else { (count as f32).sqrt().ceil() as u32 };
    let rows = count.div_ceil(cols);
    let pad = 2u32;
    let (out_w, out_h) = (cols * tile_w + cols.saturating_sub(1) * pad, rows * tile_h + rows.saturating_sub(1) * pad);
    let mut out = vec![0u8; (out_w as usize) * (out_h as usize) * 4];
    for px in out.as_chunks_mut::<4>().0 {
        px.copy_from_slice(&[18, 18, 22, 255]);
    }
    let tile_bytes = (tile_w as usize) * (tile_h as usize) * 4;
    let row_bytes = (tile_w as usize) * 4;
    for (idx, (_, src)) in tiles.iter().enumerate() {
        if src.len() < tile_bytes {
            continue;
        }
        let ox = (((idx as u32) % cols) * (tile_w + pad)) as usize;
        let oy = (((idx as u32) / cols) * (tile_h + pad)) as usize;
        for y in 0..tile_h as usize {
            let dst_off = ((oy + y) * out_w as usize + ox) * 4;
            out[dst_off..dst_off + row_bytes].copy_from_slice(&src[y * row_bytes..(y + 1) * row_bytes]);
        }
    }
    (out_w, out_h, out)
}

fn slice_ok(buf: Option<&[u8]>, min_bytes: usize) -> Option<&[u8]> {
    buf.filter(|b| b.len() >= min_bytes)
}

fn rgba_at(buf: &[u8], idx: usize) -> [u8; 4] {
    let o = idx * 4;
    [buf[o], buf[o + 1], buf[o + 2], buf[o + 3]]
}

fn is_form_bg(px: [u8; 4]) -> bool {
    px[3] == 0 || (px[0].abs_diff(23) <= 3 && px[1].abs_diff(23) <= 3 && px[2].abs_diff(26) <= 3)
}

fn near_rgb(px: [u8; 4], bg: [u8; 3], tol: u8) -> bool {
    px[0].abs_diff(bg[0]) <= tol && px[1].abs_diff(bg[1]) <= tol && px[2].abs_diff(bg[2]) <= tol
}

fn estimate_bg_color(buf: &[u8], w: u32, h: u32) -> [u8; 3] {
    if w == 0 || h == 0 {
        return [23, 23, 26];
    }
    let cs = [rgba_at(buf, 0), rgba_at(buf, (w - 1) as usize), rgba_at(buf, ((h - 1) * w) as usize), rgba_at(buf, (h * w - 1) as usize)];
    let avg = |c: usize| ((u16::from(cs[0][c]) + u16::from(cs[1][c]) + u16::from(cs[2][c]) + u16::from(cs[3][c])) / 4) as u8;
    [avg(0), avg(1), avg(2)]
}

fn srgb_u8_to_linear(v: u8) -> f32 {
    let s = f32::from(v) / 255.0;
    if s <= 0.04045 { s / 12.92 } else { ((s + 0.055) / 1.055).powf(2.4) }
}

fn linear_luma(px: [u8; 4]) -> f32 {
    0.2126 * srgb_u8_to_linear(px[0]) + 0.7152 * srgb_u8_to_linear(px[1]) + 0.0722 * srgb_u8_to_linear(px[2])
}

fn decode_normal(px: [u8; 4]) -> Vec3 {
    Vec3::new(f32::from(px[0]) / 255.0 * 2.0 - 1.0, f32::from(px[1]) / 255.0 * 2.0 - 1.0, f32::from(px[2]) / 255.0 * 2.0 - 1.0).normalize()
}

fn is_backface_red_stain(px: [u8; 4]) -> bool {
    let (r, g, b) = (srgb_u8_to_linear(px[0]), srgb_u8_to_linear(px[1]), srgb_u8_to_linear(px[2]));
    r > 0.02 && r > g * 2.2 && r > b * 2.5
}

fn percentile(vals: &mut [f32], q: f32) -> f32 {
    if vals.is_empty() {
        return 0.0;
    }
    vals.sort_by(|a, b| a.total_cmp(b));
    vals[(((vals.len() - 1) as f32 * q.clamp(0.0, 1.0)).round() as usize).min(vals.len() - 1)]
}

fn round3(v: f32) -> f64 { (f64::from(v) * 1e3).round() / 1e3 }
fn round4(v: f32) -> f64 { (f64::from(v) * 1e4).round() / 1e4 }

#[cfg(test)]
mod tests {
    use super::*;

    fn make_tile(w: u32, h: u32, bg: [u8; 4], fg: impl Fn(u32, u32) -> [u8; 4]) -> Vec<u8> {
        let mut out = Vec::with_capacity((w * h * 4) as usize);
        for y in 0..h {
            for x in 0..w {
                out.extend_from_slice(&if (2..w - 2).contains(&x) && (2..h - 2).contains(&y) { fg(x, y) } else { bg });
            }
        }
        out
    }

    #[test]
    fn plausible_energy_conserving_bundle_passes() {
        let (w, h, bg) = (16, 16, [23, 23, 26, 255]);
        let pbr = make_tile(w, h, bg, |_, _| [140, 120, 105, 255]);
        let clay = make_tile(w, h, bg, |_, _| [165, 150, 138, 255]);
        let albedo = make_tile(w, h, bg, |x, _| [135 + (x as u8 % 10), 110, 95, 255]);
        let orm = make_tile(w, h, bg, |x, y| [210, 100 + ((x + y) as u8 * 4), 10, 255]);
        let gn = make_tile(w, h, bg, |_, _| [128, 128, 255, 255]);
        let sn = make_tile(w, h, bg, |_, _| [145, 128, 250, 255]);
        let diff = make_tile(w, h, bg, |_, _| [150, 120, 105, 255]);
        let spec = make_tile(w, h, bg, |_, _| [50, 50, 50, 255]);
        let rep = audit_aov_bundle(&AovBundleInput {
            width: w, height: h, pbr: Some(&pbr), geo_clay: Some(&clay), clay: Some(&clay),
            geo_normals: Some(&gn), normals: Some(&sn), albedo: Some(&albedo), albedo_no_alpha: None, orm: Some(&orm),
            diffuse_sss: Some(&diff), specular: Some(&spec), mask_ids: None,
        }, None);
        assert!(rep.passed, "failures={:?}", rep.failures);
        assert_eq!(rep.foreground_px, 144);
        assert!((rep.clay_lit_silhouette_iou - 1.0).abs() < 1e-4 && rep.diffuse_vs_spec_energy_ratio > 2.0);
    }

    #[test]
    fn flat_roughness_clipped_albedo_and_vanishing_silhouette_fail() {
        let (w, h, bg) = (16, 16, [23, 23, 26, 255]);
        let pbr = make_tile(w, h, bg, |x, _| if x < 8 { [130, 110, 100, 255] } else { bg });
        let clay = make_tile(w, h, bg, |_, _| [165, 150, 138, 255]);
        let albedo = make_tile(w, h, bg, |_, _| [255, 255, 255, 255]);
        let orm = make_tile(w, h, bg, |_, _| [220, 128, 0, 255]);
        let rep = audit_aov_bundle(&AovBundleInput {
            width: w, height: h, pbr: Some(&pbr), geo_clay: Some(&clay), clay: Some(&clay),
            albedo: Some(&albedo), orm: Some(&orm), ..Default::default()
        }, None);
        assert!(!rep.passed);
        assert!(rep.failures.iter().any(|f| f.contains("albedo")));
        assert!(rep.warnings.iter().any(|w| w.contains("roughness")));
        assert!(rep.failures.iter().any(|f| f.contains("IoU")));

        let rep_portrait = audit_aov_bundle(&AovBundleInput {
            width: w, height: h, pbr: Some(&pbr), geo_clay: Some(&clay), clay: Some(&clay),
            albedo: Some(&albedo), orm: Some(&orm), ..Default::default()
        }, Some("human_portrait"));
        assert!(!rep_portrait.passed && rep_portrait.failures.iter().any(|f| f.contains("roughness")));

        // Clean untextured hard-surface asset with constant roughness passes with a warning.
        let ok_pbr = make_tile(w, h, bg, |_, _| [130, 120, 110, 255]);
        let ok_alb = make_tile(w, h, bg, |_, _| [130, 120, 110, 255]);
        let rep_hs = audit_aov_bundle(&AovBundleInput {
            width: w, height: h, pbr: Some(&ok_pbr), geo_clay: Some(&clay), clay: Some(&clay),
            albedo: Some(&ok_alb), orm: Some(&orm), ..Default::default()
        }, None);
        assert!(rep_hs.passed, "untextured hard-surface should pass: {:?}", rep_hs.failures);
        assert!(rep_hs.warnings.iter().any(|w| w.contains("roughness")));
    }

    #[test]
    fn geo_normals_vs_normals_and_strip_compose_work() {
        let (w, h, bg) = (8, 8, [23, 23, 26, 255]);
        let gn = make_tile(w, h, bg, |_, _| [128, 128, 255, 255]);
        let sn = make_tile(w, h, bg, |_, _| [255, 128, 128, 255]);
        let rep = audit_aov_bundle(&AovBundleInput { width: w, height: h, geo_normals: Some(&gn), normals: Some(&sn), ..Default::default() }, None);
        assert!((rep.normal_map_delta_mean - 90.0).abs() < 1.5);
        let alb_no_a = make_tile(w, h, bg, |_, _| [135, 115, 100, 255]);
        let rep_no_a = audit_aov_bundle(&AovBundleInput { width: w, height: h, albedo_no_alpha: Some(&alb_no_a), ..Default::default() }, None);
        assert!(rep_no_a.passed && rep_no_a.foreground_px == 16 && rep_no_a.albedo_luma_mean > 0.1);
        let (sw, sh, buf) = compose_aov_strip(&[("gn", &gn), ("sn", &sn)], w, h);
        assert_eq!((sw, sh, buf.len()), (w * 2 + 2, h, ((w * 2 + 2) * h * 4) as usize));
    }
}
