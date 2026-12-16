//! Native `sight_nodes` inspection for modern procedural anatomy recipes (`homo_body`,
//! `homo_head`, `body_plan`) — unrigged AND rigged/skinned, at rest AND posed (`pose` or
//! `live_pose: true`), with directed skeleton overlays (`show_skeleton`), anatomical measurement
//! calipers (`show_calipers`), exact `mesh_surface_dist_mm` / `bone_inside_mesh` readings,
//! and pixel-exact `one_source` verification.
//!
//! Runs pure-CPU on the caller's connection thread (zero `fs::`, zero engine-thread blocking).

use std::collections::BTreeMap;
use std::sync::Arc;

use specula_anim::math::{qeuler, qmul, qnorm, Affine};
use specula_anim::{skin_mesh, Skeleton};
use specula_core::math::Vec3;
use specula_core::Json;
use specula_model::homo::caput::HeadLandmarks;
use specula_model::homo::facies::Face;
use specula_model::homo::forma::{self, BodyStyleOverrides};
use specula_model::homo::Homo;
use specula_model::nervus::planum_data::{self, BodyPlanData};
use specula_model::nervus::vinculum::Kind;
use specula_model::{BuildParams, MeshData, Rig, Style};
use specula_protocol::ToolOutput;

use super::inspect_geom::{band_x_span_bones, band_z_span, dist_mm, mesh_aabb, point_inside_mesh, point_to_mesh_dist_mm};
use super::{
    group, kind_word, lay_out, nums, paint_all, project, same_recipe, view_from, view_json, Ask,
    Dot, Drawing, Fault, Line, NodesDrawn, NodesOverlay, Refusal, View, ANSWER_BYTES,
    DRAW_REFUSALS, MAX_LABELS, MAX_LINKS, MAX_NODES, NOT_BUILT_TRY, PIXEL_TOLERANCE,
    REFUSAL_FIELDS,
};
use crate::sight::{Camera, Projection};
use crate::sight_overlay::Painter;

/// Explicit per-bone local pose delta for `sight_nodes {pose: {bone: {rot?, move?}}}`.
#[derive(Clone, Copy, Debug, Default, PartialEq)]
pub struct PoseDelta {
    pub rot_deg: [f32; 3],
    pub mov_m: [f32; 3],
}

/// Which modern anatomy op a recipe part uses.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum ModernKind {
    HomoBody,
    HomoHead,
    BodyPlan,
}

impl ModernKind {
    pub const fn name(self) -> &'static str {
        match self {
            Self::HomoBody => "homo_body",
            Self::HomoHead => "homo_head",
            Self::BodyPlan => "body_plan",
        }
    }
}

/// One named modern node in model space (rest or posed).
#[derive(Clone, Debug)]
pub struct ModernNode {
    pub i: usize,
    pub name: String,
    pub kind: Kind,
    pub bone: String,
    pub bone_idx: Option<usize>,
    pub pos: [f64; 3],
    pub surface_dist_mm: Option<f64>,
    pub bone_inside_mesh: Option<bool>,
}

/// One structural link between two [`ModernNode`] indices.
#[derive(Clone, Debug)]
pub struct ModernLink {
    pub a: usize,
    pub b: usize,
    pub kind: &'static str,
    pub bone: String,
}

/// One directed rig bone segment for `show_skeleton: true`.
#[derive(Clone, Debug)]
pub struct RigBoneSeg {
    pub name: String,
    pub parent: Option<usize>,
    pub head: [f64; 3],
    pub tail: [f64; 3],
    pub inside_mesh: bool,
}

/// One anatomical measurement caliper for `show_calipers: true` and JSON telemetry.
#[derive(Clone, Debug)]
pub struct Caliper {
    pub name: String,
    pub a: [f64; 3],
    pub b: [f64; 3],
    pub a_bone: Option<usize>,
    pub b_bone: Option<usize>,
    pub actual_mm: f64,
    pub target_mm: Option<f64>,
    pub delta_mm: Option<f64>,
}

/// Complete inspected anatomy payload (prepared on the caller thread).
#[derive(Clone, Debug)]
pub struct ModernData {
    pub kind: ModernKind,
    pub part: String,
    pub rigged: bool,
    pub posed: bool,
    pub nodes: Vec<ModernNode>,
    pub links: Vec<ModernLink>,
    pub bones: Vec<RigBoneSeg>,
    pub calipers: Vec<Caliper>,
    pub rig_names: Vec<String>,
}

const CALIPER_COLOR: [f32; 4] = [1.0, 0.78, 0.22, 0.95];
const SKEL_OUTSIDE_COLOR: [f32; 4] = [1.0, 0.25, 0.25, 1.0];
const MAX_CALIPERS: usize = 24;

// ---------------------------------------------------------------------------------------------
// Detection & Building (Caller Thread)

struct FoundPart {
    name: String,
    material: Option<String>,
    kind: ModernKind,
    shape: Json,
}

/// Scans recipe JSON text for parts whose `shape.op` is `homo_body`, `homo_head`, or `body_plan`.
pub(crate) fn detect_modern_parts(text: &str) -> Vec<(String, Option<String>, ModernKind, Json)> {
    let Ok(root) = Json::parse(text) else { return Vec::new() };
    let Some(parts) = root.get("parts").and_then(Json::as_array) else { return Vec::new() };
    let mut out = Vec::new();
    for p in parts {
        let Some(name) = p.get("name").and_then(Json::as_str) else { continue };
        let Some(shape) = p.get("shape") else { continue };
        let material = p.get("material").and_then(Json::as_str).map(str::to_owned);
        let kind = match shape.get("op").and_then(Json::as_str) {
            Some("homo_body") => ModernKind::HomoBody,
            Some("homo_head") => ModernKind::HomoHead,
            Some("body_plan") => ModernKind::BodyPlan,
            _ => continue,
        };
        out.push((name.to_owned(), material, kind, shape.clone()));
    }
    out
}

fn select_part(found: Vec<(String, Option<String>, ModernKind, Json)>, wanted: Option<&str>) -> Result<Option<FoundPart>, Refusal> {
    if found.is_empty() {
        return Ok(None);
    }
    let part_names = Json::arr(found.iter().map(|(n, _, _, _)| Json::from(n.as_str())));
    match wanted {
        Some(w) => match found.into_iter().find(|(n, _, _, _)| n == w) {
            Some((name, material, kind, shape)) => Ok(Some(FoundPart { name, material, kind, shape })),
            None => Err(("part_not_found", format!("no anatomy part named '{}'", crate::bounds::echo(w)), vec![("parts", part_names)])),
        },
        None if found.len() == 1 => {
            let (name, material, kind, shape) = found.into_iter().next().expect("one");
            Ok(Some(FoundPart { name, material, kind, shape }))
        }
        None => Err(("several_people", format!("{} parts are inspectable bodies/heads/plans: name one with 'part'", found.len()), vec![("parts", part_names)])),
    }
}

/// Extracts only the geometry belonging to the inspected anatomy part (plus internal split parts
/// `__specula_eyes` / `__specula_oral`) so sibling `pilus` hair or props never contaminate
/// `stature`, breadth calipers, or bone-inside-mesh ray tests.
fn part_only_mesh(mesh: &MeshData, part_material: Option<&str>) -> MeshData {
    let Some(mat) = part_material else { return mesh.clone() };
    if mesh.parts.len() <= 1 {
        return mesh.clone();
    }
    let matches_part = |pm: &str| {
        let base = pm.split('+').next().unwrap_or(pm);
        base == mat || base == "__specula_eyes" || base == "__specula_oral"
    };
    let mut kept_indices = Vec::new();
    for p in &mesh.parts {
        if matches_part(&p.material) {
            let start = (p.first_index as usize).min(mesh.indices.len());
            let end = start.saturating_add(p.index_count as usize).min(mesh.indices.len());
            kept_indices.extend_from_slice(&mesh.indices[start..end]);
        }
    }
    if kept_indices.is_empty() || kept_indices.len() == mesh.indices.len() {
        return mesh.clone();
    }
    // Compact vertices so `mesh_aabb` and scans only see vertices referenced by the anatomy part.
    let mut remap = vec![u32::MAX; mesh.positions.len()];
    let mut positions = Vec::new();
    let mut normals = Vec::new();
    let mut colors = Vec::new();
    let mut joints = Vec::new();
    let mut weights = Vec::new();
    let has_skin = mesh.joints.len() == mesh.positions.len() && mesh.weights.len() == mesh.positions.len();
    let mut indices = Vec::with_capacity(kept_indices.len());
    for old_idx in kept_indices {
        let oi = old_idx as usize;
        if oi >= mesh.positions.len() {
            continue;
        }
        let ni = if remap[oi] == u32::MAX {
            let id = positions.len() as u32;
            remap[oi] = id;
            positions.push(mesh.positions[oi]);
            if let Some(&n) = mesh.normals.get(oi) {
                normals.push(n);
            }
            if let Some(&c) = mesh.colors.get(oi) {
                colors.push(c);
            }
            if has_skin {
                joints.push(mesh.joints[oi]);
                weights.push(mesh.weights[oi]);
            }
            id
        } else {
            remap[oi]
        };
        indices.push(ni);
    }
    MeshData {
        positions,
        normals,
        colors,
        indices,
        parts: Vec::new(),
        joints,
        weights,
        uvs: Vec::new(),
        tangents: Vec::new(),
    }
}

fn shape_f64(shape: &Json, key: &str, params: &BTreeMap<String, f64>) -> Option<f64> {
    let v = shape.get(key)?;
    if let Some(n) = v.as_f64() {
        return Some(n);
    }
    if let Some(s) = v.as_str().and_then(|s| s.strip_prefix('$')) {
        return params.get(s).copied();
    }
    None
}

fn resolve_param_map(text: &str, ask_params: &[(String, f64)]) -> BTreeMap<String, f64> {
    let mut map = BTreeMap::new();
    if let Ok(root) = Json::parse(text) {
        if let Some(ps) = root.get("params").and_then(Json::as_object) {
            for (k, v) in ps {
                if let Some(d) = v.get("default").and_then(Json::as_f64).or_else(|| v.as_f64()) {
                    map.insert(k.clone(), d);
                }
            }
        }
    }
    for (k, v) in ask_params {
        map.insert(k.clone(), *v);
    }
    map
}

fn parse_homo_from_shape(shape: &Json, params: &BTreeMap<String, f64>, style: &Style) -> Result<Homo, Refusal> {
    let sex = match shape.get("sex").and_then(Json::as_str) {
        Some("female" | "f") => "female",
        _ => "male",
    };
    let mat = style.materials.keys().next().map_or("skin", String::as_str);
    let build_one = |full: bool| -> Option<Homo> {
        let mut s_fields = vec![("op", Json::from("homo")), ("sex", Json::from(sex))];
        if full {
            if let Some(v) = shape_f64(shape, "stature", params) { s_fields.push(("stature", Json::from(v))); }
            if let Some(v) = shape_f64(shape, "weight", params) { s_fields.push(("weight", Json::from(v))); }
            if let Some(v) = shape_f64(shape, "age", params) { s_fields.push(("age", Json::from(v))); }
            if let Some(tr) = shape.get("traits").filter(|v| v.as_object().is_some()) {
                s_fields.push(("traits", tr.clone()));
            }
        }
        let synth = Json::obj([
            ("recipe", Json::from(1)),
            ("name", Json::from("_homo_probe")),
            ("parts", Json::arr([Json::obj([("name", Json::from("p")), ("material", Json::from(mat)), ("shape", Json::obj(s_fields))])])),
        ]);
        let rec = specula_model::Recipe::parse(&synth.to_string(), style).ok()?;
        let found = specula_model::recipe::persons(&rec, &[], None, style).ok()?;
        found.people.into_iter().next().map(|p| p.homo)
    };
    build_one(true)
        .or_else(|| build_one(false))
        .ok_or_else(|| ("nodes_refused", "failed to resolve corpus body for homo shape".into(), vec![]))
}

