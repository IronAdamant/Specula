//! Semantic Map Zoom (`Macro -> Region -> Micro`), canonical region tables, 3-layer overlay
//! scoping (nodes, skeleton bones, calipers), auto-framing, and `auto_closeups` contact-sheet
//! packing (`docs/design/REALISM_SIGHT_HANDLES.md` §4.2).

use specula_core::math::{Mat4, Vec3};
use specula_model::nervus::vinculum::Kind;

use crate::orbit;
use crate::sight::Camera;

use super::inspect::{Caliper, ModernData, ModernKind, ModernNode, RigBoneSeg};

/// Semantic zoom level for `sight_nodes`.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum ZoomLevel {
    Macro,
    Region,
    Micro,
}

impl ZoomLevel {
    pub fn parse(s: &str) -> Option<Self> {
        match s {
            "macro" => Some(Self::Macro),
            "region" => Some(Self::Region),
            "micro" => Some(Self::Micro),
            _ => None,
        }
    }

    pub const fn as_str(self) -> &'static str {
        match self {
            Self::Macro => "macro",
            Self::Region => "region",
            Self::Micro => "micro",
        }
    }
}

pub const ZOOM_LEVELS: [&str; 3] = ["macro", "region", "micro"];

/// Canonical human zoom regions (REALISM_SIGHT_HANDLES.md §4.2).
pub const HUMAN_REGIONS: [&str; 16] = [
    "full_body",
    "head",
    "face",
    "eyes",
    "mouth",
    "nose",
    "ears",
    "torso",
    "pelvis_hips",
    "arms",
    "hand_l",
    "hand_r",
    "legs",
    "foot_l",
    "foot_r",
    "hair",
];

/// Canonical creature zoom regions (REALISM_SIGHT_HANDLES.md §4.2).
pub const CREATURE_REGIONS: [&str; 8] = [
    "full_body",
    "head_snout",
    "mouth_jaw",
    "trunk",
    "forelegs",
    "hindlegs",
    "tail",
    "mane",
];

/// The 19 core human skeleton bones shown at `macro` zoom (suppressing facial expression and
/// articulated finger micro-bones so macro views have zero clutter).
const CORE_HUMAN_BONES: [&str; 19] = [
    "root", "hips", "spine", "chest", "neck", "head", "jaw",
    "upperarm_l", "upperarm_r", "forearm_l", "forearm_r", "hand_l", "hand_r",
    "thigh_l", "thigh_r", "shin_l", "shin_r", "foot_l", "foot_r",
];

/// Whether `name` is a known region in either the human or creature table.
pub fn is_known_region(name: &str) -> bool {
    HUMAN_REGIONS.contains(&name) || CREATURE_REGIONS.contains(&name)
}

/// Whether `name` is valid for `kind`.
pub fn is_valid_region_for(kind: ModernKind, name: &str) -> bool {
    match kind {
        ModernKind::HomoBody | ModernKind::HomoHead => HUMAN_REGIONS.contains(&name),
        ModernKind::BodyPlan => CREATURE_REGIONS.contains(&name),
    }
}

/// Effective `(zoom, region)` resolved from `Ask` (when `focus_anomaly` is set, forces `Micro`
/// on the focused anomaly's region).
pub fn effective_scope<'a>(
    data: &'a ModernData,
    zoom: Option<ZoomLevel>,
    region: Option<&'a str>,
    focus_anomaly: Option<usize>,
) -> (Option<ZoomLevel>, Option<&'a str>) {
    if let Some(idx) = focus_anomaly {
        if let Some(a) = data.anomalies.get(idx) {
            return (Some(ZoomLevel::Micro), Some(a.region.as_str()));
        }
    }
    if let Some(r) = region {
        let z = zoom.unwrap_or(if r == "full_body" { ZoomLevel::Macro } else { ZoomLevel::Region });
        return (Some(z), Some(r));
    }
    (zoom, None)
}

// =================================================================================================
// 3-Layer Overlay Scoping: Bones, Nodes, Calipers

