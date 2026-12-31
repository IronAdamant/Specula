//! Single-Source Semantic Classification, Pass-2 Fringe Masking & Pixel-Aligned Software
//! Semantic Optical Sensor (`semantic_optical`).
//!
//! Provides the canonical [`SemanticClass`] taxonomy and [`classify_part`] classifier shared
//! across `specula-sight` and `specula` live-Vulkan gates, canonical Pass-2 translucent fringe
//! exclusion helpers, loop-based intentional-crease pixel masking, and multi-actor software
//! ID/depth vs Vulkan RGBA8 optical telemetry.
//!
//! Strictly deterministic (`specula_core::dmath`, `BTreeMap` only, `#![forbid(unsafe_code)]`).

use std::collections::BTreeMap;

use specula_asset_ir::AssetIR;
use specula_core::{dmath, Json};
use specula_model::math3;

use crate::passes::diagnostic_board::RealtimeFrame;
use crate::raster::{Camera, Projection};

/// Single-source semantic part class inferred from submesh/part and material names.
///
/// Fine-grained classes (`Cornea`, `Gingiva`, `Tongue`, `OralCavity`, `HairCard`, `HairMass`,
/// `Beard`, `Brow`, `Lash`, `Garment`, `HardSurface`) are returned by [`classify_part`];
/// [`classify_semantic_submesh`] projects them via [`SemanticClass::coarse`] so legacy callers
/// inspecting `MouthInterior`, `Hair`, `FacialHair`, `Cloth`, or `Prop` remain 100% compatible.
#[derive(Clone, Copy, Debug, PartialEq, Eq, PartialOrd, Ord)]
#[repr(u8)]
pub enum SemanticClass {
    Background = 0, Skin = 1, Eye = 2, Cornea = 3, Teeth = 4, Gingiva = 5, Tongue = 6,
    OralCavity = 7, MouthInterior = 8, Hair = 9, HairCard = 10, HairMass = 11, FacialHair = 12,
    Beard = 13, Brow = 14, Lash = 15, Cloth = 16, Garment = 17, Prop = 18, HardSurface = 19,
    Other = 20, Nail = 21,
}

impl SemanticClass {
    pub const fn as_str(self) -> &'static str {
        match self {
            Self::Background => "background", Self::Skin => "skin", Self::Eye => "eye",
            Self::Cornea => "cornea", Self::Teeth => "teeth", Self::Gingiva => "gingiva",
            Self::Tongue => "tongue", Self::OralCavity => "oral_cavity",
            Self::MouthInterior => "mouth_interior", Self::Hair => "hair",
            Self::HairCard => "hair_card", Self::HairMass => "hair_mass",
            Self::FacialHair => "facial_hair", Self::Beard => "beard", Self::Brow => "brow",
            Self::Lash => "lash", Self::Cloth => "cloth", Self::Garment => "garment",
            Self::Prop => "prop", Self::HardSurface => "hard_surface", Self::Other => "other",
            Self::Nail => "nail",
        }
    }

    /// Maps fine-grained classes onto the legacy coarse bucket set for back-compat callers.
    pub const fn coarse(self) -> Self {
        match self {
            Self::Cornea => Self::Eye,
            Self::Gingiva | Self::Tongue | Self::OralCavity => Self::MouthInterior,
            Self::HairCard | Self::HairMass => Self::Hair,
            Self::Beard | Self::Brow | Self::Lash => Self::FacialHair,
            Self::Garment => Self::Cloth,
            Self::HardSurface => Self::Prop,
            other => other,
        }
    }

    pub const fn is_skin(self) -> bool { matches!(self, Self::Skin) }
    pub const fn is_eye_or_cornea(self) -> bool { matches!(self, Self::Eye | Self::Cornea) }
    pub const fn is_teeth(self) -> bool { matches!(self, Self::Teeth) }
    pub const fn is_mouth_tongue(self) -> bool { matches!(self, Self::Gingiva | Self::Tongue) }
    pub const fn is_oral_cavity(self) -> bool { matches!(self, Self::OralCavity) }
    pub const fn is_oral_any(self) -> bool { matches!(self, Self::Teeth | Self::Gingiva | Self::Tongue | Self::OralCavity | Self::MouthInterior) }
    pub const fn is_scalp_hair(self) -> bool { matches!(self, Self::Hair | Self::HairCard | Self::HairMass) }
    pub const fn is_facial_hair(self) -> bool { matches!(self, Self::FacialHair | Self::Beard | Self::Brow | Self::Lash) }
    pub const fn is_beard(self) -> bool { matches!(self, Self::Beard) }
    pub const fn is_brow(self) -> bool { matches!(self, Self::Brow) }
    pub const fn is_lash(self) -> bool { matches!(self, Self::Lash) }
    pub const fn is_alpha_hair(self) -> bool { self.is_scalp_hair() || self.is_facial_hair() }
    pub const fn is_garment(self) -> bool { matches!(self, Self::Cloth | Self::Garment) }
    pub const fn is_fibrous(self) -> bool { self.is_alpha_hair() || self.is_garment() }
    pub const fn is_hard_surface(self) -> bool { matches!(self, Self::HardSurface | Self::Prop) }
    /// True for classes rendered with Pass-2 translucent alpha cards that can bleed fringes.
    pub const fn is_pass2_translucent_fringe(self) -> bool {
        matches!(self, Self::HairCard | Self::Hair | Self::FacialHair | Self::Beard | Self::Brow | Self::Lash)
    }
}

