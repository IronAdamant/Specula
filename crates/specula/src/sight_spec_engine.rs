//! Engine-thread & worker-offloaded parametric blueprint comparator for
//! `sight_measure mode="spec_check"` (`S6-5`).
//!
//! Extracts GPU-parity posed vertices, skeleton joint positions, posed model landmarks, material
//! parts, `tri_loops`, and `part:<p>@bone:<b>` skin-weight subsets (plus primitive `Shape`
//! entities), evaluates [`SpecSheetV1`] on a worker, renders the 3-view orthographic blueprint,
//! and encodes/saves the PNG via [`Engine::offload_capture_made`].
//! Zero `fs::*`, zero `png::encode`, zero GPU stalls, zero unsafe, zero prints.

use std::collections::{BTreeMap, BTreeSet};

use specula_core::math::{Mat4, Vec3};
use specula_core::{base64, Json};
use specula_protocol::{Content, SessionInfo, ToolOutput};
use specula_sight::{
    evaluate_spec_sheet, render_spec_blueprint, SpecRuleKind, SpecSheetV1, SpecSubjectMesh,
};

use crate::capture::Answer;
use crate::meshes::{cube, lathe, quad, sphere};
use crate::sight_lab_engine::PosedEntityPayload;
use crate::sight_measure::extract_posed_positions_and_normals;
use crate::sight_taper_engine::TaperSkeletonPayload;
use crate::sight_v6_tools::SpecCheckSpec;
use crate::world::{Profile, Shape};
use crate::{world_error, Engine};

/// Engine-extracted subject handed to the `spec_check` worker closure.
pub(crate) enum SpecTargetPayload {
    Model { payload: PosedEntityPayload, skeleton: Option<TaperSkeletonPayload> },
    Primitive { path: String, shape: Shape, profile: Option<Profile>, world_xform: Mat4 },
}

impl Engine {
    /// Handles `sight_measure mode="spec_check"`: extracts posed geometry/skeleton/landmarks
    /// (or primitive mesh) and offloads rule evaluation + 3-view blueprint PNG write via
    /// [`Engine::offload_capture_made`].
    pub(crate) fn handle_sight_spec_check(&mut self, spec: SpecCheckSpec, session: &SessionInfo, to: Answer) {
        let time_s = spec.time_s.map_or_else(|| self.time_s(), f64::from);
        let eid = match self.world.resolve(&spec.target_a) {
            Ok(id) => id,
            Err(e) => { let _ = to.reply.send(world_error(&e)); return; }
        };
        let Some(e) = self.world.get(eid) else {
            let _ = to.reply.send(ToolOutput::error(format!("entity #{eid} not found")));
            return;
        };
        let path = self.world.path_of(eid);
        let target = match e.shape {
            Shape::Model => {
                let payload = match self.extract_entity_payload(eid, spec.lod, time_s) {
                    Ok(p) => p,
                    Err(err) => { let _ = to.reply.send(ToolOutput::error(err)); return; }
                };
                let skeleton = self.extract_taper_skeleton(eid, &payload, time_s);
                SpecTargetPayload::Model { payload, skeleton }
            }
            Shape::Cube | Shape::Quad | Shape::Sphere => SpecTargetPayload::Primitive {
                path: path.clone(), shape: e.shape, profile: None, world_xform: e.model(),
            },
            Shape::Lathe => {
                let Some(prof) = e.profile.clone() else {
                    let _ = to.reply.send(ToolOutput::error(format!("lathe entity '{path}' has no profile")));
                    return;
                };
                SpecTargetPayload::Primitive { path: path.clone(), shape: Shape::Lathe, profile: Some(prof), world_xform: e.model() }
            }
            other => {
                let _ = to.reply.send(ToolOutput::error(format!("spec_check does not support entity '{path}' of shape '{}'", other.name())));
                return;
            }
        };

        let tile = spec.tile_size;
        let sheet = spec.sheet;
        let png_path = self.next_capture_path();
        let est_bytes = u64::from(tile).saturating_mul(3).saturating_mul(u64::from(tile) + 22).saturating_mul(4);
        self.offload_capture_made(
            session,
            to,
            est_bytes,
            move || {
                let subject = build_spec_subject(&target, Some(&sheet));
                let report = evaluate_spec_sheet(&subject, &sheet);
                let canvas = render_spec_blueprint(&subject, &report, tile);
                ((canvas.width, canvas.height, canvas.rgba), (path, report))
            },
            png_path,
            "sight_spec_check",
            move |(entity, report), png_bytes, saved, warnings| {
                let mut out = Json::obj([
                    ("entity", Json::from(entity.as_str())),
                    ("mode", Json::from("spec_check")),
                    ("passed", Json::Bool(report.passed)),
                    ("spec_check", report.to_json()),
                    ("image", Json::obj([("path", saved.map_or(Json::Null, |p| Json::from(p.display().to_string())))])),
                ]);
                if !warnings.is_empty() {
                    out.set("warnings", Json::Arr(warnings));
                }
                ToolOutput {
                    content: vec![
                        Content::Image { mime_type: "image/png".into(), data_base64: base64::encode(&png_bytes) },
                        Content::Text(out.to_string()),
                    ],
                    is_error: false,
                }
            },
        );
    }
}