fn parse_body_style(shape: &Json, params: &BTreeMap<String, f64>) -> BodyStyleOverrides {
    let mut ov = if shape.get("style").and_then(Json::as_str) == Some("anime") {
        BodyStyleOverrides::anime()
    } else {
        BodyStyleOverrides::default()
    };
    if let Some(expr) = shape.get("expressions").and_then(Json::as_bool) {
        ov.expressions = expr;
    }
    if let Some(full) = shape.get("expressions_full").and_then(Json::as_bool) {
        ov.expressions_full = full;
        if full {
            ov.expressions = true;
        }
    }
    let Some(o) = shape.get("overrides").filter(|v| v.as_object().is_some()) else {
        return ov;
    };
    if let Some(v) = shape_f64(o, "head_scale", params) { ov.head_scale = v; }
    if let Some(v) = shape_f64(o, "trunk_scale", params) { ov.trunk_scale = v; }
    if let Some(v) = shape_f64(o, "leg_scale", params) { ov.leg_scale = v; }
    if let Some(v) = shape_f64(o, "arm_scale", params) { ov.arm_scale = v; }
    if let Some(v) = shape_f64(o, "limb_slender", params) { ov.limb_slender = v; }
    if let Some(v) = shape_f64(o, "torso_chest", params) { ov.torso_width[0] = v; }
    if let Some(v) = shape_f64(o, "torso_waist", params) { ov.torso_width[1] = v; }
    if let Some(v) = shape_f64(o, "torso_hips", params).or_else(|| shape_f64(o, "torso_hip", params)) { ov.torso_width[2] = v; }
    if let Some(v) = shape_f64(o, "iris_ratio", params) { ov.head_style.iris_ratio = Some(v); }
    ov
}

fn bone_index(rig: Option<&Rig>, name: &str) -> Option<usize> {
    rig?.bones.iter().position(|b| b.name == name)
}

fn face_landmark_bone(name: &str, rig: Option<&Rig>) -> (String, Option<usize>) {
    let lower = name.to_ascii_lowercase();
    let candidate = if lower.contains("menton") || lower.contains("pogonion") || lower.contains("gnathion") || lower.contains("sublabiale") || lower.contains("jaw") || lower.contains("lower_lip") {
        "jaw"
    } else if lower.contains("brow") && lower.contains("_l") {
        "brow_l"
    } else if lower.contains("brow") && lower.contains("_r") {
        "brow_r"
    } else if lower.contains("cheek") && lower.contains("_l") {
        "cheek_l"
    } else if lower.contains("cheek") && lower.contains("_r") {
        "cheek_r"
    } else if lower.contains("mouth") && lower.contains("corner_l") {
        "mouth_l"
    } else if lower.contains("mouth") && lower.contains("corner_r") {
        "mouth_r"
    } else {
        "head"
    };
    if let Some(idx) = bone_index(rig, candidate) {
        return (candidate.to_owned(), Some(idx));
    }
    let head_idx = bone_index(rig, "head");
    ("head".to_owned(), head_idx)
}

fn add_caliper(
    out: &mut Vec<Caliper>,
    name: impl Into<String>,
    a: [f64; 3],
    b: [f64; 3],
    a_bone: Option<usize>,
    b_bone: Option<usize>,
    target_mm: Option<f64>,
) {
    if out.len() >= MAX_CALIPERS {
        return;
    }
    let actual_mm = dist_mm(a, b);
    let delta_mm = target_mm.map(|t| actual_mm - t);
    out.push(Caliper { name: name.into(), a, b, a_bone, b_bone, actual_mm, target_mm, delta_mm });
}

fn find_landmark(pts: &BTreeMap<String, [f64; 3]>, needles: &[&str]) -> Option<[f64; 3]> {
    for &n in needles {
        if let Some(&p) = pts.get(n) {
            return Some(p);
        }
    }
    for &n in needles {
        if let Some((_, &p)) = pts.iter().find(|(k, _)| k.ends_with(n) || k.contains(n)) {
            return Some(p);
        }
    }
    None
}

fn add_face_calipers(
    calipers: &mut Vec<Caliper>,
    pts: &BTreeMap<String, [f64; 3]>,
    man: &Homo,
    face: Option<&Face>,
    rig: Option<&Rig>,
) {
    let head_b = bone_index(rig, "head");
    let jaw_b = bone_index(rig, "jaw").or(head_b);

    let trichion = find_landmark(pts, &["head.face.trichion", "trichion", "hairline"]);
    let glabella = find_landmark(pts, &["head.face.glabella", "glabella"]);
    let sellion = find_landmark(pts, &["head.face.sellion", "head.nose.sellion", "sellion"]);
    let subnasale = find_landmark(pts, &["head.face.subnasale", "head.nose.subnasale", "subnasale"]);
    let menton = find_landmark(pts, &["head.face.menton", "head.chin.menton", "menton"]);

    if let (Some(tr), Some(gl), Some(sn), Some(me)) = (trichion, glabella, subnasale, menton) {
        let total_third = ((tr[1] - me[1]).abs() * 1000.0) / 3.0;
        add_caliper(calipers, "face_upper_third", tr, gl, head_b, head_b, Some(total_third));
        add_caliper(calipers, "face_middle_third", gl, sn, head_b, head_b, Some(total_third));
        add_caliper(calipers, "face_lower_third", sn, me, head_b, jaw_b, Some(total_third));
    } else if let (Some(se), Some(sn), Some(me)) = (sellion, subnasale, menton) {
        let target_n_gn = man.body().dimension("menton_sellion_length");
        add_caliper(calipers, "face_height_sellion_menton", se, me, head_b, jaw_b, target_n_gn);
        let lower_t = target_n_gn
            .and_then(|ms| face.map(|f| (ms - f.nose_length * 1000.0).max(25.0)))
            .or_else(|| face.map(|f| (f.mouth_upper + f.mouth_lower) * 1000.0 + 18.0));
        add_caliper(calipers, "face_lower_third", sn, me, head_b, jaw_b, lower_t);
    }

    if let (Some(cl), Some(cr)) = (
        find_landmark(pts, &["head.face.zygion_l", "zygion_l", "head.cheek_l.apex", "cheek_l"]),
        find_landmark(pts, &["head.face.zygion_r", "zygion_r", "head.cheek_r.apex", "cheek_r"]),
    ) {
        add_caliper(calipers, "bizygomatic_breadth", cl, cr, head_b, head_b, man.body().dimension("bizygomatic_breadth"));
    }
    if let (Some(jl), Some(jr)) = (
        find_landmark(pts, &["head.jaw.gonion_l", "gonion_l", "head.jaw_l.angle", "jaw_l"]),
        find_landmark(pts, &["head.jaw.gonion_r", "gonion_r", "head.jaw_r.angle", "jaw_r"]),
    ) {
        add_caliper(calipers, "bigonial_jaw_breadth", jl, jr, jaw_b, jaw_b, face.map(|f| f.jaw_breadth * 1000.0));
    }
    if let (Some(el), Some(er)) = (
        find_landmark(pts, &["head.eye_l.centre", "eye_l.center", "eye_l.pupil"]),
        find_landmark(pts, &["head.eye_r.centre", "eye_r.center", "eye_r.pupil"]),
    ) {
        add_caliper(calipers, "interpupillary_breadth", el, er, head_b, head_b, face.map(|f| f.eye_spacing * 1000.0));
    }
    if let (Some(ml), Some(mr)) = (
        find_landmark(pts, &["head.mouth.corner_l", "corner_l"]),
        find_landmark(pts, &["head.mouth.corner_r", "corner_r"]),
    ) {
        add_caliper(calipers, "mouth_breadth", ml, mr, head_b, head_b, face.map(|f| f.mouth_breadth * 1000.0));
    }
    if let (Some(se), Some(sn)) = (sellion, subnasale) {
        add_caliper(calipers, "nose_length", se, sn, head_b, head_b, face.map(|f| f.nose_length * 1000.0));
    }
    if let (Some(al), Some(ar)) = (
        find_landmark(pts, &["head.nose.wing_l", "alar_l", "wing_l"]),
        find_landmark(pts, &["head.nose.wing_r", "alar_r", "wing_r"]),
    ) {
        add_caliper(calipers, "nose_breadth", al, ar, head_b, head_b, face.map(|f| f.nose_breadth * 1000.0));
    }
    if let (Some(et), Some(eb)) = (
        find_landmark(pts, &["head.ear_l.top", "ear_l.superaurale"]),
        find_landmark(pts, &["head.ear_l.bottom", "ear_l.lobe", "ear_l.subaurale"]),
    ) {
        add_caliper(calipers, "ear_length_l", et, eb, head_b, head_b, face.map(|f| f.ear_length * 1000.0));
    }
}

fn add_rig_nodes_and_links(
    rig: &Rig,
    mesh: &MeshData,
    nodes: &mut Vec<ModernNode>,
    links: &mut Vec<ModernLink>,
    bones_out: &mut Vec<RigBoneSeg>,
) {
    let base_idx = nodes.len();
    for (bi, b) in rig.bones.iter().enumerate() {
        let head = b.head.map(f64::from);
        let tail = b.tail.map(f64::from);
        let inside = if b.name == "root" { true } else { point_inside_mesh(head, mesh) };
        bones_out.push(RigBoneSeg {
            name: b.name.clone(),
            parent: b.parent,
            head,
            tail,
            inside_mesh: inside,
        });
        let idx = nodes.len();
        nodes.push(ModernNode {
            i: idx,
            name: format!("joint.{}", b.name),
            kind: Kind::Joint,
            bone: b.name.clone(),
            bone_idx: Some(bi),
            pos: head,
            surface_dist_mm: None,
            bone_inside_mesh: Some(inside),
        });
        if let Some(pi) = b.parent {
            if pi < rig.bones.len() {
                links.push(ModernLink {
                    a: base_idx + pi,
                    b: idx,
                    kind: "bone",
                    bone: b.name.clone(),
                });
            }
        }
    }
}

fn add_feature_chain(nodes: &[ModernNode], links: &mut Vec<ModernLink>, bone: &str, names: &[&str]) {
    let mut prev: Option<usize> = None;
    for &needle in names {
        let found = nodes.iter().find(|n| n.name == needle || n.name.ends_with(needle)).map(|n| n.i);
        if let Some(curr) = found {
            if let Some(p) = prev {
                links.push(ModernLink { a: p, b: curr, kind: "feature", bone: bone.to_owned() });
            }
            prev = Some(curr);
        }
    }
}

