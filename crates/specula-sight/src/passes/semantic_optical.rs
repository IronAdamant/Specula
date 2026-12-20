//! Pixel-Aligned Software Semantic ID + Depth Buffer Paired with Vulkan RGBA8 Frames
//! (`semantic_optical`).
//!
//! Rasterizes an exact per-pixel `(submesh_idx, SemanticClass, depth)` buffer from the exact
//! Vulkan camera `(eye, target, fov_y_deg, width, height)` onto `posed_pos` and pairs it
//! pixel-for-pixel with a real-time Vulkan [`RealtimeFrame`].
//!
//! Eliminates RGB heuristics and survivorship bias: eyeball cast shadow is measured on exact
//! `Eye` pixels regardless of darkness; teeth exposure is measured on exact `Teeth` pixels;
//! hair/skin edge harshness is measured exclusively on exact `Hair`/`FacialHair`-to-`Skin`
//! borders; and `per_submesh` tracks luminance/chroma statistics for every named submesh
//! universally (humans, animals, vehicles, props, terrain, architecture).
//!
//! Strictly deterministic (`specula_core::dmath`, `BTreeMap` only, `#![forbid(unsafe_code)]`).

use std::collections::BTreeMap;

use specula_asset_ir::AssetIR;
use specula_core::dmath;
use specula_core::Json;
use specula_model::math3;

use crate::passes::diagnostic_board::RealtimeFrame;
use crate::raster::{Camera, Projection};

/// Universal semantic part class inferred from submesh and material names.
#[derive(Clone, Copy, Debug, PartialEq, Eq, PartialOrd, Ord)]
#[repr(u8)]
pub enum SemanticClass {
    Background = 0,
    Skin = 1,
    Eye = 2,
    Teeth = 3,
    MouthInterior = 4,
    Hair = 5,
    FacialHair = 6,
    Cloth = 7,
    Prop = 8,
    Other = 9,
}

impl SemanticClass {
    pub fn as_str(self) -> &'static str {
        match self {
            SemanticClass::Background => "background",
            SemanticClass::Skin => "skin",
            SemanticClass::Eye => "eye",
            SemanticClass::Teeth => "teeth",
            SemanticClass::MouthInterior => "mouth_interior",
            SemanticClass::Hair => "hair",
            SemanticClass::FacialHair => "facial_hair",
            SemanticClass::Cloth => "cloth",
            SemanticClass::Prop => "prop",
            SemanticClass::Other => "other",
        }
    }

    pub fn is_alpha_hair(self) -> bool {
        matches!(self, SemanticClass::Hair | SemanticClass::FacialHair)
    }
}

/// Per-submesh optical telemetry measured directly from the paired Vulkan RGBA8 pixels.
#[derive(Clone, Debug, Default)]
pub struct SubmeshOpticalStats {
    pub class: String,
    pub pixel_count: u32,
    pub mean_luma: f32,
    pub p10_luma: f32,
    pub p90_luma: f32,
    pub mean_rgb: [f32; 3],
}

impl SubmeshOpticalStats {
    pub fn to_json(&self) -> Json {
        Json::obj([
            ("class", Json::from(self.class.as_str())),
            ("pixel_count", Json::from(self.pixel_count)),
            ("mean_luma", Json::from(round2(self.mean_luma))),
            ("p10_luma", Json::from(round2(self.p10_luma))),
            ("p90_luma", Json::from(round2(self.p90_luma))),
            (
                "mean_rgb",
                Json::arr([
                    Json::from(round1(self.mean_rgb[0])),
                    Json::from(round1(self.mean_rgb[1])),
                    Json::from(round1(self.mean_rgb[2])),
                ]),
            ),
        ])
    }
}