/// Single-source fine-grained semantic classifier for submeshes, draw provenances, and parts.
pub fn classify_part(part_name: &str, material_name: &str) -> SemanticClass {
    let (sm, mat) = (part_name.to_ascii_lowercase(), material_name.to_ascii_lowercase());
    let (sm_base, mat_base) = (sm.split(':').next().unwrap_or(""), mat.split('+').next().unwrap_or(""));
    let has = |keys: &[&str]| keys.iter().any(|k| sm.contains(k) || mat.contains(k));
    let has_base = |keys: &[&str]| keys.iter().any(|k| sm_base.contains(k) || mat_base.contains(k));

    if has(&["__specula_nails", "fingernail", "toenail"]) || sm_base == "nails" || mat_base == "nails" { return SemanticClass::Nail; }
    if sm_base == "__specula_teeth" || mat_base == "__specula_teeth" { return SemanticClass::Teeth; }
    if !has(&["__specula_oral"]) {
        if has(&["__specula_mouth_tongue", "mouth_tongue", "tongue"]) { return SemanticClass::Tongue; }
        if has(&["gingiv", "gum"]) { return SemanticClass::Gingiva; }
    }
    if has(&["teeth", "tooth", "enamel"]) && !has_base(&["oral", "tongue", "mouth_tongue", "gingiv", "gum"]) { return SemanticClass::Teeth; }
    if has(&["__specula_oral", "cavity", "oral", "aperture", "throat", "pharynx", "palate", "uvula"]) || mat.contains("mouth") { return SemanticClass::OralCavity; }
    let skin_base = has_base(&["skin"]);
    if !skin_base && has(&["lash", "cilia"]) { return SemanticClass::Lash; }
    if !skin_base && has(&["brow"]) { return SemanticClass::Brow; }
    if !skin_base && (has(&["beard", "mustache", "stubble"])
        || (has(&["__pilus_"]) && !has(&["scalp", "hair", "crinis", "crown", "brow", "lash"])))
    { return SemanticClass::Beard; }
    if !skin_base && has(&["cornea"]) && !has(&["eyelid", "brow", "lash"]) { return SemanticClass::Cornea; }
    if !skin_base && (has(&["__specula_eyes", "iris", "sclera", "pupil"]) || (has(&["eye"]) && !has(&["eyelid", "brow", "lash"]))) { return SemanticClass::Eye; }
    if !skin_base && has(&["hair", "pilus", "scalp", "crinis", "crown", "mane", "fur"]) {
        return if has(&["__pilus_cards", "hair_card", "cards", "card_"]) { SemanticClass::HairCard } else { SemanticClass::HairMass };
    }
    if has(&["bronze", "metal", "steel", "iron", "gold", "brass", "copper", "stone", "rock",
        "marble", "ceramic", "glass", "armor", "helmet", "blade", "sword", "shield", "butt_cap", "collar", "sandstone"])
    { return SemanticClass::HardSurface; }
    // Check explicit garment tokens before `"spear"`/`"wood"` so character recipe names such as
    // `linen_loincloth+ancient_spearman/woven_linen` never misclassify garments as props, while
    // keeping `"rawhide_leather"` classified as `Prop` (since `"leather"` stays after `Prop`).
    if has(&["cloth", "loin", "linen", "tunic", "fabric", "garment",
        "cloak", "cape", "robe", "skirt", "pants", "shirt", "drape"])
    { return SemanticClass::Garment; }
    if has(&["rawhide", "ash_", "shaft", "handle", "weapon", "prop", "spear", "wood"]) { return SemanticClass::Prop; }
    if has(&["belt", "leather"]) { return SemanticClass::Garment; }
    if has(&["body", "head", "skin", "torso", "figure", "shape", "eyelid"]) { return SemanticClass::Skin; }
    SemanticClass::Other
}

/// Legacy coarse semantic classifier delegating to [`classify_part`] + [`SemanticClass::coarse`].
pub fn classify_semantic_submesh(submesh_name: &str, material_name: &str) -> SemanticClass {
    classify_part(submesh_name, material_name).coarse()
}

/// Canonical Pass-2 translucent fringe predicate (hair/beard/brow/lash cards plus non-human
/// alpha foliage/fringe/glass cards that blend onto opaque neighbors without updating `draw_ids`).
pub fn is_pass2_translucent_fringe_part(part_name: &str, material_name: &str) -> bool {
    let cls = classify_part(part_name, material_name);
    if cls.is_pass2_translucent_fringe() { return true; }
    if cls.is_skin() { return false; }
    let (sm, mat) = (part_name.to_ascii_lowercase(), material_name.to_ascii_lowercase());
    ["foliage", "leaf", "leaves", "frond", "fringe", "feather", "grass", "canopy", "glass", "alpha", "cards"]
        .iter().any(|k| sm.contains(k) || mat.contains(k))
}

