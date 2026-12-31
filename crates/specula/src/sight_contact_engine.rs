//! Engine-thread & worker-offloaded pairwise contact-graph evaluator for
//! `sight_measure mode="contact_graph"` (`S6-4`).
//!
//! Supports multi-entity targets, intra-entity model sub-parts (`MeshData::parts`, `tri_loops`,
//! bone-weight subsets), built-in primitive shapes (`Cube`, `Quad`, `Sphere`, `Lathe`), and an
//! optional analytic support plane (`__ground__`). Heavy geometry work runs on `Engine::offload`.
//! Zero GPU calls, zero disk I/O, zero unsafe, zero prints.

use std::collections::{BTreeMap, BTreeSet};

use specula_core::math::{Mat4, Vec3};
use specula_core::Json;
use specula_protocol::{SessionInfo, ToolOutput};
use specula_sight::{
    audit_contact_graph, ContactGraphConfig, ContactPartMesh, GROUND_PART_NAME, MAX_GRAPH_PARTS,
};

use crate::capture::Answer;
use crate::meshes::{cube, lathe, quad, sphere};
use crate::sight_compact::shape_sight_output;
use crate::sight_lab_engine::PosedEntityPayload;
use crate::sight_measure::extract_posed_positions_and_normals;
use crate::sight_v6_tools::ContactGraphSpec;
use crate::workers::{JobKind, Offload};
use crate::world::{Profile, Shape};
use crate::{world_error, Engine};

/// Engine-extracted target geometry handed to a worker thread.
pub(crate) enum ContactTargetPayload {
    Model { payload: PosedEntityPayload, bone_names: Vec<String> },
    Primitive { path: String, shape: Shape, profile: Option<Profile>, world_xform: Mat4 },
}

impl Engine {
    /// Handles `sight_measure mode="contact_graph"`: resolves all target entities (already
    /// `world_scopes`-checked), extracts model/primitive payloads, and offloads contact-graph
    /// evaluation onto `Engine::offload`.
    pub(crate) fn handle_sight_contact_graph(&mut self, spec: ContactGraphSpec, session: &SessionInfo, to: Answer) {
        let resolved = self.resolve_sight_output(spec.output, session);
        let time_s = spec.time_s.map_or_else(|| self.time_s(), f64::from);
        let mut targets = Vec::with_capacity(spec.targets.len());
        let mut target_paths = Vec::with_capacity(spec.targets.len());
        for key in &spec.targets {
            let eid = match self.world.resolve(key) {
                Ok(id) => id,
                Err(e) => { let _ = to.reply.send(world_error(&e)); return; }
            };
            let Some(e) = self.world.get(eid) else {
                let _ = to.reply.send(ToolOutput::error(format!("entity #{eid} not found")));
                return;
            };
            let path = self.world.path_of(eid);
            let item = match e.shape {
                Shape::Model => {
                    let payload = match self.extract_entity_payload(eid, spec.lod, time_s) {
                        Ok(p) => p,
                        Err(err) => { let _ = to.reply.send(ToolOutput::error(err)); return; }
                    };
                    let bone_names = payload.built.anims.as_ref()
                        .map(|a| a.skeleton.names.clone())
                        .or_else(|| payload.built.model.rig.as_ref().map(|r| r.bones.iter().map(|b| b.name.clone()).collect()))
                        .unwrap_or_default();
                    ContactTargetPayload::Model { payload, bone_names }
                }
                Shape::Cube | Shape::Quad | Shape::Sphere => ContactTargetPayload::Primitive {
                    path: path.clone(), shape: e.shape, profile: None, world_xform: e.model(),
                },
                Shape::Lathe => {
                    let Some(prof) = e.profile.clone() else {
                        let _ = to.reply.send(ToolOutput::error(format!("lathe entity '{path}' has no profile")));
                        return;
                    };
                    ContactTargetPayload::Primitive { path: path.clone(), shape: Shape::Lathe, profile: Some(prof), world_xform: e.model() }
                }
                other => {
                    let _ = to.reply.send(ToolOutput::error(format!("contact_graph does not support entity '{path}' of shape '{}'", other.name())));
                    return;
                }
            };
            target_paths.push(path);
            targets.push(item);
        }

        let (reply, refused) = (to.reply.clone(), to.reply.clone());
        let job = Offload::agent(JobKind::CaptureEncode, self.capture_owner(session), &session.id, to.call)
            .class(crate::schedule::Class::Render);
        let work = move |_: &crate::workers::Cancel| {
            let out = run_contact_graph_worker(&targets, &target_paths, &spec);
            let _ = reply.send(shape_sight_output("sight_measure", out, None, None, resolved));
        };
        if let Err(e) = self.offload(job, work, move |_, r| {
            if let Err(f) = r { let _ = to.reply.send(f.to_output(JobKind::CaptureEncode)); }
        }) {
            refused.refuse(&e);
        }
    }
}