fn build_homo_body_data(
    part: &FoundPart,
    params: &BTreeMap<String, f64>,
    style: &Style,
    mesh: &MeshData,
    model_rig: Option<&Rig>,
) -> Result<(ModernData, Option<Rig>), Refusal> {
    let man = parse_homo_from_shape(&part.shape, params, style)?;
    let body_style = parse_body_style(&part.shape, params);
    let built_body = forma::build_styled(&man, 0, &body_style)
        .map_err(|e| ("nodes_refused", format!("homo_body inspection failed: {e}"), vec![]))?;
    let face = Face::of(&man).ok();
    let rig = model_rig.cloned().unwrap_or_else(|| built_body.rig.clone());
    let rig_names: Vec<String> = rig.bones.iter().map(|b| b.name.clone()).collect();

    let mut nodes = Vec::new();
    let mut links = Vec::new();
    let mut bones = Vec::new();
    add_rig_nodes_and_links(&rig, mesh, &mut nodes, &mut links, &mut bones);

    // All 54 facies face landmarks from BuiltBody.head_landmarks.
    for (lname, &pt) in &built_body.head_landmarks.points {
        let (bone, bone_idx) = face_landmark_bone(lname, Some(&rig));
        let idx = nodes.len();
        nodes.push(ModernNode {
            i: idx,
            name: lname.clone(),
            kind: Kind::Landmark,
            bone,
            bone_idx,
            pos: pt,
            surface_dist_mm: Some(point_to_mesh_dist_mm(pt, mesh)),
            bone_inside_mesh: None,
        });
    }

    // Anatomical body stations (torso/bust/waist/hip/hands/feet) derived from corpus + mesh bounds.
    let (lo, hi) = mesh_aabb(mesh);
    let mut push_station = |name: &str, bone: &str, pos: [f64; 3]| {
        let idx = nodes.len();
        nodes.push(ModernNode {
            i: idx,
            name: name.to_owned(),
            kind: Kind::Station,
            bone: bone.to_owned(),
            bone_idx: bone_index(Some(&rig), bone),
            pos,
            surface_dist_mm: Some(point_to_mesh_dist_mm(pos, mesh)),
            bone_inside_mesh: None,
        });
    };
    let head_y = bone_index(Some(&rig), "head").map_or(hi[1] - 0.14, |b| f64::from(rig.bones[b].head[1]));
    let chest_y = bone_index(Some(&rig), "chest").map_or(hi[1] * 0.72, |b| f64::from(rig.bones[b].head[1]));
    let spine_y = bone_index(Some(&rig), "spine").map_or(hi[1] * 0.60, |b| f64::from(rig.bones[b].head[1]));
    let hip_y = bone_index(Some(&rig), "hips").map_or(hi[1] * 0.52, |b| f64::from(rig.bones[b].head[1]));

    let root_b = bone_index(Some(&rig), "root");
    let head_b = bone_index(Some(&rig), "head");
    let chest_b = bone_index(Some(&rig), "chest");
    let spine_b = bone_index(Some(&rig), "spine");
    let hips_b = bone_index(Some(&rig), "hips");
    let torso_bones: Vec<u8> = [hips_b, spine_b, chest_b]
        .into_iter()
        .flatten()
        .map(|b| b as u8)
        .collect();
    let hip_bones: Vec<u8> = [
        hips_b,
        spine_b,
        bone_index(Some(&rig), "thigh_l"),
        bone_index(Some(&rig), "thigh_r"),
    ]
    .into_iter()
    .flatten()
    .map(|b| b as u8)
    .collect();
    let shoulder_bones: Vec<u8> = [
        chest_b,
        bone_index(Some(&rig), "upperarm_l"),
        bone_index(Some(&rig), "upperarm_r"),
    ]
    .into_iter()
    .flatten()
    .map(|b| b as u8)
    .collect();

    push_station("body.vertex", "head", [0.0, hi[1], 0.0]);
    push_station("body.cervicale", "neck", [0.0, head_y, -0.04]);
    let sh_y = bone_index(Some(&rig), "upperarm_l").map_or(hi[1] * 0.81, |b| f64::from(rig.bones[b].head[1]));
    let shoulder_x = bone_index(Some(&rig), "upperarm_l")
        .map(|b| f64::from(rig.bones[b].head[0]).abs())
        .or_else(|| man.body().dimension("biacromial_breadth").map(|mm| mm / 2000.0))
        .unwrap_or(0.18);
    push_station("body.acromion_l", "chest", [shoulder_x, sh_y, 0.0]);
    push_station("body.acromion_r", "chest", [-shoulder_x, sh_y, 0.0]);
    if let Some((cl, cr)) = band_x_span_bones(mesh, chest_y, 0.03, 0.28, &torso_bones) {
        push_station("body.chest_l", "chest", cl);
        push_station("body.chest_r", "chest", cr);
    }
    if let Some((cf, cb)) = band_z_span(mesh, chest_y, 0.03, 0.25) {
        push_station("body.chest_front", "chest", cf);
        push_station("body.chest_back", "chest", cb);
    }
    if let Some((wl, wr)) = band_x_span_bones(mesh, spine_y, 0.03, 0.26, &torso_bones) {
        push_station("body.waist_l", "spine", wl);
        push_station("body.waist_r", "spine", wr);
    }
    if let Some((hl, hr)) = band_x_span_bones(mesh, hip_y, 0.035, 0.28, &hip_bones) {
        push_station("body.hip_l", "hips", hl);
        push_station("body.hip_r", "hips", hr);
    }
    if let Some((_hf, gb)) = band_z_span(mesh, hip_y - 0.03, 0.04, 0.26) {
        push_station("body.glute_back", "hips", gb);
    }
    for (bname, sname) in [("hand_l", "body.hand_tip_l"), ("hand_r", "body.hand_tip_r"), ("foot_l", "body.foot_toe_l"), ("foot_r", "body.foot_toe_r")] {
        if let Some(bi) = bone_index(Some(&rig), bname) {
            push_station(sname, bname, rig.bones[bi].tail.map(f64::from));
        }
    }

    // Feature outline links (nasal ridge + midline spine).
    add_feature_chain(&nodes, &mut links, "head", &["glabella", "sellion", "pronasale", "subnasale", "menton"]);

    // Anatomical Calipers (body ANSUR II stations + face B1 targets; suppress realistic targets on stylized morphs).
    let mut calipers = Vec::new();
    let stylised = (body_style.head_scale - 1.0).abs() > 1e-3
        || (body_style.trunk_scale - 1.0).abs() > 1e-3
        || (body_style.leg_scale - 1.0).abs() > 1e-3
        || (body_style.arm_scale - 1.0).abs() > 1e-3
        || (body_style.limb_slender - 1.0).abs() > 1e-3
        || body_style.torso_width.iter().any(|&w| (w - 1.0).abs() > 1e-3)
        || !body_style.head_style.face.numbers.is_empty();
    let ansur = |name: &str| if stylised { None } else { man.body().dimension(name) };
    let ansur_chest_y = man
        .body()
        .dimension("chest_height")
        .map(|mm| mm / 1000.0 - man.drop)
        .filter(|&y| y > hip_y && y < sh_y)
        .unwrap_or(chest_y);
    let ansur_waist_y = man
        .body()
        .dimension("waist_height_omphalion")
        .map(|mm| mm / 1000.0 - man.drop)
        .filter(|&y| y > hip_y && y < ansur_chest_y)
        .unwrap_or(spine_y);

    add_caliper(
        &mut calipers,
        "stature",
        [0.0, lo[1], 0.0],
        [0.0, hi[1], 0.0],
        root_b,
        head_b,
        if stylised { None } else { Some(man.body().stature() * 1000.0) },
    );
    if let Some((al, ar)) = band_x_span_bones(mesh, sh_y, 0.025, 0.30, &shoulder_bones) {
        add_caliper(&mut calipers, "shoulder_breadth", al, ar, chest_b, chest_b, ansur("bideltoid_breadth").or_else(|| ansur("biacromial_breadth")));
    }
    if let Some((cl, cr)) = band_x_span_bones(mesh, ansur_chest_y, 0.03, 0.26, &torso_bones) {
        add_caliper(&mut calipers, "chest_breadth", cl, cr, chest_b, chest_b, ansur("chest_breadth"));
    }
    if let Some((wl, wr)) = band_x_span_bones(mesh, ansur_waist_y, 0.03, 0.25, &torso_bones) {
        add_caliper(&mut calipers, "waist_breadth", wl, wr, spine_b, spine_b, ansur("waist_breadth"));
    }
    if let Some((hl, hr)) = band_x_span_bones(mesh, hip_y, 0.035, 0.28, &hip_bones) {
        add_caliper(&mut calipers, "hip_breadth", hl, hr, hips_b, hips_b, ansur("hip_breadth"));
    }
    if let (Some(sh), Some(wr)) = (bone_index(Some(&rig), "upperarm_l"), bone_index(Some(&rig), "hand_l")) {
        let target = ansur("shoulder_elbow_length")
            .and_then(|ua| ansur("radiale_stylion_length").map(|fa| ua + fa));
        add_caliper(&mut calipers, "arm_length_l", rig.bones[sh].head.map(f64::from), rig.bones[wr].head.map(f64::from), Some(sh), Some(wr), target);
    }
    if let (Some(th), Some(ft)) = (bone_index(Some(&rig), "thigh_l"), bone_index(Some(&rig), "foot_l")) {
        let target = ansur("trochanterion_height")
            .and_then(|tr| ansur("lateral_malleolus_height").map(|an| (tr - an).max(0.0)));
        add_caliper(&mut calipers, "leg_length_l", rig.bones[th].head.map(f64::from), rig.bones[ft].head.map(f64::from), Some(th), Some(ft), target);
    }

    if !stylised {
        add_face_calipers(&mut calipers, &built_body.head_landmarks.points, &man, face.as_ref(), Some(&rig));
    } else {
        add_face_calipers(&mut calipers, &built_body.head_landmarks.points, &man, None, Some(&rig));
        for c in &mut calipers {
            if c.name.starts_with("face_") || c.name.contains("zygomatic") || c.name.contains("bigonial") || c.name.contains("eye_") || c.name.contains("mouth_") || c.name.contains("nose_") {
                c.target_mm = None;
                c.delta_mm = None;
            }
        }
    }

    let data = ModernData {
        kind: ModernKind::HomoBody,
        part: part.name.clone(),
        rigged: model_rig.is_some(),
        posed: false,
        nodes,
        links,
        bones,
        calipers,
        rig_names,
    };
    Ok((data, Some(rig)))
}