/// Builds a world-space [`SpecSubjectMesh`] from a model or primitive target payload.
pub(crate) fn build_spec_subject(target: &SpecTargetPayload, sheet: Option<&SpecSheetV1>) -> SpecSubjectMesh {
    match target {
        SpecTargetPayload::Primitive { path, shape, profile, world_xform } => {
            let (verts, indices) = match shape {
                Shape::Cube => cube(),
                Shape::Quad => quad(),
                Shape::Sphere => sphere(32, 16),
                Shape::Lathe => profile.as_ref().map_or_else(|| (Vec::new(), Vec::new()), |p| lathe(&p.points, p.segments)),
                _ => (Vec::new(), Vec::new()),
            };
            let positions: Vec<[f32; 3]> = verts.iter().map(|v| {
                let w = world_xform.transform_point(Vec3::new(v.position[0], v.position[1], v.position[2]));
                [w.x, w.y, w.z]
            }).collect();
            let all: Vec<usize> = (0..positions.len()).collect();
            let mut part_verts = BTreeMap::new();
            part_verts.insert("body".into(), all.clone());
            part_verts.insert(shape.name().into(), all);
            SpecSubjectMesh {
                name: path.clone(),
                positions,
                indices,
                landmarks: BTreeMap::new(),
                bones: BTreeMap::new(),
                part_verts,
                loop_verts: BTreeMap::new(),
                loop_tris: BTreeMap::new(),
                part_bone_verts: BTreeMap::new(),
            }
        }
        SpecTargetPayload::Model { payload, skeleton } => build_model_subject(payload, skeleton.as_ref(), sheet),
    }
}

