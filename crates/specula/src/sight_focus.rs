//! Landmark, loop, and bone `camera_focus` framing for Sight lab tools (`S1`).
//!
//! Resolves `opts.camera_focus` against posed entity geometry/landmarks/skeleton with strict
//! `world_scopes` enforcement and gimbal-safe `±89°` sphere framing. Pure math on engine thread:
//! zero `fs::*`, zero `png::encode`, zero `thread::spawn`, zero `unsafe`, zero prints.

use specula_core::math::Vec3;
use specula_core::Json;
use specula_protocol::{SessionInfo, ToolOutput};

use crate::authority::path_in_world_scopes;
use crate::sight::{Camera, Projection};
use crate::sight_lab_engine::PosedEntityPayload;
use crate::sight_measure::extract_posed_positions_and_normals;
use crate::sight_taper_engine::TaperSkeletonPayload;
use crate::tools::{check_keys, key_value, num_in, string_arg, FrameSpec};
use crate::world::{EntityKey, Shape};
use crate::{world_error, Engine};

const MAX_FOCUS_LANDMARKS: usize = 8;
const MAX_FOCUS_NAME_CHARS: usize = 128;

/// Optional landmark/loop/bone-driven camera framing (`opts.camera_focus`).
#[derive(Clone, Debug)]
pub struct CameraFocusSpec {
    pub entity: Option<EntityKey>,
    pub landmarks: Vec<String>,
    pub loop_name: Option<String>,
    pub bone: Option<String>,
    pub azimuth_deg: f32,
    pub elevation_deg: f32,
    pub fill: f32,
}

/// Parses optional `camera_focus` object from merged Sight tool arguments.
pub fn parse_camera_focus(args: &Json) -> Result<Option<CameraFocusSpec>, String> {
    let Some(v) = args.get("camera_focus").filter(|v| !v.is_null()) else { return Ok(None); };
    if v.as_object().is_none() {
        return Err("'camera_focus' must be a JSON object".into());
    }
    check_keys(
        v,
        "camera_focus",
        &[&["entity", "landmarks", "loop_name", "bone", "azimuth_deg", "elevation_deg", "fill"]],
    )?;
    let entity = match v.get("entity").filter(|x| !x.is_null()) {
        Some(e) => Some(key_value(e, "camera_focus.entity")?),
        None => None,
    };
    let landmarks = match v.get("landmarks").filter(|x| !x.is_null()) {
        None => Vec::new(),
        Some(lv) => {
            let Some(arr) = lv.as_array().filter(|a| !a.is_empty() && a.len() <= MAX_FOCUS_LANDMARKS) else {
                return Err(format!("'camera_focus.landmarks' must hold 1..={MAX_FOCUS_LANDMARKS} names"));
            };
            let mut out = Vec::with_capacity(arr.len());
            for item in arr {
                let Some(s) = item.as_str().filter(|s| !s.trim().is_empty() && s.chars().count() <= MAX_FOCUS_NAME_CHARS) else {
                    return Err(format!("'camera_focus.landmarks' entries must be 1..={MAX_FOCUS_NAME_CHARS} chars"));
                };
                out.push(s.to_owned());
            }
            out
        }
    };
    let loop_name = parse_focus_token(v, "loop_name")?;
    let bone = parse_focus_token(v, "bone")?;
    Ok(Some(CameraFocusSpec {
        entity,
        landmarks,
        loop_name,
        bone,
        azimuth_deg: num_in(v, "azimuth_deg", -360.0..=360.0)?.unwrap_or(0.0),
        elevation_deg: num_in(v, "elevation_deg", -89.0..=89.0)?.unwrap_or(0.0),
        fill: num_in(v, "fill", 0.15..=0.95)?.unwrap_or(0.72),
    }))
}