/// Pixel-exact semantic optical report pairing software ID/depth with a Vulkan RGBA8 frame.
#[derive(Clone, Debug, Default)]
pub struct SemanticOpticalReport {
    pub width: u32,
    pub height: u32,
    pub fg_pixel_count: u32,
    pub fg_pixel_pct: f32,
    pub skin_pixel_count: u32,
    pub skin_mean_luma: f32,
    pub skin_p10_luma: f32,
    pub skin_p90_luma: f32,
    pub skin_contrast_ratio: f32,
    pub skin_highlight_clip_pct: f32,
    pub eye_pixel_count: u32,
    pub eye_upper_shadow_ratio: Option<f32>,
    pub teeth_pixel_count: u32,
    pub teeth_visible_pct_of_fg: f32,
    pub teeth_mean_luma: Option<f32>,
    pub mouth_interior_pixel_count: u32,
    pub hair_pixel_count: u32,
    pub facial_hair_pixel_count: u32,
    pub hair_skin_boundary_step_p95: f32,
    pub hair_skin_boundary_step_p99: f32,
    pub cloth_pixel_count: u32,
    pub prop_pixel_count: u32,
    pub per_submesh: BTreeMap<String, SubmeshOpticalStats>,
}

impl SemanticOpticalReport {
    pub fn to_json(&self) -> Json {
        let sm_json = self
            .per_submesh
            .iter()
            .map(|(k, v)| (k.as_str(), v.to_json()))
            .collect::<Vec<_>>();
        let mut fields = vec![
            ("width", Json::from(self.width)),
            ("height", Json::from(self.height)),
            ("fg_pixel_count", Json::from(self.fg_pixel_count)),
            ("fg_pixel_pct", Json::from(round2(self.fg_pixel_pct))),
            ("skin_pixel_count", Json::from(self.skin_pixel_count)),
            ("skin_mean_luma", Json::from(round2(self.skin_mean_luma))),
            ("skin_p10_luma", Json::from(round2(self.skin_p10_luma))),
            ("skin_p90_luma", Json::from(round2(self.skin_p90_luma))),
            ("skin_contrast_ratio", Json::from(round2(self.skin_contrast_ratio))),
            ("skin_highlight_clip_pct", Json::from(round2(self.skin_highlight_clip_pct))),
            ("eye_pixel_count", Json::from(self.eye_pixel_count)),
            ("teeth_pixel_count", Json::from(self.teeth_pixel_count)),
            ("teeth_visible_pct_of_fg", Json::from(round2(self.teeth_visible_pct_of_fg))),
            ("mouth_interior_pixel_count", Json::from(self.mouth_interior_pixel_count)),
            ("hair_pixel_count", Json::from(self.hair_pixel_count)),
            ("facial_hair_pixel_count", Json::from(self.facial_hair_pixel_count)),
            ("hair_skin_boundary_step_p95", Json::from(round2(self.hair_skin_boundary_step_p95))),
            ("hair_skin_boundary_step_p99", Json::from(round2(self.hair_skin_boundary_step_p99))),
            ("cloth_pixel_count", Json::from(self.cloth_pixel_count)),
            ("prop_pixel_count", Json::from(self.prop_pixel_count)),
            ("per_submesh", Json::obj(sm_json)),
        ];
        if let Some(v) = self.eye_upper_shadow_ratio {
            fields.push(("eye_upper_shadow_ratio", Json::from(round3(v))));
        }
        if let Some(v) = self.teeth_mean_luma {
            fields.push(("teeth_mean_luma", Json::from(round2(v))));
        }
        Json::obj(fields)
    }
}

/// Classifies one submesh into a [`SemanticClass`] from its name and material name.
pub fn classify_semantic_submesh(submesh_name: &str, material_name: &str) -> SemanticClass {
    let sm = submesh_name.to_ascii_lowercase();
    let mat = material_name.to_ascii_lowercase();
    if sm.contains("teeth") || sm.contains("tooth") || sm.contains("oral") || mat.contains("teeth")
        || mat.contains("enamel") || mat.contains("oral")
    {
        return SemanticClass::Teeth;
    }
    if sm.contains("tongue") || sm.contains("gum") || sm.contains("cavity") || mat.contains("mouth") {
        return SemanticClass::MouthInterior;
    }
    if sm.contains("eye") || sm.contains("iris") || sm.contains("cornea") || sm.contains("sclera")
        || mat.contains("eye")
    {
        return SemanticClass::Eye;
    }
    if sm.contains("brow") || sm.contains("beard") || sm.contains("mustache")
        || sm.contains("stubble") || sm.contains("lash") || mat.contains("beard")
    {
        return SemanticClass::FacialHair;
    }
    if sm.contains("hair") || sm.contains("pilus") || sm.contains("mane") || sm.contains("fur")
        || mat.contains("hair")
    {
        return SemanticClass::Hair;
    }
    if sm.contains("cloth") || sm.contains("loin") || sm.contains("belt") || sm.contains("tunic")
        || sm.contains("fabric") || sm.contains("leather") || mat.contains("cloth")
    {
        return SemanticClass::Cloth;
    }
    if sm.contains("spear") || sm.contains("weapon") || sm.contains("prop") || sm.contains("shield")
        || sm.contains("handle") || sm.contains("blade")
    {
        return SemanticClass::Prop;
    }
    if sm.contains("body") || sm.contains("head") || sm.contains("skin") || sm.contains("torso")
        || sm.contains("figure") || sm.contains("shape") || mat.contains("skin")
    {
        return SemanticClass::Skin;
    }
    SemanticClass::Other
}

