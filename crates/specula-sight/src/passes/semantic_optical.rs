//! Pixel-Aligned Software Semantic ID + Depth Buffer Paired with Vulkan RGBA8 Frames
//! (`semantic_optical`), supporting multi-actor live-posed scenes AND surface micro-texture,
//! specular catchlight sharpness, and HSV chromatic variance telemetry.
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
    Nail = 10,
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
            SemanticClass::Nail => "nail",
        }
    }

    pub fn is_alpha_hair(self) -> bool {
        matches!(self, SemanticClass::Hair | SemanticClass::FacialHair)
    }
}

/// Per-submesh optical, micro-texture, specular catchlight, and HSV chromatic telemetry.
#[derive(Clone, Debug, Default)]
pub struct SubmeshOpticalStats {
    pub class: String,
    pub pixel_count: u32,
    pub mean_luma: f32,
    pub p10_luma: f32,
    pub p90_luma: f32,
    pub specular_p99_luma: f32,
    pub specular_p99_over_median: f32,
    pub micro_texture_laplacian: f32,
    pub mean_saturation: f32,
    pub hue_spread_deg: f32,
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
            ("specular_p99_luma", Json::from(round2(self.specular_p99_luma))),
            ("specular_p99_over_median", Json::from(round2(self.specular_p99_over_median))),
            ("micro_texture_laplacian", Json::from(round2(self.micro_texture_laplacian))),
            ("mean_saturation", Json::from(round3(self.mean_saturation))),
            ("hue_spread_deg", Json::from(round2(self.hue_spread_deg))),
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
    pub skin_micro_texture: f32,
    pub skin_mean_saturation: f32,
    pub eye_pixel_count: u32,
    pub eye_upper_shadow_ratio: Option<f32>,
    pub eye_catchlight_ratio: Option<f32>,
    pub teeth_pixel_count: u32,
    pub teeth_visible_pct_of_fg: f32,
    pub teeth_mean_luma: Option<f32>,
    pub teeth_mean_saturation: Option<f32>,
    pub teeth_micro_texture: Option<f32>,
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
            ("skin_micro_texture", Json::from(round2(self.skin_micro_texture))),
            ("skin_mean_saturation", Json::from(round3(self.skin_mean_saturation))),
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
        if let Some(v) = self.eye_catchlight_ratio {
            fields.push(("eye_catchlight_ratio", Json::from(round2(v))));
        }
        if let Some(v) = self.teeth_mean_luma {
            fields.push(("teeth_mean_luma", Json::from(round2(v))));
        }
        if let Some(v) = self.teeth_mean_saturation {
            fields.push(("teeth_mean_saturation", Json::from(round3(v))));
        }
        if let Some(v) = self.teeth_micro_texture {
            fields.push(("teeth_micro_texture", Json::from(round2(v))));
        }
        Json::obj(fields)
    }
}