fn build_model_subject(
    payload: &PosedEntityPayload,
    skeleton: Option<&TaperSkeletonPayload>,
    sheet: Option<&SpecSheetV1>,
) -> SpecSubjectMesh {
    let Some(md) = payload.built.model.lods.get(payload.lod).or_else(|| payload.built.model.lods.first()) else {
        return SpecSubjectMesh { name: payload.path.clone(), ..Default::default() };
    };
    let (local_pos, _) = extract_posed_positions_and_normals(
        &payload.built, payload.lod, payload.bones.as_deref(), payload.morph_weights.as_deref(),
    );
    let positions: Vec<[f32; 3]> = local_pos.iter().map(|&p| {
        let w = payload.world_xform.transform_point(Vec3::new(p[0], p[1], p[2]));
        [w.x, w.y, w.z]
    }).collect();

    // 1. Posed world-space bone head positions.
    let mut bones = BTreeMap::new();
    let mut bone_name_to_idx: BTreeMap<String, usize> = BTreeMap::new();
    if let Some(skel) = skeleton {
        for (i, (name, &pos)) in skel.bone_names.iter().zip(&skel.bone_world_positions).enumerate() {
            bones.insert(name.clone(), pos);
            bone_name_to_idx.insert(name.clone(), i);
        }
    } else if let Some(rig) = payload.built.model.rig.as_ref() {
        for (i, b) in rig.bones.iter().enumerate() {
            let p = xform_skinned_point(b.head, payload.bones.as_deref().and_then(|bs| bs.get(i)), &payload.world_xform);
            bones.insert(b.name.clone(), p);
            bone_name_to_idx.insert(b.name.clone(), i);
        }
    }

    // 2. Posed world-space model landmarks (skinned by their host `bone_idx` when rigged).
    let mut landmarks = BTreeMap::new();
    for lm in &payload.built.model.extras.landmarks {
        let skin = lm.bone_idx.and_then(|bi| payload.bones.as_deref().and_then(|bs| bs.get(usize::from(bi))));
        landmarks.insert(lm.name.clone(), xform_skinned_point(lm.pos, skin, &payload.world_xform));
    }

    // 3. Part vertex sets grouped by material name (plus base-material prefix alias union ONLY
    //    when the bare key is absent, and `"body"` fallback for whole mesh).
    let mut part_sets: BTreeMap<String, BTreeSet<usize>> = BTreeMap::new();
    for (pi, part) in md.parts.iter().enumerate() {
        let entry = part_sets.entry(part.material.clone()).or_default();
        for &vi in md.part_indices(pi) {
            if (vi as usize) < positions.len() { entry.insert(vi as usize); }
        }
    }
    let mut part_verts: BTreeMap<String, Vec<usize>> = part_sets
        .into_iter()
        .map(|(k, s)| (k, s.into_iter().collect()))
        .collect();
    let mut alias_sets: BTreeMap<String, BTreeSet<usize>> = BTreeMap::new();
    for (k, verts) in &part_verts {
        if let Some(base) = k.split(['+', ':']).next().filter(|&b| b != k && !part_verts.contains_key(b)) {
            alias_sets.entry(base.to_owned()).or_default().extend(verts.iter().copied());
        }
    }
    for (base, set) in alias_sets {
        part_verts.entry(base).or_insert_with(|| set.into_iter().collect());
    }
    part_verts.entry("body".into()).or_insert_with(|| (0..positions.len()).collect());

    // 4. Semantic `tri_loops` vertex & triangle sets (`loop:<name>`).
    let mut loop_sets: BTreeMap<String, BTreeSet<usize>> = BTreeMap::new();
    let mut loop_tris: BTreeMap<String, Vec<usize>> = BTreeMap::new();
    if !md.tri_loops.is_empty() {
        for (ti, (tri, tag)) in md.indices.as_chunks::<3>().0.iter().zip(&md.tri_loops).enumerate() {
            if let Some(lname) = tag.as_deref() {
                loop_tris.entry(lname.to_owned()).or_default().push(ti);
                let entry = loop_sets.entry(lname.to_owned()).or_default();
                for &vi in tri {
                    if (vi as usize) < positions.len() { entry.insert(vi as usize); }
                }
            }
        }
    }
    let loop_verts: BTreeMap<String, Vec<usize>> = loop_sets
        .into_iter()
        .map(|(k, s)| (k, s.into_iter().collect()))
        .collect();

    // 5. `part:<p>@bone:<b>` skin-weight vertex subsets (weight >= 0.35 on requested pairs, or all).
    let mut part_bone_verts = BTreeMap::new();
    let has_skin = md.joints.len() == positions.len() && md.weights.len() == positions.len() && !bone_name_to_idx.is_empty();
    if has_skin {
        let requested = sheet.map(collect_part_bone_requests);
        if let Some(reqs) = requested {
            for (p_name, b_name) in reqs {
                if let (Some(pvs), Some(&bidx)) = (part_verts.get(&p_name), bone_name_to_idx.get(&b_name)) {
                    let matched: Vec<usize> = pvs.iter().copied().filter(|&vi| vert_has_bone(md, vi, bidx)).collect();
                    if !matched.is_empty() {
                        part_bone_verts.insert((p_name, b_name), matched);
                    }
                }
            }
        } else {
            for (p_name, pvs) in &part_verts {
                for (b_name, &bidx) in &bone_name_to_idx {
                    let matched: Vec<usize> = pvs.iter().copied().filter(|&vi| vert_has_bone(md, vi, bidx)).collect();
                    if !matched.is_empty() {
                        part_bone_verts.insert((p_name.clone(), b_name.clone()), matched);
                    }
                }
            }
        }
    }

    SpecSubjectMesh {
        name: payload.path.clone(),
        positions,
        indices: md.indices.clone(),
        landmarks,
        bones,
        part_verts,
        loop_verts,
        loop_tris,
        part_bone_verts,
    }
}