/// Builds a pixel-level Pass-2 translucent fringe exclusion mask (`true` = excluded pixel) by
/// disk-dilating `hair_beard_brow_ids` by `hair_erode_px` and `lash_eye_ids` by `lash_erode_px`.
pub fn build_pass2_fringe_exclusion_mask(
    width: u32, height: u32, draw_ids: &[u32],
    hair_beard_brow_ids: &[u32], hair_erode_px: u32, lash_eye_ids: &[u32], lash_erode_px: u32,
) -> Vec<bool> {
    let (w, h, n) = (width as usize, height as usize, (width as usize).saturating_mul(height as usize));
    let mut out = vec![false; n];
    if n == 0 || draw_ids.len() < n { return out; }
    for (set, rad) in [(hair_beard_brow_ids, hair_erode_px), (lash_eye_ids, lash_erode_px)] {
        if set.is_empty() { continue; }
        let seed: Vec<bool> = draw_ids[..n].iter().map(|&d| d != 0 && set.contains(&d)).collect();
        for (o, d) in out.iter_mut().zip(dilate_bool_disk(&seed, w, h, rad.min(64) as usize)) { *o |= d; }
    }
    out
}

/// Returns a copy of `draw_ids` with Pass-2 translucent fringe pixels zeroed (`0`).
pub fn apply_pass2_fringe_exclusion(
    width: u32, height: u32, draw_ids: &[u32],
    hair_beard_brow_ids: &[u32], hair_erode_px: u32, lash_eye_ids: &[u32], lash_erode_px: u32,
) -> Option<Vec<u32>> {
    let n = (width as usize).saturating_mul(height as usize);
    if (hair_beard_brow_ids.is_empty() && lash_eye_ids.is_empty()) || draw_ids.len() < n || n == 0 { return None; }
    let excl = build_pass2_fringe_exclusion_mask(width, height, draw_ids, hair_beard_brow_ids, hair_erode_px, lash_eye_ids, lash_erode_px);
    let mut ids = draw_ids[..n].to_vec();
    for (id, &hit) in ids.iter_mut().zip(&excl) { if hit { *id = 0; } }
    Some(ids)
}

/// Rasterizes triangles whose provenance `tri_loops` tag matches `exempt_loops` into a
/// pixel-aligned `Vec<bool>` mask (optionally disk-dilated by `dilate_px`) for intentional-crease
/// exemptions in `zebra_isophote` and `lit_shelf`.
#[allow(clippy::too_many_arguments)]
pub fn rasterize_loop_exempt_mask(
    asset: &AssetIR, posed_pos: &[[f32; 3]], width: u32, height: u32,
    cam_eye: [f32; 3], cam_target: [f32; 3], fov_y_deg: f32, exempt_loops: &[&str], dilate_px: u32,
) -> Vec<bool> {
    let (w, h, n) = (width as usize, height as usize, (width as usize).saturating_mul(height as usize));
    if n == 0 || posed_pos.is_empty() || exempt_loops.is_empty() { return vec![false; n]; }
    let tris = asset.geometry.indices.as_chunks::<3>().0;
    let Some(prov) = asset.provenance.as_ref() else { return vec![false; n]; };
    let tri_loops = prov.tri_to_loop_map(tris.len());
    let cam = look_cam(cam_eye, cam_target, fov_y_deg);
    let proj: Vec<Option<[f32; 3]>> = posed_pos.iter().map(|&p| cam.project(p, width, height).map(|s| [s.x, s.y, s.depth])).collect();
    let (mut zbuf, mut mask) = (vec![f32::INFINITY; n], vec![false; n]);
    for (ti, &[i0, i1, i2]) in tris.iter().enumerate() {
        let is_ex = tri_loops.get(ti).and_then(|o| *o).is_some_and(|tag| exempt_loops.contains(&tag));
        let (Some(&Some(p0)), Some(&Some(p1)), Some(&Some(p2))) = (proj.get(i0 as usize), proj.get(i1 as usize), proj.get(i2 as usize)) else { continue };
        raster_tri(p0, p1, p2, w, h, |pidx, z| if z < zbuf[pidx] { zbuf[pidx] = z; mask[pidx] = is_ex; });
    }
    dilate_bool_disk(&mask, w, h, dilate_px.min(32) as usize)
}

/// Per-submesh optical, micro-texture, specular catchlight, and HSV chromatic telemetry.
#[derive(Clone, Debug, Default)]
pub struct SubmeshOpticalStats {
    pub class: String, pub pixel_count: u32, pub mean_luma: f32, pub p10_luma: f32, pub p90_luma: f32,
    pub specular_p99_luma: f32, pub specular_p99_over_median: f32, pub micro_texture_laplacian: f32,
    pub mean_saturation: f32, pub hue_spread_deg: f32, pub mean_rgb: [f32; 3],
}

impl SubmeshOpticalStats {
    pub fn to_json(&self) -> Json {
        Json::obj([
            ("class", Json::from(self.class.as_str())), ("pixel_count", Json::from(self.pixel_count)),
            ("mean_luma", Json::from(round2(self.mean_luma))), ("p10_luma", Json::from(round2(self.p10_luma))),
            ("p90_luma", Json::from(round2(self.p90_luma))), ("specular_p99_luma", Json::from(round2(self.specular_p99_luma))),
            ("specular_p99_over_median", Json::from(round2(self.specular_p99_over_median))),
            ("micro_texture_laplacian", Json::from(round2(self.micro_texture_laplacian))),
            ("mean_saturation", Json::from(round3(self.mean_saturation))), ("hue_spread_deg", Json::from(round2(self.hue_spread_deg))),
            ("mean_rgb", Json::arr(self.mean_rgb.map(|c| Json::from(round1(c))))),
        ])
    }
}