fn parse_focus_token(v: &Json, key: &str) -> Result<Option<String>, String> {
    match string_arg(v, key)? {
        None => Ok(None),
        Some(s) if !s.trim().is_empty() && s.chars().count() <= MAX_FOCUS_NAME_CHARS => Ok(Some(s.to_owned())),
        Some(_) => Err(format!("'camera_focus.{key}' must be 1..={MAX_FOCUS_NAME_CHARS} chars")),
    }
}

/// Frames a perspective or orthographic [`Camera`] tightly around a bounding sphere `(center, radius_m)`.
/// Gimbal-safe near `±Y` poles (`elevation_deg` clamped to `±89°`).
#[allow(clippy::too_many_arguments)]
pub fn frame_sphere_camera(
    center: Vec3,
    radius_m: f32,
    azimuth_deg: f32,
    elevation_deg: f32,
    fill: f32,
    fov_y_deg: f32,
    width: u32,
    height: u32,
    ortho: bool,
) -> Camera {
    let r = if radius_m.is_finite() { radius_m.max(0.015) } else { 0.1 };
    let f = if fill.is_finite() { fill.clamp(0.15, 0.95) } else { 0.72 };
    let (s_az, c_az) = azimuth_deg.to_radians().sin_cos();
    let (s_el, c_el) = elevation_deg.clamp(-89.0, 89.0).to_radians().sin_cos();
    let dir = Vec3::new(c_el * s_az, s_el, c_el * c_az).normalize();
    let aspect = (width.max(1) as f32) / (height.max(1) as f32);
    if ortho {
        let h_m = (2.0 * r / f).max(0.02);
        let dist = (r * 4.0).max(1.0);
        Camera {
            eye: center + dir * dist,
            target: center,
            fov_y_deg,
            projection: Projection::Ortho { height_m: h_m },
            roll_deg: 0.0,
        }
    } else {
        let half_fy = (fov_y_deg.clamp(10.0, 120.0) * 0.5).to_radians();
        let tan_y = half_fy.tan().max(1e-3);
        let tan_x = (tan_y * aspect).max(1e-3);
        let dist = (r / (f * tan_y.min(tan_x))).max(r * 1.45 + 0.06);
        Camera::new(center + dir * dist, center, fov_y_deg.clamp(10.0, 120.0))
    }
}

impl Engine {
    /// Resolves camera framing from optional `camera_focus` (landmarks/loop/bone/bounds) or falls
    /// back to standard [`Engine::frame_camera`].
    pub(crate) fn resolve_sight_camera(
        &mut self,
        frame: &FrameSpec,
        focus: Option<&CameraFocusSpec>,
        session: &SessionInfo,
    ) -> Result<(Camera, Json, Option<String>), ToolOutput> {
        let Some(cf) = focus else {
            return self.frame_camera(frame, session);
        };
        if frame.eye.is_some() || frame.target.is_some() || frame.camera.is_some() {
            return Err(ToolOutput::error(
                "'camera_focus' sets eye/target itself: omit 'eye', 'target', and 'camera'",
            ));
        }
        let scopes = &session.auth.world_scopes;
        let eid = if let Some(ref k) = cf.entity {
            if let Err(e) = self.check_entity_key_scope(scopes, k, "camera_focus") {
                return Err(world_error(&e));
            }
            self.world.resolve(k).map_err(|e| world_error(&e))?
        } else {
            self.world
                .entities()
                .find(|e| e.shown() && e.shape == Shape::Model && path_in_world_scopes(scopes, &self.world.path_of(e.id)))
                .map(|e| e.id)
                .ok_or_else(|| ToolOutput::error("camera_focus found no visible model entity in scope; pass camera_focus.entity"))?
        };
        let time_s = frame.time_s.map_or_else(|| self.time_s(), f64::from);
        let payload = self
            .extract_entity_payload(eid, frame.lod.unwrap_or(0), time_s)
            .map_err(ToolOutput::error)?;
        let skel = self.extract_taper_skeleton(eid, &payload, time_s);
        let pts = collect_focus_points(&payload, skel.as_ref(), cf).map_err(ToolOutput::error)?;
        let (ctr, rad) = bounding_sphere(&pts);
        let cam = frame_sphere_camera(
            ctr, rad, cf.azimuth_deg, cf.elevation_deg, cf.fill,
            frame.fov_y_deg, frame.width, frame.height, frame.ortho.is_some(),
        );
        let src = Json::obj([
            ("source", Json::from("camera_focus")),
            ("entity", Json::from(payload.path.as_str())),
            ("center", Json::arr([r4(ctr.x), r4(ctr.y), r4(ctr.z)])),
            ("radius_m", r4(rad)),
        ]);
        Ok((cam, src, None))
    }
}