/// Pure worker-side contact-graph builder and evaluator (reused by unit tests).
pub(crate) fn run_contact_graph_worker(
    targets: &[ContactTargetPayload],
    target_paths: &[String],
    spec: &ContactGraphSpec,
) -> Json {
    let referenced = collect_rule_names(spec);
    let mut parts = Vec::new();
    let multi = targets.len() > 1;
    let mat_counts = count_material_occurrences(targets);

    for item in targets {
        match item {
            ContactTargetPayload::Primitive { path, shape, profile, world_xform } => {
                parts.push(build_primitive_part(path, *shape, profile.as_ref(), world_xform));
            }
            ContactTargetPayload::Model { payload, bone_names } => {
                append_model_parts(payload, bone_names, spec.split_parts, multi, &referenced, &mat_counts, &mut parts);
            }
        }
    }
    if parts.len() > MAX_GRAPH_PARTS {
        // Keep rule-referenced parts ahead of automatic splits so explicit checks never drop.
        parts.sort_by_key(|p| !referenced.contains(&p.name));
    }

    let cfg = ContactGraphConfig {
        proximity_band_mm: spec.proximity_band_mm,
        contact_threshold_mm: spec.contact_threshold_mm,
        ground_y: spec.ground_y,
        ground_normal: spec.ground_normal,
        expected_contacts: spec.expected_contacts.clone(),
        forbidden_penetrations: spec.forbidden_penetrations.clone(),
        ignore_pairs: spec.ignore_pairs.clone(),
    };
    let report = audit_contact_graph(&parts, &cfg);
    Json::obj([
        ("mode", Json::from("contact_graph")),
        ("targets", Json::arr(target_paths.iter().map(|p| Json::from(p.as_str())))),
        ("passed", Json::Bool(report.passed)),
        ("part_count", Json::from(report.part_count)),
        ("pair_count", Json::from(report.pair_count)),
        ("contact_graph", report.to_json()),
    ])
}

/// Builds a world-space [`ContactPartMesh`] from a built-in primitive shape (`Cube`/`Quad`/`Sphere`/`Lathe`).
pub(crate) fn build_primitive_part(
    name: &str,
    shape: Shape,
    profile: Option<&Profile>,
    world_xform: &Mat4,
) -> ContactPartMesh {
    let (verts, mut indices) = match shape {
        Shape::Cube => cube(),
        Shape::Quad => quad(),
        Shape::Sphere => sphere(32, 16),
        Shape::Lathe => profile.map_or_else(|| (Vec::new(), Vec::new()), |p| lathe(&p.points, p.segments)),
        _ => (Vec::new(), Vec::new()),
    };
    let local_pos: Vec<[f32; 3]> = verts.iter().map(|v| v.position).collect();
    let local_nrm: Vec<[f32; 3]> = verts.iter().map(|v| v.normal).collect();
    let (positions, normals, flipped) = transform_pos_nrm(&local_pos, &local_nrm, world_xform);
    if flipped { flip_winding(&mut indices); }
    ContactPartMesh { name: name.to_owned(), positions, normals, indices }
}