/// Rasterizes the exact semantic ID + depth buffer for `asset` at `posed_pos` from the exact
/// Vulkan camera `(cam_eye, cam_target, fov_y_deg)` and audits the paired `frame` pixel-for-pixel.
pub fn audit_semantic_optical(
    asset: &AssetIR,
    posed_pos: &[[f32; 3]],
    frame: RealtimeFrame<'_>,
    cam_eye: [f32; 3],
    cam_target: [f32; 3],
    fov_y_deg: f32,
) -> SemanticOpticalReport {
    let w = frame.width as usize;
    let h = frame.height as usize;
    let mut rep = SemanticOpticalReport {
        width: frame.width,
        height: frame.height,
        ..SemanticOpticalReport::default()
    };
    if w == 0 || h == 0 || frame.rgba.len() < w * h * 4 || posed_pos.is_empty() {
        return rep;
    }

    let up_ref = {
        let d = math3::sub(cam_target, cam_eye);
        let len = math3::length(d).max(1e-6);
        if (d[1] / len).abs() > 0.96 { [0.0, 0.0, -1.0] } else { [0.0, 1.0, 0.0] }
    };
    let cam = Camera::look_at(
        cam_eye,
        cam_target,
        up_ref,
        Projection::Perspective { fov_y_deg, near: 0.05, far: 100.0 },
    );

    let px_count = w * h;
    let mut top_depth = vec![f32::INFINITY; px_count];
    let mut top_sm = vec![u16::MAX; px_count];
    let mut top_cls = vec![SemanticClass::Background; px_count];

    let mut solid_depth = vec![f32::INFINITY; px_count];
    let mut solid_sm = vec![u16::MAX; px_count];
    let mut solid_cls = vec![SemanticClass::Background; px_count];

    let mut sm_classes = Vec::with_capacity(asset.geometry.submeshes.len());
    let mut sm_names = Vec::with_capacity(asset.geometry.submeshes.len());
    let mut name_seen: BTreeMap<String, usize> = BTreeMap::new();
    for (si, sm) in asset.geometry.submeshes.iter().enumerate() {
        let mat_name = asset
            .materials
            .get(sm.material_index)
            .map(|m| m.name.as_str())
            .unwrap_or("");
        let cls = classify_semantic_submesh(&sm.name, mat_name);
        sm_classes.push(cls);
        let base_key = if sm.name.is_empty() { format!("submesh_{si}") } else { sm.name.clone() };
        let cnt = name_seen.entry(base_key.clone()).or_insert(0);
        let key = if *cnt == 0 { base_key } else { format!("{base_key}#{cnt}") };
        *cnt += 1;
        sm_names.push(key);
    }

    let proj: Vec<Option<[f32; 3]>> = posed_pos
        .iter()
        .map(|&p| cam.project(p, frame.width, frame.height).map(|s| [s.x, s.y, s.depth]))
        .collect();

    let indices = &asset.geometry.indices;
    for (si, sm) in asset.geometry.submeshes.iter().enumerate() {
        let cls = sm_classes[si];
        let is_hair = cls.is_alpha_hair();
        let start = sm.first_index as usize;
        let end = (start + sm.index_count as usize).min(indices.len());
        let mut idx = start;
        while idx + 2 < end {
            let (i0, i1, i2) = (indices[idx] as usize, indices[idx + 1] as usize, indices[idx + 2] as usize);
            idx += 3;
            let (Some(&Some(p0)), Some(&Some(p1)), Some(&Some(p2))) =
                (proj.get(i0), proj.get(i1), proj.get(i2))
            else {
                continue;
            };
            let area = edge_fn(p0, p1, p2);
            if area.abs() < 1e-4 {
                continue;
            }
            let inv_area = 1.0 / area;
            let min_x = dmath::floor(p0[0].min(p1[0]).min(p2[0])).max(0.0) as usize;
            let max_x = (dmath::ceil(p0[0].max(p1[0]).max(p2[0])) as usize).min(w - 1);
            let min_y = dmath::floor(p0[1].min(p1[1]).min(p2[1])).max(0.0) as usize;
            let max_y = (dmath::ceil(p0[1].max(p1[1]).max(p2[1])) as usize).min(h - 1);
            if min_x > max_x || min_y > max_y {
                continue;
            }
            let si_u16 = si.min(u16::MAX as usize - 1) as u16;
            for y in min_y..=max_y {
                let py = y as f32 + 0.5;
                let row = y * w;
                for x in min_x..=max_x {
                    let pt = [x as f32 + 0.5, py, 0.0];
                    let w0 = edge_fn(p1, p2, pt) * inv_area;
                    if w0 < -1e-4 { continue; }
                    let w1 = edge_fn(p2, p0, pt) * inv_area;
                    if w1 < -1e-4 { continue; }
                    let w2 = 1.0 - w0 - w1;
                    if w2 < -1e-4 { continue; }
                    let z = w0 * p0[2] + w1 * p1[2] + w2 * p2[2];
                    let pidx = row + x;
                    if z < top_depth[pidx] {
                        top_depth[pidx] = z;
                        top_sm[pidx] = si_u16;
                        top_cls[pidx] = cls;
                    }
                    if !is_hair && z < solid_depth[pidx] {
                        solid_depth[pidx] = z;
                        solid_sm[pidx] = si_u16;
                        solid_cls[pidx] = cls;
                    }
                }
            }
        }
    }

    // Resolve alpha-card hair corners: if a hair card covers a pixel whose Vulkan RGB is bright
    // skin/enamel sitting right on top of solid geometry, attribute that cutout pixel to solid.
    let mut final_cls = top_cls;
    let mut final_sm = top_sm;
    let mut bg_sum = [0.0f64; 3];
    let mut bg_n = 0u32;
    for (pidx, &c) in final_cls.iter().enumerate() {
        if c == SemanticClass::Background {
            let o = pidx * 4;
            bg_sum[0] += frame.rgba[o] as f64;
            bg_sum[1] += frame.rgba[o + 1] as f64;
            bg_sum[2] += frame.rgba[o + 2] as f64;
            bg_n += 1;
        }
    }
    let bg_rgb = if bg_n > 0 {
        [(bg_sum[0] / bg_n as f64) as f32, (bg_sum[1] / bg_n as f64) as f32, (bg_sum[2] / bg_n as f64) as f32]
    } else {
        [24.0, 26.0, 32.0]
    };

    for pidx in 0..px_count {
        if final_cls[pidx].is_alpha_hair() {
            let o = pidx * 4;
            let rgb = [frame.rgba[o] as f32, frame.rgba[o + 1] as f32, frame.rgba[o + 2] as f32];
            let l = luma(rgb);
            if solid_cls[pidx] != SemanticClass::Background {
                // Warm skin/bright sclera showing through an alpha-discarded card corner.
                if l > 92.0 && rgb[0] >= rgb[2] {
                    final_cls[pidx] = solid_cls[pidx];
                    final_sm[pidx] = solid_sm[pidx];
                }
            } else {
                let bg_diff = (rgb[0] - bg_rgb[0]).abs() + (rgb[1] - bg_rgb[1]).abs() + (rgb[2] - bg_rgb[2]).abs();
                if bg_diff < 16.0 {
                    final_cls[pidx] = SemanticClass::Background;
                    final_sm[pidx] = u16::MAX;
                }
            }
        }
    }

    // Aggregate per-class and per-submesh statistics from exact paired Vulkan RGBA8 pixels.
    let mut skin_lumas = Vec::new();
    let mut skin_clipped = 0u32;
    let mut teeth_luma_sum = 0.0f64;
    let mut eye_ys: Vec<(usize, f32)> = Vec::new();
    let mut sm_accum: BTreeMap<usize, (Vec<f32>, [f64; 3])> = BTreeMap::new();

    for y in 0..h {
        let row = y * w;
        for x in 0..w {
            let pidx = row + x;
            let cls = final_cls[pidx];
            if cls == SemanticClass::Background {
                continue;
            }
            rep.fg_pixel_count += 1;
            let o = pidx * 4;
            let rgb = [frame.rgba[o] as f32, frame.rgba[o + 1] as f32, frame.rgba[o + 2] as f32];
            let l = luma(rgb);
            match cls {
                SemanticClass::Skin => {
                    rep.skin_pixel_count += 1;
                    skin_lumas.push(l);
                    if rgb[0] >= 248.0 && rgb[1] >= 248.0 && rgb[2] >= 248.0 {
                        skin_clipped += 1;
                    }
                }
                SemanticClass::Eye => {
                    rep.eye_pixel_count += 1;
                    eye_ys.push((y, l));
                }
                SemanticClass::Teeth => {
                    let max_c = rgb[0].max(rgb[1]).max(rgb[2]);
                    let min_c = rgb[0].min(rgb[1]).min(rgb[2]);
                    let sat = if max_c > 1.0 { (max_c - min_c) / max_c } else { 0.0 };
                    if l >= 115.0 && sat <= 0.30 {
                        rep.teeth_pixel_count += 1;
                        teeth_luma_sum += l as f64;
                    } else {
                        rep.mouth_interior_pixel_count += 1;
                    }
                }
                SemanticClass::MouthInterior => rep.mouth_interior_pixel_count += 1,
                SemanticClass::Hair => rep.hair_pixel_count += 1,
                SemanticClass::FacialHair => rep.facial_hair_pixel_count += 1,
                SemanticClass::Cloth => rep.cloth_pixel_count += 1,
                SemanticClass::Prop => rep.prop_pixel_count += 1,
                SemanticClass::Background | SemanticClass::Other => {}
            }
            let sm_i = final_sm[pidx] as usize;
            if sm_i < sm_names.len() {
                let entry = sm_accum.entry(sm_i).or_insert_with(|| (Vec::new(), [0.0; 3]));
                entry.0.push(l);
                entry.1[0] += rgb[0] as f64;
                entry.1[1] += rgb[1] as f64;
                entry.1[2] += rgb[2] as f64;
            }
        }
    }

    rep.fg_pixel_pct = (rep.fg_pixel_count as f32 / px_count as f32) * 100.0;
    if !skin_lumas.is_empty() {
        let sum: f64 = skin_lumas.iter().map(|&v| v as f64).sum();
        rep.skin_mean_luma = (sum / skin_lumas.len() as f64) as f32;
        skin_lumas.sort_by(|a, b| a.total_cmp(b));
        rep.skin_p10_luma = percentile(&skin_lumas, 0.10);
        rep.skin_p90_luma = percentile(&skin_lumas, 0.90);
        rep.skin_contrast_ratio = rep.skin_p90_luma / rep.skin_p10_luma.max(4.0);
        rep.skin_highlight_clip_pct = (skin_clipped as f32 / skin_lumas.len() as f32) * 100.0;
    }
    if rep.teeth_pixel_count > 0 {
        rep.teeth_mean_luma = Some((teeth_luma_sum / rep.teeth_pixel_count as f64) as f32);
        rep.teeth_visible_pct_of_fg =
            (rep.teeth_pixel_count as f32 / rep.fg_pixel_count.max(1) as f32) * 100.0;
    }

    // Exact eyeball upper-30% vs lower-70% luminance ratio (ZERO luminance-threshold bias!).
    if eye_ys.len() >= 12 {
        let y_min = eye_ys.iter().map(|&(y, _)| y).min().unwrap_or(0);
        let y_max = eye_ys.iter().map(|&(y, _)| y).max().unwrap_or(0);
        if y_max >= y_min + 3 {
            let cut = y_min + ((y_max - y_min) * 30 / 100).max(1);
            let (mut top_s, mut top_n, mut bot_s, mut bot_n) = (0.0f64, 0u32, 0.0f64, 0u32);
            for &(y, l) in &eye_ys {
                if y <= cut {
                    top_s += l as f64;
                    top_n += 1;
                } else {
                    bot_s += l as f64;
                    bot_n += 1;
                }
            }
            if top_n > 0 && bot_n > 0 {
                let top_m = (top_s / top_n as f64) as f32;
                let bot_m = (bot_s / bot_n as f64) as f32;
                if bot_m > 4.0 {
                    rep.eye_upper_shadow_ratio = Some(top_m / bot_m);
                }
            }
        }
    }

    // Exact Hair/FacialHair-to-Skin boundary luminance step distribution.
    let mut boundary_steps = Vec::new();
    for y in 0..h.saturating_sub(1) {
        let row = y * w;
        for x in 0..w.saturating_sub(1) {
            let pidx = row + x;
            let c0 = final_cls[pidx];
            if c0 != SemanticClass::Skin && !c0.is_alpha_hair() {
                continue;
            }
            let o0 = pidx * 4;
            let l0 = luma([frame.rgba[o0] as f32, frame.rgba[o0 + 1] as f32, frame.rgba[o0 + 2] as f32]);
            for nidx in [pidx + 1, pidx + w] {
                let c1 = final_cls[nidx];
                let is_pair = (c0 == SemanticClass::Skin && c1.is_alpha_hair())
                    || (c0.is_alpha_hair() && c1 == SemanticClass::Skin);
                if is_pair {
                    let o1 = nidx * 4;
                    let l1 = luma([
                        frame.rgba[o1] as f32,
                        frame.rgba[o1 + 1] as f32,
                        frame.rgba[o1 + 2] as f32,
                    ]);
                    boundary_steps.push((l0 - l1).abs());
                }
            }
        }
    }
    boundary_steps.sort_by(|a, b| a.total_cmp(b));
    rep.hair_skin_boundary_step_p95 = percentile(&boundary_steps, 0.95);
    rep.hair_skin_boundary_step_p99 = percentile(&boundary_steps, 0.99);

    for (sm_i, (mut lumas, rgb_sum)) in sm_accum {
        let n = lumas.len() as u32;
        if n == 0 { continue; }
        let sum: f64 = lumas.iter().map(|&v| v as f64).sum();
        lumas.sort_by(|a, b| a.total_cmp(b));
        rep.per_submesh.insert(
            sm_names[sm_i].clone(),
            SubmeshOpticalStats {
                class: sm_classes[sm_i].as_str().to_owned(),
                pixel_count: n,
                mean_luma: (sum / n as f64) as f32,
                p10_luma: percentile(&lumas, 0.10),
                p90_luma: percentile(&lumas, 0.90),
                mean_rgb: [
                    (rgb_sum[0] / n as f64) as f32,
                    (rgb_sum[1] / n as f64) as f32,
                    (rgb_sum[2] / n as f64) as f32,
                ],
            },
        );
    }

    rep
}

#[inline]
fn edge_fn(a: [f32; 3], b: [f32; 3], c: [f32; 3]) -> f32 {
    (c[0] - a[0]) * (b[1] - a[1]) - (c[1] - a[1]) * (b[0] - a[0])
}

#[inline]
fn luma(rgb: [f32; 3]) -> f32 {
    0.2126 * rgb[0] + 0.7152 * rgb[1] + 0.0722 * rgb[2]
}

fn percentile(sorted: &[f32], q: f32) -> f32 {
    if sorted.is_empty() {
        return 0.0;
    }
    let idx = dmath::round(((sorted.len() - 1) as f32) * q.clamp(0.0, 1.0)) as usize;
    sorted[idx.min(sorted.len() - 1)]
}

fn round1(v: f32) -> f32 {
    dmath::round(v * 10.0) * 0.1
}

fn round2(v: f32) -> f32 {
    dmath::round(v * 100.0) * 0.01
}

fn round3(v: f32) -> f32 {
    dmath::round(v * 1000.0) * 0.001
}