fn build_homo_head_data(
    part: &FoundPart,
    params: &BTreeMap<String, f64>,
    style: &Style,
    mesh: &MeshData,
    model_rig: Option<&Rig>,
) -> Result<(ModernData, Option<Rig>), Refusal> {
    let man = parse_homo_from_shape(&part.shape, params, style)?;
    let face = Face::of(&man).map_err(|e| ("nodes_refused", format!("homo_head face refused: {e}"), vec![]))?;
    let lm = HeadLandmarks::of(&man, &face)
        .map_err(|e| ("nodes_refused", format!("homo_head landmarks failed: {e}"), vec![]))?;

    // Align landmark Y frame to the built mesh (standalone homo_head recipes may centre around y=0 or stature).
    let (_, mesh_hi) = mesh_aabb(mesh);
    let dy = mesh_hi[1] - lm.vertex[1];
    let shift = |p: [f64; 3]| [p[0], p[1] + dy, p[2]];

    let fallback_rig = || Rig {
        bones: vec![
            specula_model::Bone { name: "root".into(), parent: None, head: [0.0, shift(lm.neck_head)[1] - 0.08, 0.0].map(|x| x as f32), tail: shift(lm.neck_head).map(|x| x as f32) },
            specula_model::Bone { name: "head".into(), parent: Some(0), head: shift(lm.neck_head).map(|x| x as f32), tail: shift(lm.vertex).map(|x| x as f32) },
            specula_model::Bone {
                name: "jaw".into(),
                parent: Some(1),
                head: [0.0, (shift(lm.neck_head)[1] + 0.025) as f32, 0.02],
                tail: [0.0, (shift(lm.neck_head)[1] - 0.04) as f32, 0.09],
            },
        ],
    };
    let rig = model_rig.cloned().unwrap_or_else(fallback_rig);
    let rig_names: Vec<String> = rig.bones.iter().map(|b| b.name.clone()).collect();

    let mut nodes = Vec::new();
    let mut links = Vec::new();
    let mut bones = Vec::new();
    add_rig_nodes_and_links(&rig, mesh, &mut nodes, &mut links, &mut bones);

    let mut shifted_pts = BTreeMap::new();
    for (lname, &raw) in &lm.points {
        let pt = shift(raw);
        shifted_pts.insert(lname.clone(), pt);
        let (bone, bone_idx) = face_landmark_bone(lname, Some(&rig));
        let idx = nodes.len();
        nodes.push(ModernNode {
            i: idx,
            name: lname.clone(),
            kind: Kind::Landmark,
            bone,
            bone_idx,
            pos: pt,
            surface_dist_mm: Some(point_to_mesh_dist_mm(pt, mesh)),
            bone_inside_mesh: None,
        });
    }
    add_feature_chain(&nodes, &mut links, "head", &["glabella", "sellion", "pronasale", "subnasale", "menton"]);

    let mut calipers = Vec::new();
    add_face_calipers(&mut calipers, &shifted_pts, &man, Some(&face), Some(&rig));

    let data = ModernData {
        kind: ModernKind::HomoHead,
        part: part.name.clone(),
        rigged: model_rig.is_some(),
        posed: false,
        nodes,
        links,
        bones,
        calipers,
        rig_names,
    };
    Ok((data, Some(rig)))
}

fn load_body_plan_data(shape: &Json) -> Result<BodyPlanData, Refusal> {
    let plan_val = shape
        .get("plan")
        .or_else(|| shape.get("file"))
        .ok_or_else(|| ("nodes_refused", "body_plan shape missing 'plan' or 'file' field".into(), vec![]))?;
    let mut data = match plan_val {
        Json::Str(name) => {
            let clean = name.trim().strip_suffix(".plan.json").unwrap_or(name.trim());
            let stem = clean.rsplit('/').next().unwrap_or(clean);
            let txt = planum_data::builtin_plan(stem).ok_or_else(|| {
                ("nodes_refused", format!("body_plan '{name}' is not a built-in plan and cannot be read on-the-fly without inline JSON"), vec![])
            })?;
            BodyPlanData::from_json_str(txt).map_err(|e| ("nodes_refused", format!("body_plan parse failed: {e}"), vec![]))?
        }
        Json::Obj(_) => BodyPlanData::from_json(plan_val).map_err(|e| ("nodes_refused", format!("body_plan parse failed: {e}"), vec![]))?,
        _ => return Err(("nodes_refused", "body_plan 'plan' must be a plan name or inline object".into(), vec![])),
    };
    if let Some(sc) = shape.get("scales").and_then(Json::as_object) {
        for (k, v) in sc {
            if let Some(x) = v.as_f64().filter(|x| x.is_finite()) {
                data.scales.insert(k.clone(), x);
            }
        }
    }
    Ok(data)
}

fn build_body_plan_data(
    part: &FoundPart,
    mesh: &MeshData,
    model_rig: Option<&Rig>,
) -> Result<(ModernData, Option<Rig>), Refusal> {
    let plan_data = load_body_plan_data(&part.shape)?;
    let built = planum_data::build_body(&plan_data, Some(0))
        .map_err(|e| ("nodes_refused", format!("body_plan build failed: {e}"), vec![]))?;
    let insp = planum_data::plan_inspect_data(&plan_data, &built, None);
    let rig = match model_rig {
        Some(r) => r.clone(),
        None => built.rig.clone(),
    };
    let rig_names: Vec<String> = rig.bones.iter().map(|b| b.name.clone()).collect();
    let (lo, hi) = mesh_aabb(mesh);

    let mut nodes = Vec::new();
    let mut links = Vec::new();
    let mut bones = Vec::new();
    add_rig_nodes_and_links(&rig, mesh, &mut nodes, &mut links, &mut bones);

    // Emit all scaled, ground-aligned anatomical landmarks directly from the single authoritative
    // `planum_data::plan_inspect_data` source of truth (exact match with `SUMMARY.json` calipers).
    let mut push_lm = |name: String, bone: String, pos: [f64; 3], kind: Kind| {
        let idx = nodes.len();
        let bidx = bone_index(Some(&rig), &bone);
        nodes.push(ModernNode {
            i: idx,
            name,
            kind,
            bone,
            bone_idx: bidx,
            pos,
            surface_dist_mm: Some(point_to_mesh_dist_mm(pos, mesh)),
            bone_inside_mesh: None,
        });
    };

    let find_insp = |needle: &str| insp.nodes.iter().find(|n| n.name == needle);
    for n in &insp.nodes {
        if n.kind == "bone" {
            continue;
        }
        let norm_name = if let Some(rest) = n.name.strip_prefix("branch:") {
            format!("branch.{rest}")
        } else {
            n.name.clone()
        };
        let bname = n.bone.clone().unwrap_or_else(|| "root".to_owned());
        let kind = if n.kind == "trunk" || n.kind == "anchor" { Kind::Station } else { Kind::Landmark };
        push_lm(norm_name, bname, n.pos, kind);
    }

    let mut calipers = Vec::new();
    let root_b = bone_index(Some(&rig), "root");

    if let (Some(ul), Some(ll)) = (find_insp("mouth.upper_lip"), find_insp("mouth.lower_lip")) {
        let head_name = ul.bone.as_deref().unwrap_or("head");
        let jaw_name = ll.bone.as_deref().unwrap_or("jaw");
        add_caliper(
            &mut calipers,
            "jaw_aperture",
            ul.pos,
            ll.pos,
            bone_index(Some(&rig), head_name),
            bone_index(Some(&rig), jaw_name),
            None,
        );
    }

    // Creature proportion calipers (exact match with `PlanCalipers` from `plan_inspect_data`).
    add_caliper(&mut calipers, "body_length", [0.0, (lo[1] + hi[1]) * 0.5, lo[2]], [0.0, (lo[1] + hi[1]) * 0.5, hi[2]], root_b, root_b, None);
    if let Some(w) = find_insp("trunk.withers") {
        let wb = w.bone.as_deref().unwrap_or("chest");
        add_caliper(&mut calipers, "withers_height", [w.pos[0], 0.0, w.pos[2]], w.pos, root_b, bone_index(Some(&rig), wb), None);
    }
    if let Some(c) = find_insp("trunk.croup") {
        let cb = c.bone.as_deref().unwrap_or("pelvis");
        add_caliper(&mut calipers, "rump_height", [c.pos[0], 0.0, c.pos[2]], c.pos, root_b, bone_index(Some(&rig), cb), None);
    }
    if let Some(ch) = find_insp("trunk.chest_keel") {
        let bi = bone_index(Some(&rig), ch.bone.as_deref().unwrap_or("chest"));
        let bot = ch.pos;
        let top = [bot[0], bot[1] + insp.calipers.chest_depth_m, bot[2]];
        add_caliper(&mut calipers, "chest_depth", bot, top, bi, bi, None);
        let mid_y = 0.5 * (top[1] + bot[1]);
        let hw = 0.5 * insp.calipers.chest_width_m;
        add_caliper(&mut calipers, "chest_width", [hw, mid_y, bot[2]], [-hw, mid_y, bot[2]], bi, bi, None);
    }
    if let Some(wa) = find_insp("trunk.waist") {
        let bi = bone_index(Some(&rig), wa.bone.as_deref().unwrap_or("spine"));
        let bot = wa.pos;
        let top = [bot[0], bot[1] + insp.calipers.waist_depth_m, bot[2]];
        add_caliper(&mut calipers, "waist_depth", bot, top, bi, bi, None);
    }
    add_caliper(&mut calipers, "ground_contact_y", [0.0, 0.0, 0.0], [0.0, lo[1], 0.0], root_b, root_b, Some(0.0));

    let data = ModernData {
        kind: ModernKind::BodyPlan,
        part: part.name.clone(),
        rigged: model_rig.is_some(),
        posed: false,
        nodes,
        links,
        bones,
        calipers,
        rig_names,
    };
    Ok((data, Some(rig)))
}

fn apply_affine_f64(m: &Affine, p: [f64; 3]) -> [f64; 3] {
    m.apply_point([p[0] as f32, p[1] as f32, p[2] as f32]).map(f64::from)
}

fn apply_pose_to_data(
    data: &mut ModernData,
    rig: &Rig,
    mesh: &MeshData,
    pose_map: &BTreeMap<String, PoseDelta>,
) -> Result<(), Refusal> {
    let skel = Skeleton::from_rig(rig).map_err(|e| ("invalid_pose", format!("skeleton invalid: {e}"), vec![]))?;
    let mut pose = skel.rest_pose();
    for (bname, delta) in pose_map {
        let Some(bi) = skel.find(bname) else {
            return Err(("unknown_bone", format!("unknown bone '{}' in 'pose'", crate::bounds::echo(bname)), vec![]));
        };
        let q = qeuler(delta.rot_deg);
        pose.local[bi].r = qnorm(qmul(pose.local[bi].r, q));
        for k in 0..3 {
            pose.local[bi].t[k] += delta.mov_m[k];
        }
    }
    let mut model_xf = Vec::new();
    let mut skin_xf = Vec::new();
    skel.model_space(&pose, &mut model_xf);
    skel.skin_matrices(&model_xf, &mut skin_xf);

    let posed_mesh = if mesh.is_skinned() {
        skin_mesh(mesh, &skin_xf)
    } else {
        mesh.clone()
    };

    for (bi, b) in data.bones.iter_mut().enumerate() {
        if bi < model_xf.len() {
            let rel_tail = [b.tail[0] - b.head[0], b.tail[1] - b.head[1], b.tail[2] - b.head[2]];
            b.head = model_xf[bi].t.map(f64::from);
            b.tail = apply_affine_f64(&model_xf[bi], rel_tail);
            b.inside_mesh = if b.name == "root" { true } else { point_inside_mesh(b.head, &posed_mesh) };
        }
    }
    for n in &mut data.nodes {
        if let Some(bi) = n.bone_idx {
            if bi < skin_xf.len() {
                if n.kind == Kind::Joint {
                    n.pos = model_xf[bi].t.map(f64::from);
                    n.bone_inside_mesh = Some(if n.bone == "root" { true } else { point_inside_mesh(n.pos, &posed_mesh) });
                } else {
                    n.pos = apply_affine_f64(&skin_xf[bi], n.pos);
                    n.surface_dist_mm = Some(point_to_mesh_dist_mm(n.pos, &posed_mesh));
                }
            }
        }
    }
    for c in &mut data.calipers {
        if let Some(bi) = c.a_bone {
            if bi < skin_xf.len() {
                c.a = apply_affine_f64(&skin_xf[bi], c.a);
            }
        }
        if let Some(bi) = c.b_bone {
            if bi < skin_xf.len() {
                c.b = apply_affine_f64(&skin_xf[bi], c.b);
            }
        }
        c.actual_mm = dist_mm(c.a, c.b);
        c.delta_mm = c.target_mm.map(|t| c.actual_mm - t);
    }
    data.posed = true;
    Ok(())
}