fn human_bone_matches(bone: &str, region: &str) -> bool {
    let b = bone.to_ascii_lowercase();
    match region {
        "full_body" => true,
        "head" => b == "neck" || b == "head" || b == "jaw" || b.contains("brow") || b.contains("eye") || b.contains("cheek") || b.contains("mouth") || b.contains("lip") || b.contains("nose") || b.contains("chin") || b.contains("tongue"),
        "face" => b == "head" || b == "jaw" || b.contains("brow") || b.contains("eye") || b.contains("cheek") || b.contains("mouth") || b.contains("lip") || b.contains("nose") || b.contains("chin") || b.contains("tongue"),
        "eyes" => b.contains("eye") || b.contains("brow"),
        "mouth" => b == "jaw" || b.contains("mouth") || b.contains("lip") || b.contains("chin") || b.contains("tongue"),
        "nose" => b.contains("nose"),
        "ears" => b.contains("ear"),
        "torso" => matches!(b.as_str(), "hips" | "spine" | "chest" | "neck" | "upperarm_l" | "upperarm_r"),
        "pelvis_hips" => matches!(b.as_str(), "root" | "hips" | "spine" | "thigh_l" | "thigh_r"),
        "arms" => b.contains("arm") || b.contains("hand"),
        "hand_l" => b == "forearm_l" || b == "hand_l" || ((b.starts_with("thumb") || b.starts_with("index") || b.starts_with("middle") || b.starts_with("ring") || b.starts_with("pinky")) && b.ends_with("_l")),
        "hand_r" => b == "forearm_r" || b == "hand_r" || ((b.starts_with("thumb") || b.starts_with("index") || b.starts_with("middle") || b.starts_with("ring") || b.starts_with("pinky")) && b.ends_with("_r")),
        "legs" => b.contains("thigh") || b.contains("shin") || b.contains("foot") || b == "hips",
        "foot_l" => b == "shin_l" || b == "foot_l" || (b.contains("toe") && b.ends_with("_l")),
        "foot_r" => b == "shin_r" || b == "foot_r" || (b.contains("toe") && b.ends_with("_r")),
        "hair" => b == "head" || b == "neck" || b.contains("hair") || b.contains("strand") || b.contains("ponytail"),
        _ => true,
    }
}

fn creature_bone_matches(bone: &str, region: &str) -> bool {
    let b = bone.to_ascii_lowercase();
    match region {
        "full_body" => true,
        "head_snout" => b.contains("head") || b.contains("jaw") || b.contains("neck") || b.contains("snout") || b.contains("ear"),
        "mouth_jaw" => b.contains("head") || b.contains("jaw") || b.contains("mouth"),
        "trunk" => b == "root" || b.contains("pelvis") || b.contains("spine") || b.contains("chest") || b.contains("neck"),
        "forelegs" => b.contains("front") || b.contains("fore") || b.contains("wing") || b.contains("chest"),
        "hindlegs" => b.contains("hind") || b.contains("rear") || b.contains("pelvis"),
        "tail" => b.contains("tail") || b.contains("pelvis"),
        "mane" => b.contains("neck") || b.contains("head") || b.contains("chest") || b.contains("mane"),
        _ => true,
    }
}

/// Whether skeleton bone `bone` is in scope for `(zoom, region)`.
pub fn bone_in_scope(bone: &RigBoneSeg, kind: ModernKind, zoom: Option<ZoomLevel>, region: Option<&str>) -> bool {
    let Some(z) = zoom else { return true };
    let reg = region.unwrap_or("full_body");
    if z == ZoomLevel::Macro && reg == "full_body" {
        return match kind {
            ModernKind::HomoBody | ModernKind::HomoHead => CORE_HUMAN_BONES.contains(&bone.name.as_str()),
            ModernKind::BodyPlan => true,
        };
    }
    match kind {
        ModernKind::HomoBody | ModernKind::HomoHead => human_bone_matches(&bone.name, reg),
        ModernKind::BodyPlan => creature_bone_matches(&bone.name, reg),
    }
}