fn append_model_parts(
    payload: &PosedEntityPayload,
    bone_names: &[String],
    split_parts: bool,
    multi: bool,
    referenced: &BTreeSet<String>,
    mat_counts: &BTreeMap<String, usize>,
    out: &mut Vec<ContactPartMesh>,
) {
    let Some(md) = payload.built.model.lods.get(payload.lod).or_else(|| payload.built.model.lods.first()) else {
        return;
    };
    let (local_pos, local_nrm) = extract_posed_positions_and_normals(
        &payload.built, payload.lod, payload.bones.as_deref(), payload.morph_weights.as_deref(),
    );
    let (wpos, wnrm, flipped) = transform_pos_nrm(&local_pos, &local_nrm, &payload.world_xform);

    // Group MeshData::parts by material name so zoned body parts (e.g. skin:head/torso/limbs)
    // merge into one clean material mesh instead of colliding with themselves.
    let mut by_mat: BTreeMap<String, Vec<u32>> = BTreeMap::new();
    for (pi, part) in md.parts.iter().enumerate() {
        by_mat.entry(part.material.clone()).or_default().extend_from_slice(md.part_indices(pi));
    }
    let mut emitted = BTreeSet::new();

    // 1. Honor any explicitly referenced selector subsets (`bone:`, `loop:`, `part:..@bone:..`, `path::...`).
    for name in referenced {
        if name == GROUND_PART_NAME || emitted.contains(name) { continue; }
        let local_sel = if let Some(rest) = name.strip_prefix(&payload.path).and_then(|r| r.strip_prefix("::")) {
            Some(rest)
        } else if !multi || !name.contains("::") {
            Some(name.as_str())
        } else {
            None
        };
        let Some(sel) = local_sel else { continue };
        if let Some(sub_idxs) = extract_selector_indices(sel, md, &by_mat, bone_names) {
            if !sub_idxs.is_empty() {
                out.push(compact_part(name, &wpos, &wnrm, &sub_idxs, flipped));
                emitted.insert(name.clone());
            }
        }
    }

    // 2. Emit automatic entity or intra-entity material parts without duplicating a whole-entity
    // mesh over explicitly extracted sub-parts unless a rule explicitly references `payload.path`.
    let whole_explicit = referenced.contains(&payload.path);
    if whole_explicit {
        if !emitted.contains(&payload.path) {
            let mut indices = md.indices.clone();
            if flipped { flip_winding(&mut indices); }
            out.push(ContactPartMesh { name: payload.path.clone(), positions: wpos, normals: wnrm, indices });
        }
    } else if !split_parts || by_mat.len() <= 1 {
        if emitted.is_empty() {
            let mut indices = md.indices.clone();
            if flipped { flip_winding(&mut indices); }
            out.push(ContactPartMesh { name: payload.path.clone(), positions: wpos, normals: wnrm, indices });
        }
    } else {
        for (mat, idxs) in &by_mat {
            let unique = mat_counts.get(mat).copied().unwrap_or(0) <= 1;
            let pname = if !multi || unique { mat.clone() } else { format!("{}::{mat}", payload.path) };
            if !emitted.contains(&pname) && !idxs.is_empty() {
                out.push(compact_part(&pname, &wpos, &wnrm, idxs, flipped));
                emitted.insert(pname);
            }
        }
    }
}

fn extract_selector_indices(
    sel: &str,
    md: &specula_model::MeshData,
    by_mat: &BTreeMap<String, Vec<u32>>,
    bone_names: &[String],
) -> Option<Vec<u32>> {
    if let Some(rest) = sel.strip_prefix("part:") {
        if let Some((p, b)) = rest.split_once("@bone:") {
            let base = by_mat.get(p)?;
            return Some(filter_tris_by_bone(base, md, bone_names, b));
        }
        return by_mat.get(rest).cloned();
    }
    if let Some(bname) = sel.strip_prefix("bone:") {
        return Some(filter_tris_by_bone(&md.indices, md, bone_names, bname));
    }
    if let Some(lname) = sel.strip_prefix("loop:") {
        if md.tri_loops.is_empty() { return None; }
        let mut out = Vec::new();
        for (tri, tag) in md.indices.as_chunks::<3>().0.iter().zip(&md.tri_loops) {
            if tag.as_deref() == Some(lname) { out.extend_from_slice(tri); }
        }
        return (!out.is_empty()).then_some(out);
    }
    by_mat.get(sel).cloned()
}

fn filter_tris_by_bone(indices: &[u32], md: &specula_model::MeshData, bone_names: &[String], bname: &str) -> Vec<u32> {
    let Some(bidx) = bone_names.iter().position(|n| n == bname) else { return Vec::new() };
    if md.joints.len() != md.positions.len() || md.weights.len() != md.positions.len() { return Vec::new(); }
    let has_bone = |vi: u32| -> bool {
        let i = vi as usize;
        if i >= md.joints.len() { return false; }
        let (j, w) = (md.joints[i], md.weights[i]);
        let sum = u32::from(w[0]) + u32::from(w[1]) + u32::from(w[2]) + u32::from(w[3]);
        if sum == 0 { return false; }
        let mut acc = 0u32;
        for k in 0..4 { if usize::from(j[k]) == bidx { acc += u32::from(w[k]); } }
        acc * 100 >= sum * 35
    };
    let mut out = Vec::new();
    for tri in indices.as_chunks::<3>().0 {
        if has_bone(tri[0]) || has_bone(tri[1]) || has_bone(tri[2]) {
            out.extend_from_slice(tri);
        }
    }
    out
}