fn collect_focus_points(
    payload: &PosedEntityPayload,
    skel: Option<&TaperSkeletonPayload>,
    cf: &CameraFocusSpec,
) -> Result<Vec<Vec3>, String> {
    let md = payload
        .built.model.lods.get(payload.lod)
        .or_else(|| payload.built.model.lods.first())
        .ok_or_else(|| format!("entity '{}' has no mesh LODs for camera_focus", payload.path))?;
    let (local_pos, _) = extract_posed_positions_and_normals(
        &payload.built, payload.lod, payload.bones.as_deref(), payload.morph_weights.as_deref(),
    );
    let to_world = |p: [f32; 3]| payload.world_xform.transform_point(Vec3::new(p[0], p[1], p[2]));
    let mut pts = Vec::new();
    let has_specific = !cf.landmarks.is_empty() || cf.loop_name.is_some() || cf.bone.is_some();

    for want in &cf.landmarks {
        let needle = want.trim().to_ascii_lowercase();
        for lm in &payload.built.model.extras.landmarks {
            let ln = lm.name.to_ascii_lowercase();
            if ln == needle || ln.ends_with(&format!(".{needle}")) {
                let skin = lm.bone_idx.and_then(|bi| payload.bones.as_deref().and_then(|bs| bs.get(usize::from(bi))));
                pts.push(to_world(skin_pt(lm.pos, skin)));
            }
        }
    }
    if let Some(ref lname) = cf.loop_name {
        let needle = lname.trim().strip_prefix("loop::").or_else(|| lname.trim().strip_prefix("loop:")).unwrap_or(lname.trim()).to_ascii_lowercase();
        for (tri, tag) in md.indices.as_chunks::<3>().0.iter().zip(&md.tri_loops) {
            if tag.as_deref().is_some_and(|t| t.to_ascii_lowercase() == needle) {
                for &vi in tri {
                    if let Some(&p) = local_pos.get(vi as usize) { pts.push(to_world(p)); }
                }
            }
        }
    }
    if let Some(ref bname) = cf.bone {
        let needle = bname.trim().to_ascii_lowercase();
        if let Some(sk) = skel {
            if let Some(bi) = sk.bone_names.iter().position(|n| n.to_ascii_lowercase() == needle) {
                if let Some(&h) = sk.bone_world_positions.get(bi) { pts.push(Vec3::new(h[0], h[1], h[2])); }
                if let Some(&t) = sk.bone_world_tails.get(bi) { pts.push(Vec3::new(t[0], t[1], t[2])); }
                if md.joints.len() == local_pos.len() && md.weights.len() == local_pos.len() {
                    let is_attach = classify_attachment_vertices(&payload.built.model, md, local_pos.len());
                    let (mut body_pts, mut attach_pts) = (Vec::new(), Vec::new());
                    for (vi, &p) in local_pos.iter().enumerate() {
                        let (j, w) = (md.joints[vi], md.weights[vi]);
                        let sum = u32::from(w[0]) + u32::from(w[1]) + u32::from(w[2]) + u32::from(w[3]);
                        if sum == 0 { continue; }
                        let acc: u32 = (0..4).filter(|&k| usize::from(j[k]) == bi).map(|k| u32::from(w[k])).sum();
                        if acc * 100 >= sum * 35 {
                            if is_attach[vi] { attach_pts.push(to_world(p)); } else { body_pts.push(to_world(p)); }
                        }
                    }
                    if !body_pts.is_empty() {
                        pts.extend(body_pts);
                    } else {
                        pts.extend(attach_pts);
                    }
                }
            }
        }
    }
    if pts.is_empty() {
        if has_specific {
            return Err(format!("camera_focus target not found on entity '{}'", payload.path));
        }
        pts.extend(local_pos.iter().copied().map(to_world));
    }
    pts.retain(|p| p.x.is_finite() && p.y.is_finite() && p.z.is_finite());
    if pts.is_empty() {
        return Err(format!("camera_focus resolved zero finite points on '{}'", payload.path));
    }
    Ok(pts)
}