/// Whether node `n` is in scope for `(zoom, region)`.
pub fn node_in_scope(n: &ModernNode, kind: ModernKind, zoom: Option<ZoomLevel>, region: Option<&str>) -> bool {
    let Some(z) = zoom else { return true };
    let reg = region.unwrap_or("full_body");
    if z == ZoomLevel::Macro && reg == "full_body" {
        return match kind {
            ModernKind::HomoBody => {
                // Core joints + body stations only: zero facial landmark or finger clutter.
                match n.kind {
                    Kind::Joint => CORE_HUMAN_BONES.contains(&n.bone.as_str()),
                    Kind::Station => true,
                    Kind::Landmark | Kind::Place | Kind::Extreme => false,
                }
            }
            ModernKind::HomoHead => n.kind == Kind::Joint || n.name.contains("glabella") || n.name.contains("sellion") || n.name.contains("menton") || n.name.contains("zygion"),
            ModernKind::BodyPlan => n.kind != Kind::Landmark || n.name.starts_with("trunk.") || n.name.starts_with("mouth."),
        };
    }
    let name = n.name.to_ascii_lowercase();
    match kind {
        ModernKind::HomoBody | ModernKind::HomoHead => match reg {
            "full_body" => true,
            "head" => name.starts_with("head.") || name == "body.vertex" || name == "body.cervicale" || human_bone_matches(&n.bone, "head"),
            "face" => name.starts_with("head.") && !name.contains(".ear_") && !name.contains(".hair.") || (n.kind == Kind::Joint && human_bone_matches(&n.bone, "face")),
            "eyes" => name.contains(".eye_") || name.contains(".brow_") || name.contains("glabella") || name.contains("sellion") || (n.kind == Kind::Joint && human_bone_matches(&n.bone, "eyes")),
            "mouth" => name.contains(".mouth.") || name.contains(".chin.") || name.contains("menton") || name.contains("subnasale") || (n.kind == Kind::Joint && human_bone_matches(&n.bone, "mouth")),
            "nose" => name.contains(".nose.") || name.contains("sellion") || name.contains("subnasale") || name.contains("glabella") || (n.kind == Kind::Joint && human_bone_matches(&n.bone, "nose")),
            "ears" => name.contains(".ear_") || name.contains("tragion") || (n.kind == Kind::Joint && n.bone == "head"),
            "torso" => name.starts_with("body.chest") || name.starts_with("body.waist") || name.starts_with("body.acromion") || name.starts_with("torso.") || (n.kind == Kind::Joint && human_bone_matches(&n.bone, "torso")),
            "pelvis_hips" => name.starts_with("body.hip") || name.starts_with("body.glute") || name.starts_with("body.waist") || (n.kind == Kind::Joint && human_bone_matches(&n.bone, "pelvis_hips")),
            "arms" => name.contains("acromion") || name.contains("hand") || (n.kind == Kind::Joint && human_bone_matches(&n.bone, "arms")),
            "hand_l" => name.contains("hand_l") || name.contains("hand_tip_l") || (n.kind == Kind::Joint && human_bone_matches(&n.bone, "hand_l")),
            "hand_r" => name.contains("hand_r") || name.contains("hand_tip_r") || (n.kind == Kind::Joint && human_bone_matches(&n.bone, "hand_r")),
            "legs" => name.contains("foot") || name.contains("hip") || (n.kind == Kind::Joint && human_bone_matches(&n.bone, "legs")),
            "foot_l" => name.contains("foot_l") || name.contains("foot_toe_l") || (n.kind == Kind::Joint && human_bone_matches(&n.bone, "foot_l")),
            "foot_r" => name.contains("foot_r") || name.contains("foot_toe_r") || (n.kind == Kind::Joint && human_bone_matches(&n.bone, "foot_r")),
            "hair" => name.contains("hair") || name.contains("trichion") || name == "body.vertex" || (n.kind == Kind::Joint && human_bone_matches(&n.bone, "hair")),
            _ => true,
        },
        ModernKind::BodyPlan => match reg {
            "full_body" => true,
            "head_snout" => name.contains("head") || name.contains("snout") || name.contains("mouth") || name.contains("ear") || name.contains("eye") || creature_bone_matches(&n.bone, "head_snout"),
            "mouth_jaw" => name.contains("mouth") || name.contains("jaw") || name.contains("lip") || creature_bone_matches(&n.bone, "mouth_jaw"),
            "trunk" => name.starts_with("trunk.") || creature_bone_matches(&n.bone, "trunk"),
            "forelegs" => name.contains("front") || name.contains("fore") || name.contains("wing") || creature_bone_matches(&n.bone, "forelegs"),
            "hindlegs" => name.contains("hind") || name.contains("rear") || creature_bone_matches(&n.bone, "hindlegs"),
            "tail" => name.contains("tail") || creature_bone_matches(&n.bone, "tail"),
            "mane" => name.contains("mane") || name.contains("neck") || name.contains("withers") || creature_bone_matches(&n.bone, "mane"),
            _ => true,
        },
    }
}