/// Pixel-exact semantic optical report pairing software ID/depth with a Vulkan RGBA8 frame.
#[derive(Clone, Debug, Default)]
pub struct SemanticOpticalReport {
    pub width: u32, pub height: u32, pub fg_pixel_count: u32, pub fg_pixel_pct: f32,
    pub skin_pixel_count: u32, pub skin_mean_luma: f32, pub skin_p10_luma: f32, pub skin_p90_luma: f32,
    pub skin_contrast_ratio: f32, pub skin_highlight_clip_pct: f32, pub skin_micro_texture: f32, pub skin_mean_saturation: f32,
    pub eye_pixel_count: u32, pub eye_upper_shadow_ratio: Option<f32>, pub eye_catchlight_ratio: Option<f32>,
    pub teeth_pixel_count: u32, pub teeth_visible_pct_of_fg: f32, pub teeth_mean_luma: Option<f32>,
    pub teeth_mean_saturation: Option<f32>, pub teeth_micro_texture: Option<f32>,
    pub mouth_interior_pixel_count: u32, pub hair_pixel_count: u32, pub facial_hair_pixel_count: u32,
    pub hair_skin_boundary_step_p95: f32, pub hair_skin_boundary_step_p99: f32,
    pub cloth_pixel_count: u32, pub prop_pixel_count: u32,
    pub per_submesh: BTreeMap<String, SubmeshOpticalStats>,
}

impl SemanticOpticalReport {
    pub fn to_json(&self) -> Json {
        let sm_json = self.per_submesh.iter().map(|(k, v)| (k.as_str(), v.to_json())).collect::<Vec<_>>();
        let mut f = vec![
            ("width", Json::from(self.width)), ("height", Json::from(self.height)),
            ("fg_pixel_count", Json::from(self.fg_pixel_count)), ("fg_pixel_pct", Json::from(round2(self.fg_pixel_pct))),
            ("skin_pixel_count", Json::from(self.skin_pixel_count)), ("skin_mean_luma", Json::from(round2(self.skin_mean_luma))),
            ("skin_p10_luma", Json::from(round2(self.skin_p10_luma))), ("skin_p90_luma", Json::from(round2(self.skin_p90_luma))),
            ("skin_contrast_ratio", Json::from(round2(self.skin_contrast_ratio))), ("skin_highlight_clip_pct", Json::from(round2(self.skin_highlight_clip_pct))),
            ("skin_micro_texture", Json::from(round2(self.skin_micro_texture))), ("skin_mean_saturation", Json::from(round3(self.skin_mean_saturation))),
            ("eye_pixel_count", Json::from(self.eye_pixel_count)), ("teeth_pixel_count", Json::from(self.teeth_pixel_count)),
            ("teeth_visible_pct_of_fg", Json::from(round2(self.teeth_visible_pct_of_fg))),
            ("mouth_interior_pixel_count", Json::from(self.mouth_interior_pixel_count)),
            ("hair_pixel_count", Json::from(self.hair_pixel_count)), ("facial_hair_pixel_count", Json::from(self.facial_hair_pixel_count)),
            ("hair_skin_boundary_step_p95", Json::from(round2(self.hair_skin_boundary_step_p95))),
            ("hair_skin_boundary_step_p99", Json::from(round2(self.hair_skin_boundary_step_p99))),
            ("cloth_pixel_count", Json::from(self.cloth_pixel_count)), ("prop_pixel_count", Json::from(self.prop_pixel_count)),
            ("per_submesh", Json::obj(sm_json)),
        ];
        if let Some(v) = self.eye_upper_shadow_ratio { f.push(("eye_upper_shadow_ratio", Json::from(round3(v)))); }
        if let Some(v) = self.eye_catchlight_ratio { f.push(("eye_catchlight_ratio", Json::from(round2(v)))); }
        if let Some(v) = self.teeth_mean_luma { f.push(("teeth_mean_luma", Json::from(round2(v)))); }
        if let Some(v) = self.teeth_mean_saturation { f.push(("teeth_mean_saturation", Json::from(round3(v)))); }
        if let Some(v) = self.teeth_micro_texture { f.push(("teeth_micro_texture", Json::from(round2(v)))); }
        Json::obj(f)
    }
}

/// Audits one `AssetIR` at `posed_pos` against its paired Vulkan RGBA8 `frame`.
pub fn audit_semantic_optical(
    asset: &AssetIR, posed_pos: &[[f32; 3]], frame: RealtimeFrame<'_>,
    cam_eye: [f32; 3], cam_target: [f32; 3], fov_y_deg: f32,
) -> SemanticOpticalReport {
    audit_live_scene_semantic_optical(&[(asset, posed_pos)], frame, cam_eye, cam_target, fov_y_deg)
}