/// Inspects a modern recipe (`homo_body`, `homo_head`, or `body_plan`), returning `Ok(None)` if
/// the recipe contains none of those ops (so legacy `{"op": "homo"}` handles it bit-identically).
pub fn inspect_recipe(text: &str, ask: &Ask, style: &Style) -> Result<Option<ModernData>, Refusal> {
    let found = detect_modern_parts(text);
    let Some(part) = select_part(found, ask.part.as_deref())? else {
        return Ok(None);
    };
    let refs: Vec<(&str, f64)> = ask.params.iter().map(|(k, v)| (k.as_str(), *v)).collect();
    let bp = BuildParams { style, values: &refs, seed: ask.seed, library: None, specimens: None };
    let model = specula_model::build(text, &bp)
        .map_err(|e| ("build_failed", format!("{}: {e}", ask.recipe), vec![]))?;
    let raw_mesh = model.lods.first().ok_or_else(|| ("build_failed", "built model has no mesh".into(), vec![]))?;
    let part_mesh = part_only_mesh(raw_mesh, part.material.as_deref());
    let mesh = &part_mesh;
    let param_map = resolve_param_map(text, &ask.params);

    let (mut data, rig_opt) = match part.kind {
        ModernKind::HomoBody => build_homo_body_data(&part, &param_map, style, mesh, model.rig.as_ref())?,
        ModernKind::HomoHead => build_homo_head_data(&part, &param_map, style, mesh, model.rig.as_ref())?,
        ModernKind::BodyPlan => build_body_plan_data(&part, mesh, model.rig.as_ref())?,
    };

    if let Some(pose_map) = &ask.pose {
        let rig = rig_opt.as_ref().ok_or_else(|| ("not_rigged", "recipe has no rig to pose".into(), vec![]))?;
        apply_pose_to_data(&mut data, rig, mesh, pose_map)?;
    }

    Ok(Some(data))
}

// ---------------------------------------------------------------------------------------------
// Selection, Drawing & Engine-Thread Painting (One Source!)

fn passes_modern(ask: &Ask, n: &ModernNode) -> bool {
    ask.kinds.as_ref().is_none_or(|k| k.contains(&n.kind))
        && ask.bone.as_ref().is_none_or(|b| *b == n.bone)
        && ask.prefix.as_ref().is_none_or(|p| n.name.starts_with(p.as_str()))
}

struct ChosenModern {
    shown: Vec<usize>,
    passing_total: usize,
    links_shown: Vec<usize>,
    links_passing_total: usize,
}

fn choose_modern(data: &ModernData, ask: &Ask) -> ChosenModern {
    let passing: Vec<usize> = data.nodes.iter().filter(|n| passes_modern(ask, n)).map(|n| n.i).collect();
    let shown: Vec<usize> = passing.iter().copied().take(ask.max_nodes.min(MAX_NODES)).collect();
    let mut in_shown = vec![false; data.nodes.len()];
    for &i in &shown {
        in_shown[i] = true;
    }
    let links_passing: Vec<usize> = data
        .links
        .iter()
        .enumerate()
        .filter(|(_, l)| in_shown.get(l.a).copied().unwrap_or(false) && in_shown.get(l.b).copied().unwrap_or(false))
        .map(|(idx, _)| idx)
        .collect();
    let links_shown: Vec<usize> = links_passing.iter().copied().take(ask.max_links.min(MAX_LINKS)).collect();
    ChosenModern {
        shown,
        passing_total: passing.len(),
        links_shown,
        links_passing_total: links_passing.len(),
    }
}

fn modern_drawing(data: &ModernData, positions: &[[f64; 3]], ask: &Ask) -> Drawing {
    let Some(view) = &ask.view else { return Drawing::default() };
    let c = choose_modern(data, ask);
    let mut d = Drawing {
        cut_nodes: c.passing_total.saturating_sub(c.shown.len()),
        cut_links: c.links_passing_total.saturating_sub(c.links_shown.len()),
        ..Drawing::default()
    };
    let mut at: BTreeMap<usize, [f32; 2]> = BTreeMap::new();
    for &i in &c.shown {
        let p = positions[i];
        match project(view, p).0 {
            None => d.not_drawn.push((i, "behind_camera")),
            Some([x, y]) if !(x >= 0.0 && y >= 0.0 && x < view.width as f32 && y < view.height as f32) => {
                d.not_drawn.push((i, "off_frame"))
            }
            Some(pixel) => {
                at.insert(i, pixel);
                d.dots.push(Dot { i, pixel, kind: data.nodes[i].kind, hollow: false });
            }
        }
    }
    for &li in &c.links_shown {
        let l = &data.links[li];
        match (at.get(&l.a), at.get(&l.b)) {
            (Some(&from), Some(&to)) => d.lines.push(Line { a: l.a, b: l.b, kind: l.kind, from, to }),
            _ => d.links_not_drawn += 1,
        }
    }
    let words = ask.picture.as_ref().map_or(Default::default(), |p| p.labels);
    d.groups = group(&d.dots, &|i| data.nodes[i].name.clone(), words);
    d
}

fn skel_color(name: &str) -> [f32; 4] {
    if name.ends_with("_l") {
        [0.35, 0.85, 1.0, 1.0]
    } else if name.ends_with("_r") {
        [1.0, 0.45, 0.8, 1.0]
    } else {
        [1.0, 0.9, 0.4, 1.0]
    }
}

/// Engine-thread painting for modern `homo_body` / `homo_head` / `body_plan` overlays:
/// supports rigged & animated entities (`live_pose: true`), directed skeleton sticks + joint
/// pivot rings (`show_skeleton: true`), and anatomical caliper spans (`show_calipers: true`).
#[allow(clippy::too_many_arguments)]
pub fn paint_on(
    world: &crate::world::World,
    models: &crate::models::GpuModels,
    time_s: f64,
    o: &NodesOverlay,
    data: &ModernData,
    camera: Camera,
    width: u32,
    height: u32,
    p: &mut Painter,
    measure: &mut dyn FnMut(&str) -> [f32; 2],
) -> NodesDrawn {
    let mut d = NodesDrawn { entity: o.entity.clone(), ..NodesDrawn::default() };
    let echo = crate::bounds::echo;
    let seed = |s: Option<u64>| s.map_or(Json::Null, Json::from);
    let refused: Option<Refusal> = match world.find_path(&o.entity).ok().and_then(|id| world.get(id)) {
        None => Some(("entity_not_found", format!("no entity at '{}'", echo(&o.entity)), vec![])),
        Some(e) => match &e.model {
            None => Some(("not_a_model", format!("'{}' is not a model entity", echo(&o.entity)), vec![])),
            Some(m) if !same_recipe(&m.recipe, &o.recipe) => Some((
                "other_recipe",
                format!("'{}' is built from '{}', not '{}'", echo(&o.entity), echo(&m.recipe), echo(&o.recipe)),
                vec![("entity_recipe", Json::from(m.recipe.as_str())), ("asked_recipe", Json::from(o.recipe.as_str()))],
            )),
            Some(m) if m.seed != o.seed => Some((
                "other_seed",
                format!("'{}' is built with another seed than the nodes were placed at", echo(&o.entity)),
                vec![("entity_seed", seed(m.seed)), ("asked_seed", seed(o.seed))],
            )),
            Some(m) if m.params != o.params => Some(("other_params", format!("'{}' is built with other parameter values than 'params'", echo(&o.entity)), vec![])),
            Some(_) if e.model_state() != "ready" => Some((
                "entity_not_built",
                format!("'{}' has no built model yet ({})", echo(&o.entity), e.model_state()),
                vec![("model_state", Json::from(e.model_state())), ("try", Json::from(NOT_BUILT_TRY))],
            )),
            Some(_) => {
                let model = e.model();
                let view = View { camera, width, height, model };

                // Apply live entity bone transforms if `live_pose: true` and entity is posed.
                let mut positions: Vec<[f64; 3]> = data.nodes.iter().map(|n| n.pos).collect();
                let mut bones = data.bones.clone();
                let mut calipers = data.calipers.clone();
                let mut live_pose_applied = false;

                // Apply live entity bone transforms only when `live_pose: true` and no explicit
                // `pose` was already baked into `data` (prevents double-skinning).
                if o.ask.live_pose && !data.posed {
                    if let Some((bnames, model_xf, skin_xf)) = models.bone_transforms(e, time_s) {
                        let by_name: BTreeMap<&str, usize> = bnames.iter().enumerate().map(|(i, n)| (n.as_str(), i)).collect();
                        live_pose_applied = true;
                        for (ni, n) in data.nodes.iter().enumerate() {
                            if let Some(&bi) = by_name.get(n.bone.as_str()) {
                                if n.kind == Kind::Joint && bi < model_xf.len() {
                                    positions[ni] = model_xf[bi].t.map(f64::from);
                                } else if bi < skin_xf.len() {
                                    positions[ni] = apply_affine_f64(&skin_xf[bi], n.pos);
                                }
                            }
                        }
                        for b in &mut bones {
                            if let Some(&bi) = by_name.get(b.name.as_str()) {
                                if bi < model_xf.len() {
                                    let rel_tail = [b.tail[0] - b.head[0], b.tail[1] - b.head[1], b.tail[2] - b.head[2]];
                                    b.head = model_xf[bi].t.map(f64::from);
                                    b.tail = apply_affine_f64(&model_xf[bi], rel_tail);
                                }
                            }
                        }
                        for c in &mut calipers {
                            if let Some(bi) = c.a_bone.and_then(|k| data.rig_names.get(k)).and_then(|n| by_name.get(n.as_str())).copied() {
                                if bi < skin_xf.len() {
                                    c.a = apply_affine_f64(&skin_xf[bi], c.a);
                                }
                            }
                            if let Some(bi) = c.b_bone.and_then(|k| data.rig_names.get(k)).and_then(|n| by_name.get(n.as_str())).copied() {
                                if bi < skin_xf.len() {
                                    c.b = apply_affine_f64(&skin_xf[bi], c.b);
                                }
                            }
                            c.actual_mm = dist_mm(c.a, c.b);
                            c.delta_mm = c.target_mm.map(|t| c.actual_mm - t);
                        }
                    }
                }

                // 1. Optional directed rig skeleton sticks + dark-rimmed joint pivot rings.
                let mut skel_bones_drawn = 0usize;
                if o.ask.show_skeleton {
                    let to_world = |pt: [f64; 3]| model.transform_point(Vec3::new(pt[0] as f32, pt[1] as f32, pt[2] as f32));
                    for b in &bones {
                        let hw = to_world(b.head);
                        let tw = to_world(b.tail);
                        let col = skel_color(&b.name);
                        if let Some(pi) = b.parent.and_then(|k| bones.get(k)) {
                            let pw = to_world(pi.head);
                            p.line(pw, hw, [1.0, 1.0, 1.0, 0.45], 1.2);
                        }
                        if (tw - hw).length() > 1e-4 {
                            p.line(hw, tw, col, 2.5);
                        }
                        let pivot_col = if b.inside_mesh { col } else { SKEL_OUTSIDE_COLOR };
                        p.dot(hw, 4.5, [0.05, 0.06, 0.08, 0.92]);
                        p.dot(hw, 2.8, pivot_col);
                        skel_bones_drawn += 1;
                    }
                }

                // 2. Optional anatomical measurement calipers (line + perpendicular ticks + mm label).
                // Skip off-screen calipers (so face close-ups show B1 facial calipers rather than
                // clamped full-body bars) and skip foreshortened calipers whose 3D axis points
                // nearly along the camera ray (e.g. transverse breadths in pure side profile).
                let mut calipers_drawn = 0usize;
                if o.ask.show_calipers {
                    let (wf, hf) = (width as f32, height as f32);
                    let in_vp = |pt: [f32; 2]| pt[0] >= -8.0 && pt[0] <= wf + 8.0 && pt[1] >= -8.0 && pt[1] <= hf + 8.0;
                    let to_world = |pt: [f64; 3]| model.transform_point(Vec3::new(pt[0] as f32, pt[1] as f32, pt[2] as f32));
                    let cam_dir = (camera.target - camera.eye).normalize();
                    for c in &calipers {
                        let wa = to_world(c.a);
                        let wb = to_world(c.b);
                        let axis = wb - wa;
                        let alen = axis.length();
                        if alen <= 1e-5 || (axis.dot(cam_dir) / alen).abs() > 0.80 {
                            continue;
                        }
                        let (Some(pa), Some(pb)) = (project(&view, c.a).0, project(&view, c.b).0) else { continue };
                        if !(in_vp(pa) && in_vp(pb)) {
                            continue;
                        }
                        let (dx, dy) = (pb[0] - pa[0], pb[1] - pa[1]);
                        let len = (dx * dx + dy * dy).sqrt();
                        if len < 10.0 {
                            continue;
                        }
                        p.line2d(pa, pb, CALIPER_COLOR, 1.8);
                        let (nx, ny) = (-dy / len * 5.0, dx / len * 5.0);
                        p.line2d([pa[0] - nx, pa[1] - ny], [pa[0] + nx, pa[1] + ny], CALIPER_COLOR, 1.6);
                        p.line2d([pb[0] - nx, pb[1] - ny], [pb[0] + nx, pb[1] + ny], CALIPER_COLOR, 1.6);
                        let tag = match c.delta_mm {
                            Some(d) => format!("{} {:.0}mm ({:+.0})", c.name, c.actual_mm, d),
                            None => format!("{} {:.0}mm", c.name, c.actual_mm),
                        };
                        // Place up to 5 golden caliper readout pills in a clear top-left legend
                        // strip so dense center-of-frame node labels (41-bone face / creatures)
                        // never crowd out or drop the quantitative mm readouts.
                        if calipers_drawn < 5 {
                            let pill_x = (8.0 + tag.len() as f32 * 3.4).min(wf * 0.45);
                            let pill_y = 14.0 + calipers_drawn as f32 * 20.0;
                            p.label(&tag, [pill_x, pill_y], CALIPER_COLOR, 200u64.saturating_sub(calipers_drawn as u64));
                        }
                        calipers_drawn += 1;
                    }
                }

                // 3. Nodes, links, and non-overlapping labels (identical pipeline -> pixel-exact one_source!).
                d.drawing = modern_drawing(data, &positions, &Ask { view: Some(view), ..o.ask.clone() });
                lay_out(&mut d.drawing, [width as f32, height as f32], measure);
                let (styled, leaders, marks) = paint_all(&d.drawing, p);
                d.leaders = leaders;
                d.marks = marks;
                d.hollow = styled.iter().filter(|s| s.2).map(|s| s.0).collect();
                d.painted = styled.into_iter().map(|(i, at, _)| (i, at)).collect();
                d.view = Some(view);

                let mut extra = vec![
                    ("skeleton_drawn", Json::from(skel_bones_drawn)),
                    ("calipers_drawn", Json::from(calipers_drawn)),
                    ("live_pose_applied", Json::from(live_pose_applied)),
                ];
                if live_pose_applied {
                    extra.push((
                        "posed_positions",
                        Json::arr(positions.iter().map(|pt| nums(pt))),
                    ));
                    extra.push((
                        "posed_calipers",
                        Json::arr(calipers.iter().map(|c| {
                            Json::obj([
                                ("a", nums(&c.a)),
                                ("b", nums(&c.b)),
                                ("actual_mm", Json::from((c.actual_mm * 10.0).round() / 10.0)),
                            ])
                        })),
                    ));
                    extra.push((
                        "posed_skeleton",
                        Json::arr(bones.iter().map(|b| {
                            Json::obj([("head", nums(&b.head)), ("tail", nums(&b.tail))])
                        })),
                    ));
                }
                d.modern_extra = Some(Json::obj(extra));
                None
            }
        },
    };
    d.refused = refused;
    d
}