/// Whether caliper `c` is in scope for `(zoom, region)`.
pub fn caliper_in_scope(c: &Caliper, kind: ModernKind, zoom: Option<ZoomLevel>, region: Option<&str>) -> bool {
    let Some(z) = zoom else { return true };
    let reg = region.unwrap_or("full_body");
    let n = c.name.as_str();
    if z == ZoomLevel::Macro && reg == "full_body" {
        return match kind {
            ModernKind::HomoBody => matches!(
                n,
                "stature" | "shoulder_breadth" | "chest_breadth" | "waist_breadth" | "hip_breadth" | "arm_length_l" | "leg_length_l"
            ),
            ModernKind::HomoHead => true,
            ModernKind::BodyPlan => matches!(
                n,
                "body_length" | "withers_height" | "rump_height" | "chest_depth" | "chest_width" | "waist_depth" | "ground_contact_y"
            ),
        };
    }
    match kind {
        ModernKind::HomoBody | ModernKind::HomoHead => match reg {
            "full_body" => true,
            "head" | "face" => n.starts_with("face_") || n.contains("zygomatic") || n.contains("bigonial") || n.contains("pupillary") || n.contains("mouth") || n.contains("nose") || n.contains("ear"),
            "eyes" => n.contains("pupillary") || n.contains("eye"),
            "mouth" => n.contains("mouth") || n.contains("bigonial") || n == "face_lower_third",
            "nose" => n.contains("nose") || n == "face_middle_third",
            "ears" => n.contains("ear"),
            "torso" => matches!(n, "shoulder_breadth" | "chest_breadth" | "waist_breadth" | "stature"),
            "pelvis_hips" => matches!(n, "hip_breadth" | "waist_breadth"),
            "arms" | "hand_l" | "hand_r" => matches!(n, "arm_length_l" | "shoulder_breadth"),
            "legs" | "foot_l" | "foot_r" => matches!(n, "leg_length_l" | "stature"),
            "hair" => n.starts_with("pilus."),
            _ => true,
        },
        ModernKind::BodyPlan => match reg {
            "full_body" => true,
            "head_snout" | "mouth_jaw" => n == "jaw_aperture" || n.starts_with("pilus."),
            "trunk" => matches!(n, "body_length" | "withers_height" | "rump_height" | "chest_depth" | "chest_width" | "waist_depth"),
            "forelegs" | "hindlegs" => matches!(n, "withers_height" | "rump_height" | "ground_contact_y"),
            "tail" => n == "body_length",
            "mane" => n.starts_with("pilus.") || n == "withers_height",
            _ => true,
        },
    }
}

// =================================================================================================
// Region / Anomaly Auto-Framing

/// Canonical viewing direction (unit-like, pointing from target towards camera) in model space.
fn canonical_view_dir(kind: ModernKind, region: &str) -> Vec3 {
    let raw = match kind {
        ModernKind::BodyPlan => match region {
            "head_snout" | "mouth_jaw" => Vec3::new(0.65, 0.15, 0.75),
            "tail" => Vec3::new(0.70, 0.20, -0.68),
            "mane" => Vec3::new(0.72, 0.22, 0.65),
            _ => Vec3::new(0.82, 0.18, 0.54), // classic 3/4 creature profile
        },
        ModernKind::HomoBody | ModernKind::HomoHead => match region {
            "face" | "eyes" | "mouth" | "nose" | "full_body" | "torso" | "pelvis_hips" | "arms" | "legs" => Vec3::new(0.0, 0.05, 1.0),
            "ears" => Vec3::new(0.92, 0.05, 0.38),
            "hand_l" => Vec3::new(0.45, 0.25, 0.86),
            "hand_r" => Vec3::new(-0.45, 0.25, 0.86),
            "foot_l" | "foot_r" => Vec3::new(0.45, 0.28, 0.85),
            "hair" | "head" => Vec3::new(0.32, 0.12, 0.94),
            _ => Vec3::new(0.0, 0.05, 1.0),
        },
    };
    raw.normalize()
}