/// Classifies one submesh into a [`SemanticClass`] from its name and material name.
pub fn classify_semantic_submesh(submesh_name: &str, material_name: &str) -> SemanticClass {
    let sm = submesh_name.to_ascii_lowercase();
    let mat = material_name.to_ascii_lowercase();
    let sm_base = sm.split(':').next().unwrap_or("");
    let mat_base = mat.split('+').next().unwrap_or("");
    if sm.contains("__specula_nails")
        || mat.contains("__specula_nails")
        || sm.contains("fingernail")
        || mat.contains("fingernail")
        || sm.contains("toenail")
        || mat.contains("toenail")
        || sm_base == "nails"
        || mat_base == "nails"
    {
        return SemanticClass::Nail;
    }
    if sm.contains("tongue") || sm.contains("gum") || sm.contains("gingiva")
        || mat.contains("tongue") || mat.contains("gingiva")
    {
        return SemanticClass::MouthInterior;
    }
    if sm.contains("teeth") || sm.contains("tooth") || mat.contains("teeth") || mat.contains("enamel")
    {
        return SemanticClass::Teeth;
    }
    if sm.contains("cavity") || sm.contains("oral") || mat.contains("mouth") || mat.contains("oral")
    {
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
    if sm.contains("rawhide") || sm.contains("bronze") || sm.contains("metal") || sm.contains("steel")
        || sm.contains("ash_") || sm.contains("shaft") || sm.contains("blade") || sm.contains("handle")
        || sm.contains("butt_cap") || sm.contains("collar") || sm.contains("weapon") || sm.contains("shield")
        || sm.contains("prop") || mat.contains("bronze") || mat.contains("rawhide") || mat.contains("ash_")
        || mat.contains("metal")
    {
        return SemanticClass::Prop;
    }
    if sm.contains("cloth") || sm.contains("loin") || sm.contains("linen") || sm.contains("belt")
        || sm.contains("tunic") || sm.contains("fabric") || sm.contains("leather") || mat.contains("cloth")
        || mat.contains("linen")
    {
        return SemanticClass::Cloth;
    }
    if sm.contains("spear") {
        return SemanticClass::Prop;
    }
    if sm.contains("body") || sm.contains("head") || sm.contains("skin") || sm.contains("torso")
        || sm.contains("figure") || sm.contains("shape") || mat.contains("skin")
    {
        return SemanticClass::Skin;
    }
    SemanticClass::Other
}

/// Audits one `AssetIR` at `posed_pos` against its paired Vulkan RGBA8 `frame`.
pub fn audit_semantic_optical(
    asset: &AssetIR,
    posed_pos: &[[f32; 3]],
    frame: RealtimeFrame<'_>,
    cam_eye: [f32; 3],
    cam_target: [f32; 3],
    fov_y_deg: f32,
) -> SemanticOpticalReport {
    audit_live_scene_semantic_optical(&[(asset, posed_pos)], frame, cam_eye, cam_target, fov_y_deg)
}

/// Audits any multi-entity live-posed Vulkan scene `actors = &[(&AssetIR, &world_posed_pos)]`
/// pixel-for-pixel against the paired Vulkan RGBA8 `frame`.
pub fn audit_live_scene_semantic_optical(
    actors: &[(&AssetIR, &[[f32; 3]])],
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
    if w == 0 || h == 0 || frame.rgba.len() < w * h * 4 || actors.is_empty() {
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

    let mut sm_classes: Vec<SemanticClass> = Vec::new();
    let mut sm_names: Vec<String> = Vec::new();
    let mut name_seen: BTreeMap<String, usize> = BTreeMap::new();

    for &(asset, posed_pos) in actors {
        if posed_pos.is_empty() { continue; }
        let proj: Vec<Option<[f32; 3]>> = posed_pos
            .iter()
            .map(|&p| cam.project(p, frame.width, frame.height).map(|s| [s.x, s.y, s.depth]))
            .collect();
        let indices = &asset.geometry.indices;
        for (si, sm) in asset.geometry.submeshes.iter().enumerate() {
            let mat_name = asset.materials.get(sm.material_index).map_or("", |m| m.name.as_str());
            let cls = classify_semantic_submesh(&sm.name, mat_name);
            let global_si = sm_names.len();
            let base_key = if sm.name.is_empty() { format!("{}_sm{si}", asset.id) } else { sm.name.clone() };
            let cnt = name_seen.entry(base_key.clone()).or_insert(0);
            let key = if *cnt == 0 { base_key } else { format!("{base_key}#{cnt}") };
            *cnt += 1;
            sm_classes.push(cls);
            sm_names.push(key);

            let is_hair = cls.is_alpha_hair();
            let si_u16 = global_si.min(u16::MAX as usize - 1) as u16;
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
                if area.abs() < 1e-4 { continue; }
                let inv_area = 1.0 / area;
                let min_x = dmath::floor(p0[0].min(p1[0]).min(p2[0])).max(0.0) as usize;
                let max_x = (dmath::ceil(p0[0].max(p1[0]).max(p2[0])) as usize).min(w - 1);
                let min_y = dmath::floor(p0[1].min(p1[1]).min(p2[1])).max(0.0) as usize;
                let max_y = (dmath::ceil(p0[1].max(p1[1]).max(p2[1])) as usize).min(h - 1);
                if min_x > max_x || min_y > max_y { continue; }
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
    }

    // Resolve alpha-card hair corners onto underlying solid geometry / background.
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
    let mut lumas_img = vec![0.0f32; px_count];
    for pidx in 0..px_count {
        let o = pidx * 4;
        let rgb = [frame.rgba[o] as f32, frame.rgba[o + 1] as f32, frame.rgba[o + 2] as f32];
        let l = luma(rgb);
        lumas_img[pidx] = l;
        if final_cls[pidx].is_alpha_hair() {
            if solid_cls[pidx] != SemanticClass::Background {
                if l > 92.0 && rgb[0] >= rgb[2] {
                    final_cls[pidx] = solid_cls[pidx];
                    final_sm[pidx] = solid_sm[pidx];
                }
            } else {
                let bd = (rgb[0] - bg_rgb[0]).abs() + (rgb[1] - bg_rgb[1]).abs() + (rgb[2] - bg_rgb[2]).abs();
                if bd < 16.0 {
                    final_cls[pidx] = SemanticClass::Background;
                    final_sm[pidx] = u16::MAX;
                }
            }
        }
    }

    // Aggregate luminance, micro-texture Laplacian, specular catchlights, and HSV chromatics.
    #[derive(Default)]
    struct SmAcc {
        lumas: Vec<f32>,
        rgb_sum: [f64; 3],
        sat_sum: f64,
        hue_cos: f64,
        hue_sin: f64,
        hue_n: u32,
        lap_sum: f64,
        lap_n: u32,
    }
    let mut skin_lumas = Vec::new();
    let mut skin_clipped = 0u32;
    let mut skin_sat_sum = 0.0f64;
    let mut skin_lap_sum = 0.0f64;
    let mut skin_lap_n = 0u32;
    let mut eye_lumas = Vec::new();
    let mut eye_ys: Vec<(usize, f32)> = Vec::new();
    let mut teeth_luma_sum = 0.0f64;
    let mut teeth_sat_sum = 0.0f64;
    let mut teeth_lap_sum = 0.0f64;
    let mut teeth_lap_n = 0u32;
    let mut sm_accum: BTreeMap<usize, SmAcc> = BTreeMap::new();

    for y in 0..h {
        let row = y * w;
        for x in 0..w {
            let pidx = row + x;
            let cls = final_cls[pidx];
            if cls == SemanticClass::Background { continue; }
            rep.fg_pixel_count += 1;
            let o = pidx * 4;
            let rgb = [frame.rgba[o] as f32, frame.rgba[o + 1] as f32, frame.rgba[o + 2] as f32];
            let l = lumas_img[pidx];
            let (hue_deg, sat) = rgb_to_hs(rgb);
            let sm_i = final_sm[pidx] as usize;
            let interior_lap = if x > 0 && x + 1 < w && y > 0 && y + 1 < h
                && final_sm[pidx - 1] == final_sm[pidx]
                && final_sm[pidx + 1] == final_sm[pidx]
                && final_sm[pidx - w] == final_sm[pidx]
                && final_sm[pidx + w] == final_sm[pidx]
            {
                Some((4.0 * l - lumas_img[pidx - 1] - lumas_img[pidx + 1] - lumas_img[pidx - w] - lumas_img[pidx + w]).abs())
            } else {
                None
            };

            match cls {
                SemanticClass::Skin => {
                    rep.skin_pixel_count += 1;
                    skin_lumas.push(l);
                    skin_sat_sum += sat as f64;
                    if let Some(lp) = interior_lap { skin_lap_sum += lp as f64; skin_lap_n += 1; }
                    if rgb[0] >= 248.0 && rgb[1] >= 248.0 && rgb[2] >= 248.0 { skin_clipped += 1; }
                }
                SemanticClass::Eye => {
                    rep.eye_pixel_count += 1;
                    eye_lumas.push(l);
                    eye_ys.push((y, l));
                }
                SemanticClass::Teeth => {
                    if l >= 115.0 && sat <= 0.30 {
                        rep.teeth_pixel_count += 1;
                        teeth_luma_sum += l as f64;
                        teeth_sat_sum += sat as f64;
                        if let Some(lp) = interior_lap { teeth_lap_sum += lp as f64; teeth_lap_n += 1; }
                    } else {
                        rep.mouth_interior_pixel_count += 1;
                    }
                }
                SemanticClass::MouthInterior => rep.mouth_interior_pixel_count += 1,
                SemanticClass::Hair => rep.hair_pixel_count += 1,
                SemanticClass::FacialHair => rep.facial_hair_pixel_count += 1,
                SemanticClass::Cloth => rep.cloth_pixel_count += 1,
                SemanticClass::Prop => rep.prop_pixel_count += 1,
                SemanticClass::Background | SemanticClass::Other | SemanticClass::Nail => {}
            }
            if sm_i < sm_names.len() {
                let e = sm_accum.entry(sm_i).or_default();
                e.lumas.push(l);
                e.rgb_sum[0] += rgb[0] as f64;
                e.rgb_sum[1] += rgb[1] as f64;
                e.rgb_sum[2] += rgb[2] as f64;
                e.sat_sum += sat as f64;
                if sat > 0.04 {
                    let (sh, ch) = dmath::sin_cos_f64(f64::from(hue_deg).to_radians());
                    e.hue_sin += sh;
                    e.hue_cos += ch;
                    e.hue_n += 1;
                }
                if let Some(lp) = interior_lap { e.lap_sum += lp as f64; e.lap_n += 1; }
            }
        }
    }

    rep.fg_pixel_pct = (rep.fg_pixel_count as f32 / px_count as f32) * 100.0;
    if !skin_lumas.is_empty() {
        let sum: f64 = skin_lumas.iter().map(|&v| v as f64).sum();
        rep.skin_mean_luma = (sum / skin_lumas.len() as f64) as f32;
        rep.skin_mean_saturation = (skin_sat_sum / skin_lumas.len() as f64) as f32;
        if skin_lap_n > 0 { rep.skin_micro_texture = (skin_lap_sum / skin_lap_n as f64) as f32; }
        skin_lumas.sort_by(|a, b| a.total_cmp(b));
        rep.skin_p10_luma = percentile(&skin_lumas, 0.10);
        rep.skin_p90_luma = percentile(&skin_lumas, 0.90);
        rep.skin_contrast_ratio = rep.skin_p90_luma / rep.skin_p10_luma.max(4.0);
        rep.skin_highlight_clip_pct = (skin_clipped as f32 / skin_lumas.len() as f32) * 100.0;
    }
    if rep.teeth_pixel_count > 0 {
        rep.teeth_mean_luma = Some((teeth_luma_sum / rep.teeth_pixel_count as f64) as f32);
        rep.teeth_mean_saturation = Some((teeth_sat_sum / rep.teeth_pixel_count as f64) as f32);
        rep.teeth_visible_pct_of_fg =
            (rep.teeth_pixel_count as f32 / rep.fg_pixel_count.max(1) as f32) * 100.0;
        if teeth_lap_n > 0 {
            rep.teeth_micro_texture = Some((teeth_lap_sum / teeth_lap_n as f64) as f32);
        }
    }
    if eye_lumas.len() >= 12 {
        eye_lumas.sort_by(|a, b| a.total_cmp(b));
        let med = percentile(&eye_lumas, 0.50).max(8.0);
        rep.eye_catchlight_ratio = Some(percentile(&eye_lumas, 0.99) / med);
        let y_min = eye_ys.iter().map(|&(y, _)| y).min().unwrap_or(0);
        let y_max = eye_ys.iter().map(|&(y, _)| y).max().unwrap_or(0);
        if y_max >= y_min + 3 {
            let cut = y_min + ((y_max - y_min) * 30 / 100).max(1);
            let (mut ts, mut tn, mut bs, mut bn) = (0.0f64, 0u32, 0.0f64, 0u32);
            for &(y, l) in &eye_ys {
                if y <= cut { ts += l as f64; tn += 1; } else { bs += l as f64; bn += 1; }
            }
            if tn > 0 && bn > 0 {
                let bm = (bs / bn as f64) as f32;
                if bm > 4.0 { rep.eye_upper_shadow_ratio = Some((ts / tn as f64) as f32 / bm); }
            }
        }
    }

    let mut boundary_steps = Vec::new();
    for y in 0..h.saturating_sub(1) {
        let row = y * w;
        for x in 0..w.saturating_sub(1) {
            let pidx = row + x;
            let c0 = final_cls[pidx];
            if c0 != SemanticClass::Skin && !c0.is_alpha_hair() { continue; }
            for nidx in [pidx + 1, pidx + w] {
                let c1 = final_cls[nidx];
                if (c0 == SemanticClass::Skin && c1.is_alpha_hair())
                    || (c0.is_alpha_hair() && c1 == SemanticClass::Skin)
                {
                    boundary_steps.push((lumas_img[pidx] - lumas_img[nidx]).abs());
                }
            }
        }
    }
    boundary_steps.sort_by(|a, b| a.total_cmp(b));
    rep.hair_skin_boundary_step_p95 = percentile(&boundary_steps, 0.95);
    rep.hair_skin_boundary_step_p99 = percentile(&boundary_steps, 0.99);

    for (sm_i, mut acc) in sm_accum {
        let n = acc.lumas.len() as u32;
        if n == 0 { continue; }
        let sum: f64 = acc.lumas.iter().map(|&v| v as f64).sum();
        acc.lumas.sort_by(|a, b| a.total_cmp(b));
        let med = percentile(&acc.lumas, 0.50).max(4.0);
        let p99 = percentile(&acc.lumas, 0.99);
        let hue_spread = if acc.hue_n > 0 {
            let r_len = ((acc.hue_cos * acc.hue_cos + acc.hue_sin * acc.hue_sin).sqrt() / acc.hue_n as f64).clamp(1e-6, 1.0);
            ((-2.0 * dmath::ln_f64(r_len)).max(0.0).sqrt() * (180.0 / core::f64::consts::PI)) as f32
        } else {
            0.0
        };
        rep.per_submesh.insert(
            sm_names[sm_i].clone(),
            SubmeshOpticalStats {
                class: sm_classes[sm_i].as_str().to_owned(),
                pixel_count: n,
                mean_luma: (sum / n as f64) as f32,
                p10_luma: percentile(&acc.lumas, 0.10),
                p90_luma: percentile(&acc.lumas, 0.90),
                specular_p99_luma: p99,
                specular_p99_over_median: p99 / med,
                micro_texture_laplacian: if acc.lap_n > 0 { (acc.lap_sum / acc.lap_n as f64) as f32 } else { 0.0 },
                mean_saturation: (acc.sat_sum / n as f64) as f32,
                hue_spread_deg: hue_spread,
                mean_rgb: [
                    (acc.rgb_sum[0] / n as f64) as f32,
                    (acc.rgb_sum[1] / n as f64) as f32,
                    (acc.rgb_sum[2] / n as f64) as f32,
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

#[inline]
fn rgb_to_hs(rgb: [f32; 3]) -> (f32, f32) {
    let max_c = rgb[0].max(rgb[1]).max(rgb[2]);
    let min_c = rgb[0].min(rgb[1]).min(rgb[2]);
    let d = max_c - min_c;
    if max_c < 1.0 || d < 1e-4 { return (0.0, 0.0); }
    let sat = d / max_c;
    let h = if (max_c - rgb[0]).abs() < 1e-4 {
        60.0 * (((rgb[1] - rgb[2]) / d) % 6.0)
    } else if (max_c - rgb[1]).abs() < 1e-4 {
        60.0 * ((rgb[2] - rgb[0]) / d + 2.0)
    } else {
        60.0 * ((rgb[0] - rgb[1]) / d + 4.0)
    };
    (if h < 0.0 { h + 360.0 } else { h }, sat)
}

fn percentile(sorted: &[f32], q: f32) -> f32 {
    if sorted.is_empty() { return 0.0; }
    let idx = dmath::round(((sorted.len() - 1) as f32) * q.clamp(0.0, 1.0)) as usize;
    sorted[idx.min(sorted.len() - 1)]
}

fn round1(v: f32) -> f32 { dmath::round(v * 10.0) * 0.1 }
fn round2(v: f32) -> f32 { dmath::round(v * 100.0) * 0.01 }
fn round3(v: f32) -> f32 { dmath::round(v * 1000.0) * 0.001 }