fn xform_skinned_point(p: [f32; 3], skin: Option<&[f32; 16]>, world_xform: &Mat4) -> [f32; 3] {
    let lp = skin.map_or(p, |m| [
        m[0] * p[0] + m[4] * p[1] + m[8] * p[2] + m[12],
        m[1] * p[0] + m[5] * p[1] + m[9] * p[2] + m[13],
        m[2] * p[0] + m[6] * p[1] + m[10] * p[2] + m[14],
    ]);
    let w = world_xform.transform_point(Vec3::new(lp[0], lp[1], lp[2]));
    [w.x, w.y, w.z]
}

fn vert_has_bone(md: &specula_model::MeshData, vi: usize, bidx: usize) -> bool {
    let (j, w) = (md.joints[vi], md.weights[vi]);
    let sum = u32::from(w[0]) + u32::from(w[1]) + u32::from(w[2]) + u32::from(w[3]);
    if sum == 0 { return false; }
    let mut acc = 0u32;
    for k in 0..4 {
        if usize::from(j[k]) == bidx { acc += u32::from(w[k]); }
    }
    acc * 100 >= sum * 35
}

fn collect_part_bone_requests(sheet: &SpecSheetV1) -> BTreeSet<(String, String)> {
    let mut out = BTreeSet::new();
    let mut scan = |ep: &str| {
        let Some(rest) = ep.trim().strip_prefix("part:") else { return };
        let body = ["min_x", "max_x", "min_y", "max_y", "min_z", "max_z", "centroid"]
            .iter()
            .find_map(|r| rest.strip_suffix(r).and_then(|p| p.strip_suffix(':')))
            .unwrap_or(rest);
        if let Some((p, b)) = body.split_once("@bone:") {
            out.insert((p.to_owned(), b.to_owned()));
        }
    };
    for r in &sheet.rules {
        match &r.kind {
            SpecRuleKind::DistanceMm { a, b, .. }
            | SpecRuleKind::SurfaceGapMm { a, b, .. }
            | SpecRuleKind::SignedAxisDeltaMm { a, b, .. } => { scan(a); scan(b); }
            SpecRuleKind::AxisSpanMm { target, .. } => scan(target),
            SpecRuleKind::AngleDeg { a, vertex, b, .. } => { scan(a); scan(vertex); scan(b); }
            SpecRuleKind::Ratio { num_a, num_b, den_a, den_b, .. } => { scan(num_a); scan(num_b); scan(den_a); scan(den_b); }
            SpecRuleKind::ArcGapProfileMm { a, b, border_with, .. } => {
                scan(a); scan(b); if let Some(bw) = border_with { scan(bw); }
            }
            SpecRuleKind::MarginThicknessMm { a, border_with, .. } => { scan(a); scan(border_with); }
            SpecRuleKind::SpanRatio { num, den, .. } => { scan(num); scan(den); }
        }
    }
    out
}

#[cfg(test)]
mod tests {
    use super::*;
    use specula_core::math::Quat;