fn classify_attachment_vertices(
    model: &specula_model::Model,
    md: &specula_model::MeshData,
    vcount: usize,
) -> Vec<bool> {
    let tris = md.indices.as_chunks::<3>().0;
    if tris.is_empty() || vcount == 0 {
        return vec![false; vcount];
    }
    let tri_count = tris.len();
    let mut tri_sub = vec![0usize; tri_count];
    for (si, p) in md.parts.iter().enumerate() {
        let lo = (p.first_index as usize / 3).min(tri_count);
        let hi = ((p.first_index as usize + p.index_count as usize) / 3).min(tri_count);
        for slot in &mut tri_sub[lo..hi] { *slot = si; }
    }
    let use_part_tris = !md.part_tris.is_empty();
    let group_count = if use_part_tris { md.part_tris.len() } else { md.parts.len().max(1) };
    let mut tri_grp: Vec<Option<usize>> = vec![None; tri_count];
    if use_part_tris {
        for (gi, (_, ranges)) in md.part_tris.iter().enumerate() {
            for &(s, e) in ranges {
                for slot in &mut tri_grp[(s as usize).min(tri_count)..(e as usize).min(tri_count)] {
                    if slot.is_none() { *slot = Some(gi); }
                }
            }
        }
    } else {
        for (ti, slot) in tri_grp.iter_mut().enumerate() { *slot = Some(tri_sub[ti]); }
    }
    let mut grp_bones: Vec<std::collections::BTreeSet<u8>> = vec![std::collections::BTreeSet::new(); group_count];
    if md.joints.len() == vcount && md.weights.len() == vcount {
        for (ti, tri) in tris.iter().enumerate() {
            let Some(gi) = tri_grp[ti] else { continue };
            for &vi in tri {
                if let (Some(&js), Some(&ws)) = (md.joints.get(vi as usize), md.weights.get(vi as usize)) {
                    for k in 0..4 { if ws[k] > 0 { grp_bones[gi].insert(js[k]); } }
                }
            }
        }
    }
    let has_multibone_grp = grp_bones.iter().any(|bs| bs.len() >= 2);
    let is_attach_kw = |s: &str| {
        let l = s.to_ascii_lowercase();
        ["__pilus", "pilus", "hair", "beard", "mustache", "brow", "lash", "garment", "tunic", "robe", "cloak", "skirt", "loincloth", "cape", "armor", "spear", "sword", "blade", "weapon", "shield", "staff", "bow", "prop", "helm", "plinth"]
            .iter().any(|k| l.contains(k))
    };
    let is_body_kw = |s: &str| matches!(s.to_ascii_lowercase().as_str(), "body" | "head" | "torso" | "figure" | "skin") || s.to_ascii_lowercase().starts_with("skin");
    let tri_explicit_body = |ti: usize| -> bool {
        let mat = md.parts.get(tri_sub[ti]).map_or("", |p| p.material.as_str());
        let base = mat.split('+').next().unwrap_or(mat);
        let pname = if use_part_tris { tri_grp[ti].map_or("", |gi| md.part_tris[gi].0.as_str()) } else { "" };
        md.tri_loops.get(ti).and_then(Option::as_ref).is_some()
            || mat.starts_with("__specula_") || mat.contains("+__atlas_skin_") || mat.contains("+__atlas_coat_")
            || model.extras.skin_styles.contains_key(base) || is_body_kw(pname) || is_body_kw(base)
    };
    let tri_explicit_attach = |ti: usize| -> bool {
        let mat = md.parts.get(tri_sub[ti]).map_or("", |p| p.material.as_str());
        let base = mat.split('+').next().unwrap_or(mat);
        let pname = if use_part_tris { tri_grp[ti].map_or("", |gi| md.part_tris[gi].0.as_str()) } else { "" };
        mat.contains("+__pilus_") || model.extras.hair_styles.contains_key(base) || is_attach_kw(pname) || is_attach_kw(base)
    };
    let has_explicit_body = (0..tri_count).any(&tri_explicit_body);
    let mut is_body_vert = vec![false; vcount];
    for (ti, tri) in tris.iter().enumerate() {
        let mat = md.parts.get(tri_sub[ti]).map_or("", |p| p.material.as_str());
        let rigid_non_body = has_multibone_grp
            && !mat.starts_with("__specula_")
            && tri_grp[ti].is_some_and(|gi| grp_bones[gi].len() <= 1);
        let attach = tri_explicit_attach(ti) || (!tri_explicit_body(ti) && (has_explicit_body || rigid_non_body));
        if !attach {
            for &vi in tri {
                if (vi as usize) < vcount { is_body_vert[vi as usize] = true; }
            }
        }
    }
    is_body_vert.into_iter().map(|b| !b).collect()
}