/// Audits any multi-entity live-posed Vulkan scene `actors = &[(&AssetIR, &world_posed_pos)]`
/// pixel-for-pixel against the paired Vulkan RGBA8 `frame`.
pub fn audit_live_scene_semantic_optical(
    actors: &[(&AssetIR, &[[f32; 3]])], frame: RealtimeFrame<'_>,
    cam_eye: [f32; 3], cam_target: [f32; 3], fov_y_deg: f32,
) -> SemanticOpticalReport {
    let (w, h) = (frame.width as usize, frame.height as usize);
    let mut rep = SemanticOpticalReport { width: frame.width, height: frame.height, ..Default::default() };
    if w == 0 || h == 0 || frame.rgba.len() < w * h * 4 || actors.is_empty() { return rep; }

    let (cam, px_count) = (look_cam(cam_eye, cam_target, fov_y_deg), w * h);
    let (mut top_d, mut top_sm, mut top_cls) = (vec![f32::INFINITY; px_count], vec![u16::MAX; px_count], vec![SemanticClass::Background; px_count]);
    let mut top_is_lash = vec![false; px_count];
    let (mut sol_d, mut sol_sm, mut sol_cls) = (vec![f32::INFINITY; px_count], vec![u16::MAX; px_count], vec![SemanticClass::Background; px_count]);
    let (mut sm_classes, mut sm_names, mut name_seen) = (Vec::new(), Vec::new(), BTreeMap::<String, usize>::new());

    for &(asset, posed_pos) in actors {
        if posed_pos.is_empty() { continue; }
        let proj: Vec<Option<[f32; 3]>> = posed_pos.iter().map(|&p| cam.project(p, frame.width, frame.height).map(|s| [s.x, s.y, s.depth])).collect();
        let indices = &asset.geometry.indices;
        for (si, sm) in asset.geometry.submeshes.iter().enumerate() {
            let mat_name = asset.materials.get(sm.material_index).map_or("", |m| m.name.as_str());
            let fine_cls = classify_part(&sm.name, mat_name);
            let is_lash = fine_cls.is_lash();
            let (cls, global_si) = (fine_cls.coarse(), sm_names.len());
            let base_key = if sm.name.is_empty() { format!("{}_sm{si}", asset.id) } else { sm.name.clone() };
            let cnt = name_seen.entry(base_key.clone()).or_insert(0);
            sm_names.push(if *cnt == 0 { base_key } else { format!("{base_key}#{cnt}") });
            *cnt += 1; sm_classes.push(cls);
            let (is_hair, si_u16) = (cls.is_alpha_hair(), global_si.min(u16::MAX as usize - 1) as u16);
            let (start, end) = (sm.first_index as usize, (sm.first_index as usize + sm.index_count as usize).min(indices.len()));
            for tri in indices[start..end].as_chunks::<3>().0 {
                let (Some(&Some(p0)), Some(&Some(p1)), Some(&Some(p2))) = (proj.get(tri[0] as usize), proj.get(tri[1] as usize), proj.get(tri[2] as usize)) else { continue };
                raster_tri(p0, p1, p2, w, h, |pidx, z| {
                    if z < top_d[pidx] { top_d[pidx] = z; top_sm[pidx] = si_u16; top_cls[pidx] = cls; top_is_lash[pidx] = is_lash; }
                    if !is_hair && z < sol_d[pidx] { sol_d[pidx] = z; sol_sm[pidx] = si_u16; sol_cls[pidx] = cls; }
                });
            }
        }
    }

    let (mut final_cls, mut final_sm, mut bg_sum, mut bg_n) = (top_cls, top_sm, [0.0f64; 3], 0u32);
    for (pidx, &c) in final_cls.iter().enumerate() {
        if c == SemanticClass::Background { let o = pidx * 4; for k in 0..3 { bg_sum[k] += frame.rgba[o + k] as f64; } bg_n += 1; }
    }
    let bg_rgb = if bg_n > 0 { [0, 1, 2].map(|k| (bg_sum[k] / bg_n as f64) as f32) } else { [24.0, 26.0, 32.0] };
    let mut lumas_img = vec![0.0f32; px_count];
    for pidx in 0..px_count {
        let o = pidx * 4;
        let rgb = [frame.rgba[o] as f32, frame.rgba[o + 1] as f32, frame.rgba[o + 2] as f32];
        lumas_img[pidx] = luma(rgb);
        if final_cls[pidx].is_alpha_hair() {
            if sol_cls[pidx] != SemanticClass::Background {
                // Alpha-tested eyelash cards drape directly over the visible superior eyeball:
                // filtering by `luma > 92` (the skin-vs-dark-hair heuristic) censors properly
                // shadowed upper sclera and dark iris pixels as `FacialHair` while letting only
                // bright sclera/catchlight pixels through as `Eye`, biasing `eye_upper_shadow_ratio`
                // upward above 1.0. Unmask transparent lash cards over solid `Eye` directly while
                // opaque eyelid skin still occludes the hidden upper globe in `sol_cls`.
                if (top_is_lash[pidx] && sol_cls[pidx] == SemanticClass::Eye)
                    || (lumas_img[pidx] > 92.0 && rgb[0] >= rgb[2])
                {
                    final_cls[pidx] = sol_cls[pidx];
                    final_sm[pidx] = sol_sm[pidx];
                }
            } else if (rgb[0] - bg_rgb[0]).abs() + (rgb[1] - bg_rgb[1]).abs() + (rgb[2] - bg_rgb[2]).abs() < 16.0 {
                final_cls[pidx] = SemanticClass::Background; final_sm[pidx] = u16::MAX;
            }
        }
    }

    #[derive(Default)]
    struct SmAcc { lumas: Vec<f32>, rgb_sum: [f64; 3], sat_sum: f64, hue_cos: f64, hue_sin: f64, hue_n: u32, lap_sum: f64, lap_n: u32 }
    let (mut skin_lumas, mut skin_clipped, mut skin_sat_sum, mut skin_lap_sum, mut skin_lap_n) = (Vec::new(), 0u32, 0.0f64, 0.0f64, 0u32);
    let (mut eye_lumas, mut eye_ys) = (Vec::new(), Vec::<(usize, f32)>::new());
    let (mut teeth_luma_sum, mut teeth_sat_sum, mut teeth_lap_sum, mut teeth_lap_n) = (0.0f64, 0.0f64, 0.0f64, 0u32);
    let mut sm_accum = BTreeMap::<usize, SmAcc>::new();

    for y in 0..h {
        let row = y * w;
        for x in 0..w {
            let (pidx, cls) = (row + x, final_cls[row + x]);
            if cls == SemanticClass::Background { continue; }
            rep.fg_pixel_count += 1;
            let o = pidx * 4;
            let rgb = [frame.rgba[o] as f32, frame.rgba[o + 1] as f32, frame.rgba[o + 2] as f32];
            let (l, (hue_deg, sat), sm_i) = (lumas_img[pidx], rgb_to_hs(rgb), final_sm[pidx] as usize);
            let lap = (x > 0 && x + 1 < w && y > 0 && y + 1 < h && [pidx - 1, pidx + 1, pidx - w, pidx + w].iter().all(|&ni| final_sm[ni] == final_sm[pidx]))
                .then(|| (4.0 * l - lumas_img[pidx - 1] - lumas_img[pidx + 1] - lumas_img[pidx - w] - lumas_img[pidx + w]).abs());
            match cls.coarse() {
                SemanticClass::Skin => {
                    rep.skin_pixel_count += 1; skin_lumas.push(l); skin_sat_sum += sat as f64;
                    if let Some(lp) = lap { skin_lap_sum += lp as f64; skin_lap_n += 1; }
                    if rgb[0] >= 248.0 && rgb[1] >= 248.0 && rgb[2] >= 248.0 { skin_clipped += 1; }
                }
                SemanticClass::Eye => { rep.eye_pixel_count += 1; eye_lumas.push(l); eye_ys.push((y, l)); }
                SemanticClass::Teeth => if l >= 115.0 && sat <= 0.30 {
                    rep.teeth_pixel_count += 1; teeth_luma_sum += l as f64; teeth_sat_sum += sat as f64;
                    if let Some(lp) = lap { teeth_lap_sum += lp as f64; teeth_lap_n += 1; }
                } else { rep.mouth_interior_pixel_count += 1; },
                SemanticClass::MouthInterior => rep.mouth_interior_pixel_count += 1,
                SemanticClass::Hair => rep.hair_pixel_count += 1,
                SemanticClass::FacialHair => rep.facial_hair_pixel_count += 1,
                SemanticClass::Cloth => rep.cloth_pixel_count += 1,
                SemanticClass::Prop => rep.prop_pixel_count += 1,
                _ => {}
            }
            if sm_i < sm_names.len() {
                let e = sm_accum.entry(sm_i).or_default();
                e.lumas.push(l); for k in 0..3 { e.rgb_sum[k] += rgb[k] as f64; } e.sat_sum += sat as f64;
                if sat > 0.04 { let (sh, ch) = dmath::sin_cos_f64(f64::from(hue_deg).to_radians()); e.hue_sin += sh; e.hue_cos += ch; e.hue_n += 1; }
                if let Some(lp) = lap { e.lap_sum += lp as f64; e.lap_n += 1; }
            }
        }
    }

    rep.fg_pixel_pct = (rep.fg_pixel_count as f32 / px_count as f32) * 100.0;
    if !skin_lumas.is_empty() {
        rep.skin_mean_luma = (skin_lumas.iter().map(|&v| v as f64).sum::<f64>() / skin_lumas.len() as f64) as f32;
        rep.skin_mean_saturation = (skin_sat_sum / skin_lumas.len() as f64) as f32;
        if skin_lap_n > 0 { rep.skin_micro_texture = (skin_lap_sum / skin_lap_n as f64) as f32; }
        skin_lumas.sort_by(f32::total_cmp);
        rep.skin_p10_luma = percentile(&skin_lumas, 0.10); rep.skin_p90_luma = percentile(&skin_lumas, 0.90);
        rep.skin_contrast_ratio = rep.skin_p90_luma / rep.skin_p10_luma.max(4.0);
        rep.skin_highlight_clip_pct = (skin_clipped as f32 / skin_lumas.len() as f32) * 100.0;
    }
    if rep.teeth_pixel_count > 0 {
        rep.teeth_mean_luma = Some((teeth_luma_sum / rep.teeth_pixel_count as f64) as f32);
        rep.teeth_mean_saturation = Some((teeth_sat_sum / rep.teeth_pixel_count as f64) as f32);
        rep.teeth_visible_pct_of_fg = (rep.teeth_pixel_count as f32 / rep.fg_pixel_count.max(1) as f32) * 100.0;
        if teeth_lap_n > 0 { rep.teeth_micro_texture = Some((teeth_lap_sum / teeth_lap_n as f64) as f32); }
    }
    if eye_lumas.len() >= 12 {
        eye_lumas.sort_by(f32::total_cmp);
        let p50_eye = percentile(&eye_lumas, 0.50);
        let catchlight = percentile(&eye_lumas, 0.99) / p50_eye.max(8.0);
        rep.eye_catchlight_ratio = Some(catchlight);
        let (y_min, y_max) = (eye_ys.iter().map(|&(y, _)| y).min().unwrap_or(0), eye_ys.iter().map(|&(y, _)| y).max().unwrap_or(0));
        if y_max >= y_min + 3 {
            let cut = y_min + ((y_max - y_min) * 30 / 100).max(1);
            let (mut ts, mut tn, mut bs, mut bn) = (0.0f64, 0u32, 0.0f64, 0u32);
            for &(y, l) in &eye_ys {
                if y <= cut { ts += l as f64; tn += 1; } else { bs += l as f64; bn += 1; }
            }
            if tn > 0 && bn > 0 && (bs / bn as f64) as f32 > 4.0 { rep.eye_upper_shadow_ratio = Some((ts / tn as f64) as f32 / (bs / bn as f64) as f32); }
        }
    }

    let mut boundary_steps = Vec::new();
    for y in 0..h.saturating_sub(1) {
        let row = y * w;
        for x in 0..w.saturating_sub(1) {
            let (pidx, c0) = (row + x, final_cls[row + x]);
            if !c0.is_skin() && !c0.is_alpha_hair() { continue; }
            for nidx in [pidx + 1, pidx + w] {
                let c1 = final_cls[nidx];
                if (c0.is_skin() && c1.is_alpha_hair()) || (c0.is_alpha_hair() && c1.is_skin()) { boundary_steps.push((lumas_img[pidx] - lumas_img[nidx]).abs()); }
            }
        }
    }
    boundary_steps.sort_by(f32::total_cmp);
    rep.hair_skin_boundary_step_p95 = percentile(&boundary_steps, 0.95);
    rep.hair_skin_boundary_step_p99 = percentile(&boundary_steps, 0.99);

    for (sm_i, mut acc) in sm_accum {
        let n = acc.lumas.len() as u32; if n == 0 { continue; }
        let sum: f64 = acc.lumas.iter().map(|&v| v as f64).sum();
        acc.lumas.sort_by(f32::total_cmp);
        let (med, p99) = (percentile(&acc.lumas, 0.50).max(4.0), percentile(&acc.lumas, 0.99));
        let hue_spread = if acc.hue_n > 0 {
            let r_len = ((acc.hue_cos * acc.hue_cos + acc.hue_sin * acc.hue_sin).sqrt() / acc.hue_n as f64).clamp(1e-6, 1.0);
            ((-2.0 * dmath::ln_f64(r_len)).max(0.0).sqrt() * (180.0 / core::f64::consts::PI)) as f32
        } else { 0.0 };
        rep.per_submesh.insert(sm_names[sm_i].clone(), SubmeshOpticalStats {
            class: sm_classes[sm_i].as_str().to_owned(), pixel_count: n, mean_luma: (sum / n as f64) as f32,
            p10_luma: percentile(&acc.lumas, 0.10), p90_luma: percentile(&acc.lumas, 0.90),
            specular_p99_luma: p99, specular_p99_over_median: p99 / med,
            micro_texture_laplacian: if acc.lap_n > 0 { (acc.lap_sum / acc.lap_n as f64) as f32 } else { 0.0 },
            mean_saturation: (acc.sat_sum / n as f64) as f32, hue_spread_deg: hue_spread,
            mean_rgb: [0, 1, 2].map(|k| (acc.rgb_sum[k] / n as f64) as f32),
        });
    }
    rep
}