    #[test]
    fn primitive_cube_spec_check_evaluates_and_renders_blueprint() {
        let xf = Mat4::from_trs(Vec3::new(0.0, 0.25, 0.0), Quat::IDENTITY, Vec3::new(0.4, 0.5, 0.2));
        let target = SpecTargetPayload::Primitive { path: "/block".into(), shape: Shape::Cube, profile: None, world_xform: xf };
        let sheet = SpecSheetV1::from_json(&Json::parse(r#"{
            "name": "block_spec",
            "rules": [
                {"id": "W", "kind": "axis_span_mm", "target": "part:body", "axis": "x", "target_mm": 400.0, "tol_mm": 1.0},
                {"id": "H", "kind": "axis_span_mm", "target": "part:cube", "axis": "y", "target_mm": 500.0, "tol_mm": 1.0}
            ]
        }"#).unwrap()).unwrap();
        let subj = build_spec_subject(&target, Some(&sheet));
        let rep = evaluate_spec_sheet(&subj, &sheet);
        assert!(rep.passed && rep.pass_count == 2, "failures={:?}", rep.failures);
        let canvas = render_spec_blueprint(&subj, &rep, 128);
        assert_eq!((canvas.width, canvas.height), (384, 150));
    }

    #[test]
    fn model_subject_populates_loop_tris_prefix_aliases_and_v7_part_bone_requests() {
        let style = specula_model::Style::parse(crate::models::MINIMAL_STYLE_HINT).unwrap();
        let mut model = specula_model::build(
            r#"{"recipe":1,"name":"box","parts":[{"name":"a","material":"matte","shape":{"op":"box","size":[0.2,0.2,0.2]}}]}"#,
            &specula_model::BuildParams::new(&style),
        ).unwrap();
        let lod = &mut model.lods[0];
        let n_tris = lod.indices.len() / 3;
        lod.parts[0].material = "__specula_eyes+atlas_0".into();
        lod.tri_loops = (0..n_tris).map(|i| Some(if i < 2 { "face.eyelid_upper".into() } else { "face.eye_socket".into() })).collect();
        let built = std::sync::Arc::new(crate::models::Built {
            id: 1, model, content: 0, build_ms: 0.0, style: std::path::PathBuf::new(), anims: None,
            anim_note: None, textures: Vec::new(), materials: BTreeMap::new(), warnings: Vec::new(),
        });
        let payload = PosedEntityPayload { built, lod: 0, world_xform: Mat4::IDENTITY, bones: None, morph_weights: None, path: "/head".into() };
        let subj = build_spec_subject(&SpecTargetPayload::Model { payload, skeleton: None }, None);
        assert_eq!(subj.loop_tris.get("face.eyelid_upper").map(Vec::len), Some(2));
        assert_eq!(subj.loop_tris.get("face.eye_socket").map(Vec::len), Some(n_tris - 2));
        assert!(subj.part_verts.contains_key("__specula_eyes"), "bare prefix alias must populate when absent");

        let v7_sheet = SpecSheetV1::from_json(&Json::parse(r#"{"name":"v7","rules":[
            {"id":"R1","kind":"arc_gap_profile_mm","a":"part:skin@bone:head","b":"part:eyes@bone:eye_l","border_with":"part:sock@bone:head","max_p95_mm":1.0,"max_worst_mm":2.0},
            {"id":"R2","kind":"margin_thickness_mm","a":"part:lid@bone:head","border_with":"part:sock@bone:head","min_mm":1.5,"max_mm":3.0},
            {"id":"R3","kind":"signed_axis_delta_mm","a":"part:brow@bone:head:max_z","b":"part:eye@bone:eye_l:centroid","axis":"z","min_mm":6.0,"max_mm":24.0},
            {"id":"R4","kind":"span_ratio","num":"part:brow@bone:head","den":"part:lid@bone:head","axis":"y","min_ratio":0.5,"max_ratio":3.0}
        ]}"#).unwrap()).unwrap();
        let reqs = collect_part_bone_requests(&v7_sheet);
        assert!(reqs.contains(&("skin".into(), "head".into())) && reqs.contains(&("eyes".into(), "eye_l".into())));
        assert!(reqs.contains(&("lid".into(), "head".into())) && reqs.contains(&("brow".into(), "head".into())));
    }
}