/// Solves a model-space camera framing `focus_anomaly` (when set) or `(zoom, region)` from the
/// in-scope geometry AABB + canonical view direction + `orbit::fit_distance`.
/// Transform by `entity_model` to obtain the world-space camera.
pub fn solve_auto_camera(
    data: &ModernData,
    zoom: Option<ZoomLevel>,
    region: Option<&str>,
    focus_anomaly: Option<usize>,
    entity_model: Mat4,
    fov_override: Option<f32>,
) -> Camera {
    // 1. Direct anomaly close-up camera.
    if let Some(idx) = focus_anomaly {
        if let Some(a) = data.anomalies.get(idx) {
            let eye_m = Vec3::new(a.camera.eye[0] as f32, a.camera.eye[1] as f32, a.camera.eye[2] as f32);
            let tgt_m = Vec3::new(a.camera.target[0] as f32, a.camera.target[1] as f32, a.camera.target[2] as f32);
            let fov = fov_override.unwrap_or(a.camera.fov_y_deg as f32);
            return Camera::new(entity_model.transform_point(eye_m), entity_model.transform_point(tgt_m), fov);
        }
    }

    // 2. Compute AABB of all in-scope nodes & bones in model space.
    let (eff_z, eff_r) = effective_scope(data, zoom, region, None);
    let reg = eff_r.unwrap_or("full_body");
    let mut lo = Vec3::new(f32::INFINITY, f32::INFINITY, f32::INFINITY);
    let mut hi = Vec3::new(f32::NEG_INFINITY, f32::NEG_INFINITY, f32::NEG_INFINITY);
    let include_pt = |lo: &mut Vec3, hi: &mut Vec3, p: [f64; 3]| {
        let v = Vec3::new(p[0] as f32, p[1] as f32, p[2] as f32);
        *lo = lo.min(v);
        *hi = hi.max(v);
    };
    for n in &data.nodes {
        if node_in_scope(n, data.kind, eff_z, eff_r) {
            include_pt(&mut lo, &mut hi, n.pos);
        }
    }
    // At Micro zoom, frame tightly on the in-scope landmarks when present (so parent bones or
    // spanning calipers never drag the feature off-centre).
    if eff_z != Some(ZoomLevel::Micro) || !lo.x.is_finite() {
        for b in &data.bones {
            if bone_in_scope(b, data.kind, eff_z, eff_r) {
                include_pt(&mut lo, &mut hi, b.head);
                include_pt(&mut lo, &mut hi, b.tail);
            }
        }
        for c in &data.calipers {
            if caliper_in_scope(c, data.kind, eff_z, eff_r) {
                include_pt(&mut lo, &mut hi, c.a);
                include_pt(&mut lo, &mut hi, c.b);
            }
        }
    }
    if !lo.x.is_finite() {
        // Fallback: all nodes.
        for n in &data.nodes {
            include_pt(&mut lo, &mut hi, n.pos);
        }
    }
    if !lo.x.is_finite() {
        lo = Vec3::new(-0.5, 0.0, -0.5);
        hi = Vec3::new(0.5, 1.7, 0.5);
    }

    let center_m = (lo + hi) * 0.5;
    let half = (hi - lo) * 0.5;
    let min_rad = match eff_z {
        Some(ZoomLevel::Micro) => 0.035,
        Some(ZoomLevel::Region) => 0.08,
        _ => 0.25,
    };
    let radius = half.length().max(min_rad);
    let fov = fov_override.unwrap_or(match eff_z {
        Some(ZoomLevel::Micro) => 30.0,
        Some(ZoomLevel::Region) => 36.0,
        _ => 45.0,
    });
    let dist = orbit::fit_distance(radius, fov);
    let dir = canonical_view_dir(data.kind, reg);
    let eye_m = center_m + dir * dist;
    Camera::new(entity_model.transform_point(eye_m), entity_model.transform_point(center_m), fov)
}

// =================================================================================================
// Contact Sheet Packing (for `auto_closeups: 1..=4`, caller thread, <= 2048x2048)

/// Packs `tiles` (each `(w, h, rgba8)`) into a single `<= 2048×2048` contact sheet RGBA8 buffer
/// using `orbit::layout` and `orbit::tile_origin`, downsampling tiles cleanly if needed to fit.
/// Returns `(sheet_w, sheet_h, rgba, tile_rects)` where each rect is `[x, y, w, h]`.
pub fn pack_contact_sheet(tiles: &[(u32, u32, Vec<u8>)]) -> (u32, u32, Vec<u8>, Vec<[u32; 4]>) {
    let n = tiles.len() as u32;
    if n == 0 {
        return (64, 64, vec![0; 64 * 64 * 4], Vec::new());
    }
    let base = (tiles[0].0.max(64), tiles[0].1.max(64));
    let (tw, th, sw, sh) = orbit::layout(n, base);
    let mut sheet = vec![24u8; (sw * sh * 4) as usize];
    for px in sheet.as_chunks_mut::<4>().0 {
        px[3] = 255;
    }
    let mut rects = Vec::with_capacity(tiles.len());
    for (i, (src_w, src_h, src_rgba)) in tiles.iter().enumerate() {
        let (ox, oy) = orbit::tile_origin(i as u32, n, tw, th);
        rects.push([ox, oy, tw, th]);
        if *src_w == 0 || *src_h == 0 || src_rgba.len() < (*src_w * *src_h * 4) as usize {
            continue;
        }
        for y in 0..th {
            let sy = ((u64::from(y) * u64::from(*src_h)) / u64::from(th)).min(u64::from(*src_h - 1)) as u32;
            for x in 0..tw {
                let sx = ((u64::from(x) * u64::from(*src_w)) / u64::from(tw)).min(u64::from(*src_w - 1)) as u32;
                let si = ((sy * *src_w + sx) * 4) as usize;
                let di = (((oy + y) * sw + (ox + x)) * 4) as usize;
                sheet[di..di + 4].copy_from_slice(&src_rgba[si..si + 4]);
            }
        }
    }
    (sw, sh, sheet, rects)
}