// ---------------------------------------------------------------------------------------------
// JSON Answers (Numbers-only & Picture + one_source verification)

fn round2(x: f64) -> f64 {
    (x * 100.0).round() / 100.0
}

fn build_modern_json(data: &ModernData, positions: &[[f64; 3]], bones: &[RigBoneSeg], calipers: &[Caliper], ask: &Ask) -> Json {
    let c = choose_modern(data, ask);
    let mut node_list = Vec::with_capacity(c.shown.len());
    for &i in &c.shown {
        let n = &data.nodes[i];
        let pos = positions[i];
        let mut obj = Json::obj([
            ("i", Json::from(n.i)),
            ("name", Json::from(n.name.as_str())),
            ("kind", Json::from(kind_word(n.kind))),
            ("bone", Json::from(n.bone.as_str())),
            ("point", nums(&pos)),
        ]);
        if let Some(dmm) = n.surface_dist_mm {
            obj.set("mesh_surface_dist_mm", Json::from(round2(dmm)));
        }
        if let Some(inside) = n.bone_inside_mesh {
            obj.set("bone_inside_mesh", Json::from(inside));
        }
        if let Some(view) = &ask.view {
            let (px, depth) = project(view, pos);
            obj.set("pixel", px.map_or(Json::Null, |xy| Json::arr([Json::from(xy[0]), Json::from(xy[1])])));
            obj.set("depth", Json::from(depth));
        }
        node_list.push(obj);
    }

    let mut link_list = Vec::with_capacity(c.links_shown.len());
    for &li in &c.links_shown {
        let l = &data.links[li];
        let len_m = dist_mm(positions[l.a], positions[l.b]) / 1000.0;
        link_list.push(Json::obj([
            ("a", Json::from(l.a)),
            ("b", Json::from(l.b)),
            ("kind", Json::from(l.kind)),
            ("bone", Json::from(l.bone.as_str())),
            ("length", Json::from(round2(len_m * 1000.0) / 1000.0)),
        ]));
    }

    let caliper_list: Vec<Json> = calipers
        .iter()
        .map(|cal| {
            let mut cj = Json::obj([
                ("name", Json::from(cal.name.as_str())),
                ("a", nums(&cal.a)),
                ("b", nums(&cal.b)),
                ("actual_mm", Json::from(round2(cal.actual_mm))),
            ]);
            if let Some(t) = cal.target_mm {
                cj.set("target_mm", Json::from(round2(t)));
            }
            if let Some(d) = cal.delta_mm {
                cj.set("delta_mm", Json::from(round2(d)));
            }
            cj
        })
        .collect();

    let non_root_bones: Vec<&RigBoneSeg> = data.bones.iter().filter(|b| b.name != "root").collect();
    let inside_count = non_root_bones.iter().filter(|b| b.inside_mesh).count();
    let outside_joints: Vec<Json> = non_root_bones
        .iter()
        .filter(|b| !b.inside_mesh)
        .map(|b| Json::from(b.name.as_str()))
        .collect();
    let lm_dists: Vec<f64> = data
        .nodes
        .iter()
        .filter(|n| n.kind == Kind::Landmark)
        .filter_map(|n| n.surface_dist_mm)
        .collect();
    let mean_lm_mm = if lm_dists.is_empty() { 0.0 } else { lm_dists.iter().sum::<f64>() / lm_dists.len() as f64 };
    let max_lm_mm = lm_dists.iter().copied().fold(0.0_f64, f64::max);

    let mut out = Json::obj([
        ("recipe", Json::from(ask.recipe.as_str())),
        ("part", Json::from(data.part.as_str())),
        ("op", Json::from(data.kind.name())),
        ("rigged", Json::from(data.rigged)),
        ("posed", Json::from(data.posed)),
        (
            "counts",
            Json::obj([
                ("total", Json::from(data.nodes.len())),
                ("passing", Json::from(c.passing_total)),
                ("shown", Json::from(c.shown.len())),
                ("links_total", Json::from(data.links.len())),
                ("links_shown", Json::from(c.links_shown.len())),
                ("bones", Json::from(data.bones.len())),
                ("calipers", Json::from(calipers.len())),
            ]),
        ),
        (
            "skeleton_alignment",
            Json::obj([
                ("joints_checked", Json::from(non_root_bones.len())),
                ("joints_inside_mesh", Json::from(inside_count)),
                ("outside_joints", Json::Arr(outside_joints)),
                ("landmark_count", Json::from(lm_dists.len())),
                ("mean_surface_dist_mm", Json::from(round2(mean_lm_mm))),
                ("max_surface_dist_mm", Json::from(round2(max_lm_mm))),
            ]),
        ),
        ("calipers", Json::Arr(caliper_list)),
        ("nodes", Json::Arr(node_list)),
        ("links", Json::Arr(link_list)),
    ]);

    if let Some(view) = &ask.view {
        let mut vj = view_json(view);
        vj.set("frame", Json::from(if ask.picture.is_some() { "world" } else { "model" }));
        out.set("view", vj);
    }
    if ask.show_skeleton {
        out.set(
            "skeleton",
            Json::arr(bones.iter().map(|b| {
                Json::obj([
                    ("name", Json::from(b.name.as_str())),
                    ("parent", b.parent.and_then(|k| bones.get(k)).map_or(Json::Null, |p| Json::from(p.name.as_str()))),
                    ("head", nums(&b.head)),
                    ("tail", nums(&b.tail)),
                    ("bone_inside_mesh", Json::from(b.inside_mesh)),
                ])
            })),
        );
    }
    if let Some((cap, asked_n, asked_l)) = ask.trimmed {
        out.set(
            "cut",
            Json::obj([
                ("ceiling_bytes", Json::from(cap)),
                ("asked_nodes", Json::from(asked_n)),
                ("asked_links", Json::from(asked_l)),
            ]),
        );
    }
    out
}

fn fit_modern(data: &ModernData, ask: &Ask) -> Ask {
    let positions: Vec<[f64; 3]> = data.nodes.iter().map(|n| n.pos).collect();
    let reserve = if ask.picture.is_some() { 24 * 1024 } else { 0 };
    let budget = ANSWER_BYTES.saturating_sub(reserve);
    let mut cur = ask.clone();
    for _ in 0..6 {
        let bytes = build_modern_json(data, &positions, &data.bones, &data.calipers, &cur).to_string().len();
        if bytes <= budget {
            return cur;
        }
        let ratio = (budget as f64 / bytes as f64) * 0.85;
        let next_n = ((cur.max_nodes as f64 * ratio) as usize).min(cur.max_nodes.saturating_sub(1));
        let next_l = ((cur.max_links as f64 * ratio) as usize).min(cur.max_links.saturating_sub(1));
        cur.trimmed = Some((ANSWER_BYTES, ask.max_nodes, ask.max_links));
        cur.max_nodes = next_n;
        cur.max_links = next_l;
        if next_n == 0 && next_l == 0 {
            break;
        }
    }
    cur
}

/// Numbers-only `sight_nodes` answer for `homo_body` / `homo_head` / `body_plan`.
pub fn answer_modern(data: &ModernData, ask: &Ask) -> ToolOutput {
    let fitted = fit_modern(data, ask);
    let positions: Vec<[f64; 3]> = data.nodes.iter().map(|n| n.pos).collect();
    let j = build_modern_json(data, &positions, &data.bones, &data.calipers, &fitted);
    ToolOutput::text(j.to_string())
}