fn compact_part(name: &str, positions: &[[f32; 3]], normals: &[[f32; 3]], indices: &[u32], flipped: bool) -> ContactPartMesh {
    let mut remap: BTreeMap<u32, u32> = BTreeMap::new();
    let (mut pos, mut nrm, mut idx) = (Vec::new(), Vec::new(), Vec::with_capacity(indices.len()));
    for &vi in indices {
        let i = vi as usize;
        if i >= positions.len() { continue; }
        let ni = *remap.entry(vi).or_insert_with(|| {
            let id = pos.len() as u32;
            pos.push(positions[i]);
            nrm.push(normals.get(i).copied().unwrap_or([0.0, 1.0, 0.0]));
            id
        });
        idx.push(ni);
    }
    if flipped { flip_winding(&mut idx); }
    ContactPartMesh { name: name.to_owned(), positions: pos, normals: nrm, indices: idx }
}

fn flip_winding(indices: &mut [u32]) {
    for tri in indices.as_chunks_mut::<3>().0 {
        tri.swap(1, 2);
    }
}

fn transform_pos_nrm(local_pos: &[[f32; 3]], local_nrm: &[[f32; 3]], xform: &Mat4) -> (Vec<[f32; 3]>, Vec<[f32; 3]>, bool) {
    let m = xform.to_cols_array();
    let (c0, c1, c2) = (Vec3::new(m[0], m[1], m[2]), Vec3::new(m[4], m[5], m[6]), Vec3::new(m[8], m[9], m[10]));
    let (n0, n1, n2) = (c1.cross(c2), c2.cross(c0), c0.cross(c1));
    let flipped = c0.dot(n0) < 0.0;
    let sign = if flipped { -1.0 } else { 1.0 };
    let positions = local_pos.iter().map(|&p| {
        let w = xform.transform_point(Vec3::new(p[0], p[1], p[2]));
        [w.x, w.y, w.z]
    }).collect();
    let normals = local_nrm.iter().map(|&n| {
        let nf = (n0 * n[0] + n1 * n[1] + n2 * n[2]) * sign;
        let l = nf.length();
        if l > 1e-8 && l.is_finite() { [nf.x / l, nf.y / l, nf.z / l] } else { [0.0, 1.0, 0.0] }
    }).collect();
    (positions, normals, flipped)
}

fn collect_rule_names(spec: &ContactGraphSpec) -> BTreeSet<String> {
    let mut set = BTreeSet::new();
    for r in &spec.expected_contacts { set.insert(r.part_a.clone()); set.insert(r.part_b.clone()); }
    for r in &spec.forbidden_penetrations { set.insert(r.part_a.clone()); set.insert(r.part_b.clone()); }
    for (a, b) in &spec.ignore_pairs { set.insert(a.clone()); set.insert(b.clone()); }
    set
}

fn count_material_occurrences(targets: &[ContactTargetPayload]) -> BTreeMap<String, usize> {
    let mut counts = BTreeMap::new();
    for item in targets {
        if let ContactTargetPayload::Model { payload, .. } = item {
            if let Some(md) = payload.built.model.lods.get(payload.lod).or_else(|| payload.built.model.lods.first()) {
                let unique: BTreeSet<&str> = md.parts.iter().map(|p| p.material.as_str()).collect();
                for m in unique { *counts.entry(m.to_owned()).or_insert(0) += 1; }
            }
        }
    }
    counts
}

#[cfg(test)]
mod tests {
    use super::*;
    use specula_core::math::Quat;
    use specula_sight::ExpectedContactRule;