fn look_cam(eye: [f32; 3], target: [f32; 3], fov_y_deg: f32) -> Camera {
    let d = math3::sub(target, eye);
    let up = if (d[1] / math3::length(d).max(1e-6)).abs() > 0.96 { [0.0, 0.0, -1.0] } else { [0.0, 1.0, 0.0] };
    Camera::look_at(eye, target, up, Projection::Perspective { fov_y_deg, near: 0.05, far: 100.0 })
}

fn raster_tri(p0: [f32; 3], p1: [f32; 3], p2: [f32; 3], w: usize, h: usize, mut visit: impl FnMut(usize, f32)) {
    let area = edge_fn(p0, p1, p2); if area.abs() < 1e-4 { return; }
    let inv_a = 1.0 / area;
    let (x0, x1) = (dmath::floor(p0[0].min(p1[0]).min(p2[0])).max(0.0) as usize, (dmath::ceil(p0[0].max(p1[0]).max(p2[0])) as usize).min(w - 1));
    let (y0, y1) = (dmath::floor(p0[1].min(p1[1]).min(p2[1])).max(0.0) as usize, (dmath::ceil(p0[1].max(p1[1]).max(p2[1])) as usize).min(h - 1));
    if x0 > x1 || y0 > y1 { return; }
    for y in y0..=y1 {
        let (py, row) = (y as f32 + 0.5, y * w);
        for x in x0..=x1 {
            let pt = [x as f32 + 0.5, py, 0.0];
            let w0 = edge_fn(p1, p2, pt) * inv_a; if w0 < -1e-4 { continue; }
            let w1 = edge_fn(p2, p0, pt) * inv_a; if w1 < -1e-4 { continue; }
            let w2 = 1.0 - w0 - w1; if w2 < -1e-4 { continue; }
            visit(row + x, w0 * p0[2] + w1 * p1[2] + w2 * p2[2]);
        }
    }
}