/// Picture `sight_nodes` call for `homo_body` / `homo_head` / `body_plan`, with pixel-exact
/// `one_source` verification (including `live_pose`, `show_skeleton`, and `show_calipers`).
pub fn picture_modern(
    tools: &crate::tools::Tools,
    session: &specula_protocol::SessionInfo,
    ask: &Ask,
    data: ModernData,
) -> Result<ToolOutput, Refusal> {
    let fitted = fit_modern(&data, ask);
    let (Some(pic), Some(view)) = (&fitted.picture, &fitted.view) else {
        return Err(("invalid_argument", "'picture' needs a camera: 'eye' and 'target'".into(), vec![]));
    };
    let cam = view.camera;
    let mut args = Json::obj([
        ("eye", nums(&[cam.eye.x, cam.eye.y, cam.eye.z].map(f64::from))),
        ("target", nums(&[cam.target.x, cam.target.y, cam.target.z].map(f64::from))),
        ("width", Json::from(view.width)),
        ("height", Json::from(view.height)),
    ]);
    // `"world"` renders the normal lit scene with materials/textures; form views pass `form`.
    if pic.form != "world" {
        args.set("form", Json::from(pic.form.as_str()));
    }
    match cam.projection {
        Projection::Ortho { height_m } => args.set("ortho", Json::obj([("height_m", Json::from(height_m))])),
        Projection::Perspective => args.set("fov_y_deg", Json::from(cam.fov_y_deg)),
    };
    let mut frame = crate::tools::parse_frame(&args).map_err(|m| ("invalid_argument", m, vec![]))?;
    let overlay = Arc::new(NodesOverlay {
        entity: pic.entity.clone(),
        recipe: fitted.recipe.clone(),
        params: fitted.params.clone(),
        seed: fitted.seed,
        nodes: None,
        modern: Some(data),
        ask: fitted.clone(),
        fault: Fault::None,
    });
    frame.overlays.max_labels = MAX_LABELS + 8;
    frame.overlays.nodes = Some(Arc::clone(&overlay));
    let out = tools.send(session, crate::tools::Command::Frame(frame));
    if out.is_error {
        return Ok(out);
    }
    let packet = out
        .content
        .iter()
        .find_map(|c| if let specula_protocol::Content::Text(t) = c { Json::parse(t).ok() } else { None })
        .ok_or_else(|| ("picture_failed", "the frame came back without a packet".into(), vec![]))?;
    let j = picture_answer_modern(overlay.modern.as_ref().expect("modern data"), &fitted, &packet)?;
    let mut content = vec![specula_protocol::Content::Text(j.to_string())];
    content.extend(out.content.into_iter().filter(|c| matches!(c, specula_protocol::Content::Image { .. })));
    Ok(ToolOutput { content, is_error: false })
}

fn picture_answer_modern(data: &ModernData, ask: &Ask, packet: &Json) -> Result<Json, Refusal> {
    let Some(pic) = &ask.picture else {
        return Err(("invalid_argument", "no 'picture' asked".into(), vec![]));
    };
    let rec = packet
        .get("overlays")
        .and_then(|o| o.get("nodes"))
        .ok_or_else(|| ("picture_failed", "the frame came back without its nodes overlay".into(), vec![]))?;
    if let Some(r) = rec.get("refused") {
        let code = r.get("code").and_then(Json::as_str).and_then(|c| DRAW_REFUSALS.into_iter().find(|k| *k == c)).unwrap_or("picture_failed");
        let mut fields = vec![("entity", Json::from(pic.entity.as_str()))];
        fields.extend(REFUSAL_FIELDS.into_iter().filter_map(|k| Some((k, r.get(k)?.clone()))));
        return Err((code, r.get("message").and_then(Json::as_str).unwrap_or("").to_owned(), fields));
    }
    let drawn_view = rec
        .get("view")
        .and_then(view_from)
        .ok_or_else(|| ("picture_failed", "the frame came back without the view it drew with".into(), vec![]))?;

    // Reconstruct the exact positions painted (live-posed when `live_pose_applied` was true!).
    let mut positions: Vec<[f64; 3]> = data.nodes.iter().map(|n| n.pos).collect();
    if let Some(arr) = rec.get("posed_positions").and_then(Json::as_array) {
        if arr.len() == positions.len() {
            for (dst, v) in positions.iter_mut().zip(arr) {
                if let Some(a) = v.as_array() {
                    if a.len() == 3 {
                        if let (Some(x), Some(y), Some(z)) = (a[0].as_f64(), a[1].as_f64(), a[2].as_f64()) {
                            *dst = [x, y, z];
                        }
                    }
                }
            }
        }
    }
    let parse_v3 = |v: Option<&Json>| -> Option<[f64; 3]> {
        let a = v?.as_array()?;
        if a.len() == 3 {
            Some([a[0].as_f64()?, a[1].as_f64()?, a[2].as_f64()?])
        } else {
            None
        }
    };
    let mut calipers = data.calipers.clone();
    if let Some(arr) = rec.get("posed_calipers").and_then(Json::as_array) {
        for (c, v) in calipers.iter_mut().zip(arr) {
            if let Some(pa) = parse_v3(v.get("a")) {
                c.a = pa;
            }
            if let Some(pb) = parse_v3(v.get("b")) {
                c.b = pb;
            }
            c.actual_mm = dist_mm(c.a, c.b);
            c.delta_mm = c.target_mm.map(|t| c.actual_mm - t);
        }
    }
    let mut bones = data.bones.clone();
    if let Some(arr) = rec.get("posed_skeleton").and_then(Json::as_array) {
        for (b, v) in bones.iter_mut().zip(arr) {
            if let Some(h) = parse_v3(v.get("head")) {
                b.head = h;
            }
            if let Some(t) = parse_v3(v.get("tail")) {
                b.tail = t;
            }
        }
    }

    let mut j = build_modern_json(data, &positions, &bones, &calipers, &Ask { view: Some(drawn_view), ..ask.clone() });
    if rec.get("live_pose_applied") == Some(&Json::Bool(true)) {
        j.set("posed", Json::from(true));
    }

    // One-source verification against painted dots & lines from the frame record.
    let (dots, differ, lines, lines_differ) = verify_one_source_modern(&mut j, rec);
    j.set(
        "one_source",
        Json::obj([
            ("dots", Json::from(dots)),
            ("at_their_answer_pixel", Json::from(dots - differ.len().min(dots))),
            ("differ", Json::arr(differ.iter().map(|i| Json::from(*i)))),
            ("lines", Json::from(lines)),
            ("lines_differ", Json::arr(lines_differ.iter().take(MAX_LINKS).map(|(a, b)| Json::arr([Json::from(*a), Json::from(*b)])))),
            ("skeleton_drawn", rec.get("skeleton_drawn").cloned().unwrap_or_else(|| Json::from(0))),
            ("calipers_drawn", rec.get("calipers_drawn").cloned().unwrap_or_else(|| Json::from(0))),
            ("live_pose_applied", rec.get("live_pose_applied").cloned().unwrap_or_else(|| Json::from(false))),
        ]),
    );

    let mut pic_json = rec.clone();
    for k in ["pixels", "lines", "not_drawn", "view", "posed_positions", "posed_calipers", "posed_skeleton"] {
        if let Json::Obj(f) = &mut pic_json {
            f.retain(|(n, _)| n != k);
        }
    }
    pic_json.set("form", Json::from(pic.form.as_str()));
    for k in ["image", "packet"] {
        if let Some(v) = packet.get(k) {
            pic_json.set(k, v.clone());
        }
    }
    j.set("picture", pic_json);
    Ok(j)
}