    #[test]
    fn primitive_cube_resting_on_primitive_quad_floor_passes_contact_graph() {
        let floor_xf = Mat4::from_trs(Vec3::ZERO, Quat::IDENTITY, Vec3::new(4.0, 1.0, 4.0));
        let box_xf = Mat4::from_trs(Vec3::new(0.0, 0.5, 0.0), Quat::IDENTITY, Vec3::ONE);
        let targets = vec![
            ContactTargetPayload::Primitive { path: "/crate".into(), shape: Shape::Cube, profile: None, world_xform: box_xf },
            ContactTargetPayload::Primitive { path: "/floor".into(), shape: Shape::Quad, profile: None, world_xform: floor_xf },
        ];
        let spec = ContactGraphSpec {
            targets: Vec::new(),
            split_parts: true,
            proximity_band_mm: 12.0,
            contact_threshold_mm: 1.5,
            ground_y: Some(0.0),
            ground_normal: [0.0, 1.0, 0.0],
            expected_contacts: vec![
                ExpectedContactRule { part_a: "/crate".into(), part_b: "/floor".into(), min_contact_pct: 60.0, max_gap_mm: 1.0, max_pen_mm: 0.5, max_support_tilt_deg: None },
                ExpectedContactRule { part_a: "/crate".into(), part_b: "__ground__".into(), min_contact_pct: 80.0, max_gap_mm: 1.0, max_pen_mm: 0.5, max_support_tilt_deg: Some(1.0) },
            ],
            forbidden_penetrations: Vec::new(),
            ignore_pairs: Vec::new(),
            lod: 0,
            time_s: None,
            output: crate::sight_compact::SightOutputOpts::default(),
        };
        let res = run_contact_graph_worker(&targets, &["/crate".into(), "/floor".into()], &spec);
        assert_eq!(res.get("passed").and_then(Json::as_bool), Some(true), "seated cube on quad floor must PASS: {res}");
    }

    #[test]
    fn negative_scale_mirrored_mesh_keeps_outward_normals_and_passes_contact_graph() {
        let mirrored_xf = Mat4::from_trs(Vec3::new(0.0, 0.5, 0.0), Quat::IDENTITY, Vec3::new(-1.0, 1.0, 1.0));
        let part = build_primitive_part("/mirrored", Shape::Cube, None, &mirrored_xf);
        let v3 = |a: [f32; 3]| Vec3::new(a[0], a[1], a[2]);
        for tri in part.indices.as_chunks::<3>().0 {
            let (p0, p1, p2) = (v3(part.positions[tri[0] as usize]), v3(part.positions[tri[1] as usize]), v3(part.positions[tri[2] as usize]));
            let fnrm = (p1 - p0).cross(p2 - p0).normalize();
            let ctr = (p0 + p1 + p2) * (1.0 / 3.0) - Vec3::new(0.0, 0.5, 0.0);
            assert!(fnrm.dot(ctr) > 0.0, "mirrored triangle winding must face outward: fnrm={fnrm:?} ctr={ctr:?}");
            for &vi in tri {
                let vn = v3(part.normals[vi as usize]);
                assert!(fnrm.dot(vn) > 0.99, "mirrored vertex normal must agree with outward face normal");
            }
        }
        let targets = vec![
            ContactTargetPayload::Primitive { path: "/mirrored".into(), shape: Shape::Cube, profile: None, world_xform: mirrored_xf },
            ContactTargetPayload::Primitive { path: "/floor".into(), shape: Shape::Quad, profile: None, world_xform: Mat4::from_trs(Vec3::ZERO, Quat::IDENTITY, Vec3::new(4.0, 1.0, 4.0)) },
        ];
        let spec = ContactGraphSpec {
            targets: Vec::new(), split_parts: true, proximity_band_mm: 12.0, contact_threshold_mm: 1.5,
            ground_y: Some(0.0), ground_normal: [0.0, 1.0, 0.0],
            expected_contacts: vec![ExpectedContactRule { part_a: "/mirrored".into(), part_b: "/floor".into(), min_contact_pct: 60.0, max_gap_mm: 1.0, max_pen_mm: 0.5, max_support_tilt_deg: None }],
            forbidden_penetrations: Vec::new(), ignore_pairs: Vec::new(), lod: 0, time_s: None,
            output: crate::sight_compact::SightOutputOpts::default(),
        };
        let res = run_contact_graph_worker(&targets, &["/mirrored".into(), "/floor".into()], &spec);
        assert_eq!(res.get("passed").and_then(Json::as_bool), Some(true), "mirrored cube must have zero inverted penetration: {res}");
    }
}