fn skin_pt(p: [f32; 3], skin: Option<&[f32; 16]>) -> [f32; 3] {
    skin.map_or(p, |m| [
        m[0] * p[0] + m[4] * p[1] + m[8] * p[2] + m[12],
        m[1] * p[0] + m[5] * p[1] + m[9] * p[2] + m[13],
        m[2] * p[0] + m[6] * p[1] + m[10] * p[2] + m[14],
    ])
}

fn bounding_sphere(pts: &[Vec3]) -> (Vec3, f32) {
    let mut lo = Vec3::new(f32::INFINITY, f32::INFINITY, f32::INFINITY);
    let mut hi = Vec3::new(f32::NEG_INFINITY, f32::NEG_INFINITY, f32::NEG_INFINITY);
    for &p in pts {
        lo = Vec3::new(lo.x.min(p.x), lo.y.min(p.y), lo.z.min(p.z));
        hi = Vec3::new(hi.x.max(p.x), hi.y.max(p.y), hi.z.max(p.z));
    }
    let ctr = (lo + hi) * 0.5;
    let rad = pts.iter().map(|&p| (p - ctr).length()).fold(0.0f32, f32::max).max(0.015);
    (ctr, rad)
}

fn r4(v: f32) -> Json { Json::from((f64::from(v) * 1e4).round() / 1e4) }

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn camera_focus_parses_and_frames_gimbal_safely() {
        let j = Json::parse(r#"{"camera_focus":{"landmarks":["head.eye_l.pupil"],"azimuth_deg":25,"elevation_deg":89,"fill":0.7}}"#).unwrap();
        let cf = parse_camera_focus(&j).unwrap().unwrap();
        assert_eq!(cf.landmarks, vec!["head.eye_l.pupil"]);
        let cam = frame_sphere_camera(Vec3::new(0.0, 1.65, 0.05), 0.04, cf.azimuth_deg, cf.elevation_deg, cf.fill, 30.0, 256, 256, false);
        assert!(cam.eye.x.is_finite() && cam.eye.y.is_finite() && cam.eye.z.is_finite());
        assert!((cam.eye - cam.target).length() > 0.05);
    }

    #[test]
    fn hand_r_bone_focus_excludes_attached_180cm_spear_part() {
        use std::collections::BTreeMap;
        use std::path::PathBuf;
        use std::sync::Arc;
        use specula_core::math::Mat4;
        use crate::models::Built;

        let style = specula_model::Style::parse(r##"{"style":"t","materials":{"skin":{"color":"#b3907c","roughness":0.75},"wood":{"color":"#6b4f35","roughness":0.8}}}"##).unwrap();
        let recipe = r##"{
          "recipe": 1, "name": "hand_with_spear", "lods": [],
          "rig": { "bones": [
            { "name": "arm_r", "head": [-0.30, 1.25, 0.0], "tail": [-0.68, 0.95, 0.0] },
            { "name": "hand_r", "parent": "arm_r", "head": [-0.68, 0.95, 0.0], "tail": [-0.88, 0.95, 0.0] },
            { "name": "prop_only", "parent": "hand_r", "head": [-0.78, 0.95, 0.0], "tail": [-0.78, 1.05, 0.0] }
          ] },
          "parts": [
            { "name": "body", "material": "skin", "bones": ["arm_r", "hand_r"], "blend": 0.08,
              "shape": { "op": "box", "size": [0.58, 0.09, 0.10] }, "ops": [{ "op": "move", "by": [-0.59, 0.95, 0.0] }] },
            { "name": "spear", "material": "wood", "bones": ["hand_r"],
              "shape": { "op": "cylinder", "radius": 0.017, "height": 1.80, "sides": 10 }, "ops": [{ "op": "move", "by": [-0.78, 0.95, 0.0] }] },
            { "name": "tassel", "material": "wood", "bones": ["prop_only"],
              "shape": { "op": "box", "size": [0.06, 0.12, 0.06] }, "ops": [{ "op": "move", "by": [-0.78, 1.88, 0.0] }] }
          ]
        }"##;
        let model = specula_model::build(recipe, &specula_model::BuildParams { geometry_only: true, ..specula_model::BuildParams::new(&style) }).unwrap();
        let rig = model.rig.clone().unwrap();
        let skel = TaperSkeletonPayload {
            bone_names: rig.bones.iter().map(|b| b.name.clone()).collect(),
            parents: rig.bones.iter().map(|b| b.parent.map(|p| p as u16)).collect(),
            bone_world_positions: rig.bones.iter().map(|b| b.head).collect(),
            bone_world_tails: rig.bones.iter().map(|b| b.tail).collect(),
        };
        let built = Arc::new(Built {
            id: 1, content: 0, build_ms: 0.0, style: PathBuf::new(), anims: None, anim_note: None,
            textures: Vec::new(), materials: BTreeMap::new(), warnings: Vec::new(), model,
        });
        let payload = PosedEntityPayload {
            path: "/spearman".into(), world_xform: Mat4::IDENTITY, lod: 0, built, bones: None, morph_weights: None,
        };
        let cf_hand = CameraFocusSpec { entity: None, landmarks: Vec::new(), loop_name: None, bone: Some("hand_r".into()), azimuth_deg: 0.0, elevation_deg: 0.0, fill: 0.72 };
        let pts = collect_focus_points(&payload, Some(&skel), &cf_hand).expect("hand_r focus");
        let (_, rad) = bounding_sphere(&pts);
        // Hand region is ~22 cm (`radius_m < 0.22 m`), whereas including the 1.80 m spear would give `radius_m >= 0.90 m`.
        assert!(rad < 0.22, "hand_r focus swept in 1.80 m spear: radius_m={rad}");

        // Fallback: focusing a bone whose ONLY weighted vertices belong to an attachment keeps them.
        let cf_prop = CameraFocusSpec { bone: Some("prop_only".into()), ..cf_hand };
        let prop_pts = collect_focus_points(&payload, Some(&skel), &cf_prop).expect("prop_only fallback");
        assert!(prop_pts.iter().any(|p| p.y > 1.80), "attachment-only bone fallback must retain attachment vertices");
    }
}