fn verify_one_source_modern(j: &mut Json, rec: &Json) -> (usize, Vec<usize>, usize, Vec<(usize, usize)>) {
    let ix = |v: Option<&Json>| v.and_then(Json::as_u64).map(|i| i as usize);
    let pair = |v: Option<&Json>| v.and_then(Json::as_array).and_then(|p| Some([p.first()?.as_f64()?, p.get(1)?.as_f64()?]));
    let near = |a: [f64; 2], b: [f64; 2]| (a[0] - b[0]).abs() <= PIXEL_TOLERANCE && (a[1] - b[1]).abs() <= PIXEL_TOLERANCE;

    let mut dots: BTreeMap<usize, [f64; 2]> = BTreeMap::new();
    for t in rec.get("pixels").and_then(Json::as_array).unwrap_or(&[]) {
        if let Some(a) = t.as_array() {
            if let (Some(i), Some(x), Some(y)) = (ix(a.first()), a.get(1).and_then(Json::as_f64), a.get(2).and_then(Json::as_f64)) {
                dots.insert(i, [x, y]);
            }
        }
    }
    let mut pixel_map: BTreeMap<usize, [f64; 2]> = BTreeMap::new();
    let mut seen = Vec::new();
    let mut differ = Vec::new();

    if let Json::Obj(fields) = j {
        for (k, v) in fields.iter_mut() {
            let (true, Json::Arr(list)) = (k == "nodes", v) else { continue };
            for n in list {
                let Some(i) = ix(n.get("i")) else { continue };
                if let Some(p) = pair(n.get("pixel")) {
                    pixel_map.insert(i, p);
                }
                if let Some(&painted_px) = dots.get(&i) {
                    let got = pair(n.get("pixel"));
                    if !got.is_some_and(|g| near(g, painted_px)) {
                        differ.push(i);
                    }
                    seen.push(i);
                    n.set("drawn", Json::from(true));
                } else {
                    n.set("drawn", Json::from(false));
                }
            }
        }
    }
    differ.extend(dots.keys().filter(|i| !seen.contains(i)));

    let recorded_lines = rec.get("lines").and_then(Json::as_array).unwrap_or(&[]);
    let mut lines_differ = Vec::new();
    for t in recorded_lines {
        let Some(a) = t.as_array() else { continue };
        let (Some(ia), Some(ib)) = (ix(a.first()), ix(a.get(1))) else { continue };
        let (Some(x0), Some(y0), Some(x1), Some(y1)) = (
            a.get(3).and_then(Json::as_f64),
            a.get(4).and_then(Json::as_f64),
            a.get(5).and_then(Json::as_f64),
            a.get(6).and_then(Json::as_f64),
        ) else {
            lines_differ.push((ia, ib));
            continue;
        };
        let ok = pixel_map.get(&ia).is_some_and(|&p| near(p, [x0, y0]))
            && pixel_map.get(&ib).is_some_and(|&p| near(p, [x1, y1]));
        if !ok {
            lines_differ.push((ia, ib));
        }
    }
    (dots.len(), differ, recorded_lines.len(), lines_differ)
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::sight::Camera;
    use crate::world::{ModelSource, ModelSpec, ModelState, ResolvedModel, SpawnSpec, World, WorldError};

    struct ReadyModels;
    impl ModelSource for ReadyModels {
        fn resolve(&self, _: &ModelSpec) -> Result<ResolvedModel, WorldError> {
            Ok(ResolvedModel { handle: 1, state: ModelState::Ready, bounds: Some((Vec3::ZERO, Vec3::ONE)) })
        }
    }

    fn skin_style() -> Style {
        Style::parse(r##"{"style":"t","palette":{"dark":"#202020"},"materials":{"skin":{"color":"#cfa68e","roughness":0.65},"fur":{"color":"#787066","roughness":0.85}}}"##).unwrap()
    }

    fn homo_body_recipe(rigged: bool, expressions: bool) -> String {
        let rig = if rigged {
            format!(r#""rig":{{"homo":{{"sex":"female","stature":1.65,"weight":64.0,"jaw":true,"expressions":{expressions}}}}},"#)
        } else {
            String::new()
        };
        format!(
            r#"{{"recipe":1,"name":"woman",{rig}"parts":[{{"name":"body","material":"skin","shape":{{"op":"homo_body","sex":"female","stature":1.65,"weight":64.0,"subdiv":0,"expressions":{expressions}}}}}]}}"#
        )
    }

    #[test]
    fn homo_body_unrigged_and_rigged_emit_joints_54_landmarks_calipers_and_bone_inside_mesh() {
        let style = skin_style();
        for (rigged, expr) in [(false, false), (true, true)] {
            let text = homo_body_recipe(rigged, expr);
            let ask = Ask::parse(&Json::parse(r#"{"recipe":"recipes/woman.json","max_nodes":256,"max_links":512,"show_skeleton":true,"show_calipers":true}"#).unwrap()).unwrap();
            let data = inspect_recipe(&text, &ask, &style).expect("inspect ok").expect("modern homo_body");
            assert_eq!(data.kind, ModernKind::HomoBody);
            assert_eq!(data.rigged, rigged);
            assert!(!data.posed);
            let joints = data.nodes.iter().filter(|n| n.kind == Kind::Joint).count();
            let landmarks = data.nodes.iter().filter(|n| n.kind == Kind::Landmark).count();
            let stations = data.nodes.iter().filter(|n| n.kind == Kind::Station).count();
            assert_eq!(joints, if expr { 29 } else { 19 }, "rigged={rigged} expr={expr}");
            assert_eq!(landmarks, 54, "all 54 facies face landmarks must be emitted");
            assert!(stations >= 10, "expected >= 10 body stations, got {stations}");

            let out = answer_modern(&data, &ask);
            assert!(!out.is_error);
            let specula_protocol::Content::Text(json_str) = &out.content[0] else { panic!("text") };
            assert!(json_str.len() <= ANSWER_BYTES, "answer exceeded ANSWER_BYTES");
            let j = Json::parse(json_str).unwrap();
            assert_eq!(j.get("op").and_then(Json::as_str), Some("homo_body"));
            assert!(j.get("skeleton").and_then(Json::as_array).is_some_and(|a| a.len() == joints));

            let cal_names: Vec<&str> = j.get("calipers").and_then(Json::as_array).unwrap().iter().filter_map(|c| c.get("name").and_then(Json::as_str)).collect();
            for req in ["stature", "shoulder_breadth", "chest_breadth", "waist_breadth", "hip_breadth", "bizygomatic_breadth", "mouth_breadth", "nose_length"] {
                assert!(cal_names.contains(&req), "missing caliper '{req}' in {cal_names:?}");
            }
            let stature_cal = j.get("calipers").and_then(Json::as_array).unwrap().iter().find(|c| c.get("name").and_then(Json::as_str) == Some("stature")).unwrap();
            assert!(stature_cal.get("actual_mm").and_then(Json::as_f64).unwrap() > 1500.0);
            assert!(stature_cal.get("target_mm").and_then(Json::as_f64).is_some());
            assert!(stature_cal.get("delta_mm").and_then(Json::as_f64).is_some());

            let align = j.get("skeleton_alignment").unwrap();
            let checked = align.get("joints_checked").and_then(Json::as_u64).unwrap();
            let inside = align.get("joints_inside_mesh").and_then(Json::as_u64).unwrap();
            assert!(checked >= 18 && inside >= 15, "most non-root joints must lie inside mesh: {inside}/{checked}");
        }
    }

    #[test]
    fn homo_body_explicit_pose_moves_joints_landmarks_and_updates_calipers() {
        let style = skin_style();
        let text = homo_body_recipe(true, true);
        let ask_rest = Ask::parse(&Json::parse(r#"{"recipe":"recipes/woman.json","max_nodes":256}"#).unwrap()).unwrap();
        let ask_posed = Ask::parse(&Json::parse(r#"{"recipe":"recipes/woman.json","max_nodes":256,"pose":{"jaw":{"rot":[25.0,0.0,0.0]},"upperarm_l":{"rot":[0.0,0.0,-40.0]}}}"#).unwrap()).unwrap();
        let rest = inspect_recipe(&text, &ask_rest, &style).unwrap().unwrap();
        let posed = inspect_recipe(&text, &ask_posed, &style).unwrap().unwrap();
        assert!(posed.posed);

        let hand_rest = rest.nodes.iter().find(|n| n.name == "joint.hand_l").unwrap().pos;
        let hand_posed = posed.nodes.iter().find(|n| n.name == "joint.hand_l").unwrap().pos;
        assert!(dist_mm(hand_rest, hand_posed) > 50.0, "arm pose must move hand_l significantly");

        let menton_rest = rest.nodes.iter().find(|n| n.name.contains("menton")).unwrap().pos;
        let menton_posed = posed.nodes.iter().find(|n| n.name.contains("menton")).unwrap().pos;
        assert!(menton_posed[1] < menton_rest[1] - 0.005, "jaw open must drop menton landmark");
    }

    #[test]
    fn homo_head_and_body_plan_wolf_emit_nodes_skeleton_and_calipers() {
        let style = skin_style();
        // 1. homo_head
        let head_recipe = r#"{"recipe":1,"name":"head","parts":[{"name":"head","material":"skin","shape":{"op":"homo_head","sex":"male","subdiv":0}}]}"#;
        let ask_h = Ask::parse(&Json::parse(r#"{"recipe":"recipes/head.json","max_nodes":256,"show_skeleton":true}"#).unwrap()).unwrap();
        let hd = inspect_recipe(head_recipe, &ask_h, &style).unwrap().unwrap();
        assert_eq!(hd.kind, ModernKind::HomoHead);
        assert_eq!(hd.nodes.iter().filter(|n| n.kind == Kind::Landmark).count(), 54);
        assert!(hd.calipers.len() >= 6, "homo_head must emit face calipers");

        // 2. body_plan ("wolf") at rest AND jaw-open posed
        let wolf_recipe = r#"{"recipe":1,"name":"wolf","rig":{"body_plan":{"file":"plans/wolf.plan.json"}},"parts":[{"name":"body","material":"fur","shape":{"op":"body_plan","file":"plans/wolf.plan.json","subdiv":0}}]}"#;
        let ask_w = Ask::parse(&Json::parse(r#"{"recipe":"recipes/wolf.json","max_nodes":256,"show_skeleton":true}"#).unwrap()).unwrap();
        let wolf = inspect_recipe(wolf_recipe, &ask_w, &style).unwrap().unwrap();
        assert_eq!(wolf.kind, ModernKind::BodyPlan);
        assert!(wolf.rigged);
        assert!(wolf.nodes.iter().any(|n| n.name == "trunk.withers"));
        assert!(wolf.nodes.iter().any(|n| n.name == "trunk.croup"));
        assert!(wolf.nodes.iter().any(|n| n.name == "mouth.upper_lip"));
        assert!(wolf.nodes.iter().any(|n| n.name == "mouth.lower_lip"));
        let rest_jaw = wolf.calipers.iter().find(|c| c.name == "jaw_aperture").expect("jaw_aperture caliper").actual_mm;

        let ask_w_open = Ask::parse(&Json::parse(r#"{"recipe":"recipes/wolf.json","max_nodes":256,"pose":{"jaw":{"rot":[30.0,0.0,0.0]}}}"#).unwrap()).unwrap();
        let wolf_open = inspect_recipe(wolf_recipe, &ask_w_open, &style).unwrap().unwrap();
        let open_jaw = wolf_open.calipers.iter().find(|c| c.name == "jaw_aperture").unwrap().actual_mm;
        assert!(open_jaw > rest_jaw + 10.0, "jaw pose must widen wolf jaw_aperture: rest={rest_jaw:.1}mm open={open_jaw:.1}mm");
    }

    #[test]
    fn modern_picture_paint_on_holds_one_source_with_skeleton_and_calipers() {
        let style = skin_style();
        let text = homo_body_recipe(true, true);
        let ask = Ask::parse(
            &Json::parse(
                r#"{"recipe":"recipes/woman.json","max_nodes":64,"max_links":128,"eye":[0.0,1.0,2.6],"target":[0.0,0.9,0.0],"width":640,"height":480,"picture":{"entity":"/woman","form":"world","show_skeleton":true,"show_calipers":true,"live_pose":true}}"#,
            )
            .unwrap(),
        )
        .unwrap();
        assert!(ask.show_skeleton && ask.show_calipers && ask.live_pose);
        let data = inspect_recipe(&text, &ask, &style).unwrap().unwrap();

        let mut world = World::default();
        world.set_model_source(Some(Arc::new(ReadyModels)));
        let mut s = SpawnSpec::model(ModelSpec::new("recipes/woman.json"));
        s.name = Some("woman".into());
        world.spawn(s, "t").unwrap();

        let models = crate::models::GpuModels::default();
        let v = ask.view.unwrap();
        let overlay = NodesOverlay {
            entity: "/woman".into(),
            recipe: "recipes/woman.json".into(),
            params: vec![],
            seed: None,
            nodes: None,
            modern: Some(data.clone()),
            ask: ask.clone(),
            fault: Fault::None,
        };
        let mut painter = Painter::new(v.camera.view_proj(v.width, v.height), v.width, v.height);
        let mut measure = |t: &str| [t.len() as f32 * 7.0, 14.0];
        let mut drawn = super::super::paint_on_posed(&world, &models, 0.0, &overlay, Camera::new(v.camera.eye, v.camera.target, v.camera.fov_y_deg), v.width, v.height, &mut painter, &mut measure);
        assert!(drawn.refused.is_none(), "{:?}", drawn.refused);
        let (placed, _) = crate::sight_overlay::place_labels(std::mem::take(&mut painter.labels), [v.width as f32, v.height as f32], MAX_LABELS, &mut measure);
        drawn.placed(placed.iter().map(|l| (l.text.as_str(), l.rect)), true);

        let rec = Json::parse(&drawn.to_json().to_string()).unwrap();
        let packet = Json::obj([("overlays", Json::obj([("nodes", rec)])), ("image", Json::from("captures/f.png"))]);
        let ans = picture_answer_modern(&data, &ask, &packet).expect("picture answer");
        let os = ans.get("one_source").unwrap();
        let dots = os.get("dots").and_then(Json::as_u64).unwrap();
        let at_px = os.get("at_their_answer_pixel").and_then(Json::as_u64).unwrap();
        let differ = os.get("differ").and_then(Json::as_array).unwrap().len();
        let lines_differ = os.get("lines_differ").and_then(Json::as_array).unwrap().len();
        let skel_drawn = os.get("skeleton_drawn").and_then(Json::as_u64).unwrap();
        let cal_drawn = os.get("calipers_drawn").and_then(Json::as_u64).unwrap();
        assert!(dots > 10, "expected painted dots > 10, got {dots}");
        assert_eq!(at_px, dots, "every painted dot must match its answer pixel (one_source)");
        assert_eq!(differ, 0);
        assert_eq!(lines_differ, 0);
        assert_eq!(skel_drawn, 29, "all 29 skeleton bones must be painted");
        assert!(cal_drawn >= 8, "expected >= 8 calipers painted, got {cal_drawn}");
    }
}