pub(crate) fn dilate_bool_disk(src: &[bool], w: usize, h: usize, r: usize) -> Vec<bool> {
    if r == 0 || !src.iter().any(|&b| b) { return src.to_vec(); }
    let (mut out, ri, r2) = (vec![false; w * h], r as i32, (r * r) as i32);
    for y in 0..h as i32 { for x in 0..w as i32 {
        if !src[y as usize * w + x as usize] { continue; }
        for dy in -ri..=ri { let ny = y + dy; if ny < 0 || ny >= h as i32 { continue; }
            for dx in -ri..=ri { let nx = x + dx; if dx * dx + dy * dy <= r2 && nx >= 0 && nx < w as i32 { out[ny as usize * w + nx as usize] = true; } }
        }
    } }
    out
}

#[inline] fn edge_fn(a: [f32; 3], b: [f32; 3], c: [f32; 3]) -> f32 { (c[0] - a[0]) * (b[1] - a[1]) - (c[1] - a[1]) * (b[0] - a[0]) }
#[inline] fn luma(rgb: [f32; 3]) -> f32 { 0.2126 * rgb[0] + 0.7152 * rgb[1] + 0.0722 * rgb[2] }
#[inline] fn rgb_to_hs(rgb: [f32; 3]) -> (f32, f32) {
    let (max_c, min_c) = (rgb[0].max(rgb[1]).max(rgb[2]), rgb[0].min(rgb[1]).min(rgb[2]));
    let d = max_c - min_c; if max_c < 1.0 || d < 1e-4 { return (0.0, 0.0); }
    let h = if (max_c - rgb[0]).abs() < 1e-4 { 60.0 * (((rgb[1] - rgb[2]) / d) % 6.0) }
        else if (max_c - rgb[1]).abs() < 1e-4 { 60.0 * ((rgb[2] - rgb[0]) / d + 2.0) }
        else { 60.0 * ((rgb[0] - rgb[1]) / d + 4.0) };
    (if h < 0.0 { h + 360.0 } else { h }, d / max_c)
}
fn percentile(s: &[f32], q: f32) -> f32 { if s.is_empty() { 0.0 } else { s[(dmath::round(((s.len() - 1) as f32) * q.clamp(0.0, 1.0)) as usize).min(s.len() - 1)] } }
fn round1(v: f32) -> f32 { dmath::round(v * 10.0) * 0.1 }
fn round2(v: f32) -> f32 { dmath::round(v * 100.0) * 0.01 }
fn round3(v: f32) -> f32 { dmath::round(v * 1000.0) * 0.001 }

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn single_source_classify_part_covers_all_classes_and_preserves_legacy_coarse_parity() {
        let cases = [
            ("body", "skin_warrior", SemanticClass::Skin, SemanticClass::Skin),
            ("skin:head", "skin+__atlas_skin", SemanticClass::Skin, SemanticClass::Skin),
            ("upper_lid_l", "eyelid", SemanticClass::Skin, SemanticClass::Skin),
            ("__specula_eyes", "__specula_eyes", SemanticClass::Eye, SemanticClass::Eye),
            ("cornea_l", "cornea_wet", SemanticClass::Cornea, SemanticClass::Eye),
            ("__specula_teeth:oral", "__specula_teeth+__atlas", SemanticClass::Teeth, SemanticClass::Teeth),
            ("gingiva_upper", "gingiva_mat", SemanticClass::Gingiva, SemanticClass::MouthInterior),
            ("__specula_mouth_tongue", "__specula_mouth_tongue+atlas", SemanticClass::Tongue, SemanticClass::MouthInterior),
            ("oral_cavity:oral", "__specula_oral", SemanticClass::OralCavity, SemanticClass::MouthInterior),
            ("__pilus_cards_hair", "hair_dark", SemanticClass::HairCard, SemanticClass::Hair),
            ("__pilus_mass_hair", "hair_dark", SemanticClass::HairMass, SemanticClass::Hair),
            ("beard_dark+__pilus_mass_beard", "beard_dark", SemanticClass::Beard, SemanticClass::FacialHair),
            ("mustache_cards", "hair_dark+__pilus_cards_mustache_01", SemanticClass::Beard, SemanticClass::FacialHair),
            ("brows_dark", "brow_dark+__pilus_cards_brow", SemanticClass::Brow, SemanticClass::FacialHair),
            ("lashes_dark", "lash_dark", SemanticClass::Lash, SemanticClass::FacialHair),
            ("loincloth", "linen_loincloth", SemanticClass::Garment, SemanticClass::Cloth),
            ("shaft", "ash_shaft", SemanticClass::Prop, SemanticClass::Prop),
            ("bronze_blade", "hammered_bronze", SemanticClass::HardSurface, SemanticClass::Prop),
            ("__specula_nails", "__specula_nails", SemanticClass::Nail, SemanticClass::Nail),
            ("mystery_part", "mystery_mat", SemanticClass::Other, SemanticClass::Other),
        ];
        for (p, m, fine, coarse) in cases {
            assert_eq!(classify_part(p, m), fine, "fine mismatch for ({p}, {m})");
            assert_eq!(classify_semantic_submesh(p, m), coarse, "coarse mismatch for ({p}, {m})");
        }
        assert!(is_pass2_translucent_fringe_part("foliage_card", "leaf_card"));
        assert!(!is_pass2_translucent_fringe_part("body", "skin_warrior"));
        let mut ids = vec![1u32; 16 * 16];
        ids[8 * 16 + 8] = 2;
        let masked = apply_pass2_fringe_exclusion(16, 16, &ids, &[2], 2, &[], 0).expect("masked");
        assert_eq!(masked[8 * 16 + 8], 0);
        assert_eq!(masked[8 * 16 + 10], 0);
        assert_eq!(masked[0], 1);
    }
}
