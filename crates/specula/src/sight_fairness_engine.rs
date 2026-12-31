//! Worker-offloaded 3D mesh fairness, hair-card plank, multi-angle silhouette, and single-pass
//! pose-invariant 5-digit hand proportions evaluators for `sight_measure` (`S7-3`, `S7-4`).
//!
//! Sight Next Phase S1: fixes `compute_focus_sphere` to split bilateral loops along their local /
//! PCA principal axis (aligned with entity `world_xform` local `+X`) with SE(3)-invariant radius
//! instead of hardcoded world `p[0] > mid_x`, and routes responses through `sight_compact`.
//! Zero GPU calls, zero disk I/O, zero `unsafe`, zero prints.

use specula_asset_ir::{AssetIR, HandleKind};
use specula_core::math::Mat4;
use specula_core::Json;
use specula_protocol::{SessionInfo, ToolOutput};
use specula_sight::{
    audit_dihedral_fairness, audit_hair_card_planks, audit_hand_proportions,
    audit_multi_angle_silhouette_3d_in_frame, DihedralFairnessConfig, HairCardPlankConfig,
    HandProportionsConfig, HandProportionsInput, MultiAngleSilhouetteConfig,
};

use crate::capture::Answer;
use crate::sight_compact::shape_sight_output;
use crate::sight_lab_engine::PosedEntityPayload;
use crate::sight_taper_engine::{prepare_taper_context, TaperSkeletonPayload};
use crate::sight_v7_tools::{HandProportionsSpec, MeshFairnessSpec};
use crate::workers::{JobKind, Offload};
use crate::{world_error, Engine};

impl Engine {
    /// Handles `sight_measure mode="mesh_fairness"`: extracts posed model payload and offloads
    /// per-submesh 3D dihedral smoothness, optional hair-card plank audit, and optional 4-angle
    /// 3D silhouette audit onto [`Engine::offload`].
    pub(crate) fn handle_sight_mesh_fairness(&mut self, spec: MeshFairnessSpec, session: &SessionInfo, to: Answer) {
        let resolved = self.resolve_sight_output(spec.output, session);
        let time_s = spec.time_s.map_or_else(|| self.time_s(), f64::from);
        let eid = match self.world.resolve(&spec.target_a) {
            Ok(id) => id,
            Err(e) => { let _ = to.reply.send(world_error(&e)); return; }
        };
        let payload = match self.extract_entity_payload(eid, spec.lod, time_s) {
            Ok(p) => p,
            Err(err) => { let _ = to.reply.send(ToolOutput::error(err)); return; }
        };
        let (reply, refused) = (to.reply.clone(), to.reply.clone());
        let sil_bytes = if spec.audit_silhouette { u64::from(spec.silhouette_size).saturating_mul(u64::from(spec.silhouette_size)).saturating_mul(4 * 4) } else { 0 };
        let mesh_bytes = payload.built.model.lods.get(payload.lod).or_else(|| payload.built.model.lods.first())
            .map_or(0u64, |m| (m.positions.len() * 64 + m.indices.len() * 8) as u64);
        let job = Offload::agent(JobKind::CaptureEncode, self.capture_owner(session), &session.id, to.call)
            .bytes(mesh_bytes.saturating_add(sil_bytes).max(65_536))
            .class(crate::schedule::Class::Render);
        let work = move |_: &crate::workers::Cancel| {
            let out = evaluate_mesh_fairness(&payload, &spec)
                .map_or_else(ToolOutput::error, |j| shape_sight_output("sight_measure", j, None, None, resolved));
            let _ = reply.send(out);
        };
        if let Err(e) = self.offload(job, work, move |_, r| {
            if let Err(f) = r { let _ = to.reply.send(f.to_output(JobKind::CaptureEncode)); }
        }) {
            refused.refuse(&e);
        }
    }

    /// Handles `sight_measure mode="hand_proportions"`: extracts posed model payload + skeleton
    /// and offloads single-pass all-5-digit proportions, palm ratio, and web-gap evaluation onto
    /// [`Engine::offload`].
    pub(crate) fn handle_sight_hand_proportions(&mut self, spec: HandProportionsSpec, session: &SessionInfo, to: Answer) {
        let resolved = self.resolve_sight_output(spec.output, session);
        let time_s = spec.time_s.map_or_else(|| self.time_s(), f64::from);
        let eid = match self.world.resolve(&spec.target_a) {
            Ok(id) => id,
            Err(e) => { let _ = to.reply.send(world_error(&e)); return; }
        };
        let payload = match self.extract_entity_payload(eid, spec.lod, time_s) {
            Ok(p) => p,
            Err(err) => { let _ = to.reply.send(ToolOutput::error(err)); return; }
        };
        let skel = self.extract_taper_skeleton(eid, &payload, time_s);
        let (reply, refused) = (to.reply.clone(), to.reply.clone());
        let mesh_bytes = payload.built.model.lods.get(payload.lod).or_else(|| payload.built.model.lods.first())
            .map_or(0u64, |m| (m.positions.len() * 56 + m.indices.len() * 4) as u64);
        let job = Offload::agent(JobKind::CaptureEncode, self.capture_owner(session), &session.id, to.call)
            .bytes(mesh_bytes.max(65_536))
            .class(crate::schedule::Class::Render);
        let work = move |_: &crate::workers::Cancel| {
            let out = evaluate_hand_proportions(&payload, skel.as_ref(), &spec)
                .map_or_else(ToolOutput::error, |j| shape_sight_output("sight_measure", j, None, None, resolved));
            let _ = reply.send(out);
        };
        if let Err(e) = self.offload(job, work, move |_, r| {
            if let Err(f) = r { let _ = to.reply.send(f.to_output(JobKind::CaptureEncode)); }
        }) {
            refused.refuse(&e);
        }
    }
}

/// Pure worker-side evaluator for `sight_measure mode="mesh_fairness"`.
pub(crate) fn evaluate_mesh_fairness(payload: &PosedEntityPayload, spec: &MeshFairnessSpec) -> Result<Json, String> {
    let ctx = prepare_taper_context(payload)?;
    let skel = payload.built.anims.as_ref().map(|a| &a.skeleton);
    let ir = if payload.lod == 0 {
        AssetIR::from_specula_model(&payload.built.model, skel)
    } else if let Some(lod_mesh) = payload.built.model.lods.get(payload.lod) {
        let mut single = payload.built.model.clone();
        single.lods = vec![lod_mesh.clone()];
        AssetIR::from_specula_model(&single, skel)
    } else {
        AssetIR::from_specula_model(&payload.built.model, skel)
    }.map_err(|e| format!("AssetIR conversion failed for '{}': {e}", payload.path))?;

    let dcfg = DihedralFairnessConfig {
        mode: spec.fairness_mode, sharp_dihedral_deg: spec.sharp_dihedral_deg, normal_agree_deg: spec.normal_agree_deg,
        crease_angle_deg: spec.crease_angle_deg, max_p95_dihedral_deg: spec.max_p95_dihedral_deg,
        max_sharp_edge_ratio: spec.max_sharp_edge_ratio, submesh_filter: spec.submesh_filter.clone(),
        loop_filter: spec.loop_filter.clone(), exempt_crease_loops: spec.exempt_crease_loops.clone(),
    };
    let dih_rep = audit_dihedral_fairness(&ir, &ctx.world_pos, Some(&ctx.world_normals), &dcfg);
    let (mut failures, mut passed) = (dih_rep.failures.clone(), dih_rep.passed);

    let run_cards = spec.audit_hair_cards.unwrap_or_else(|| spec.loop_filter.is_none() && spec.submesh_filter.is_none());
    let hair_rep = run_cards.then(|| {
        let mut hcfg = if spec.volumetric_hair { HairCardPlankConfig::sight_next_volumetric() } else { HairCardPlankConfig::default() };
        hcfg.max_card_width_mm_limit = spec.max_card_width_mm; hcfg.p95_card_width_mm_limit = spec.p95_card_width_mm;
        hcfg.max_scalp_float_mm_limit = spec.max_scalp_float_mm; hcfg.min_cross_section_curve_deg = spec.min_cross_section_curve_deg;
        if let Some(toks) = &spec.card_match_tokens { hcfg.card_match_tokens = toks.clone(); }
        let r = audit_hair_card_planks(&ir, &ctx.world_pos, &hcfg);
        passed &= r.passed; failures.extend(r.failures.iter().map(|f| format!("hair_cards: {f}"))); r
    });

    let sil_rep = spec.audit_silhouette.then(|| {
        let (center, radius) = match (spec.focus_center, spec.focus_radius_m) {
            (Some(c), Some(r)) => (c, r),
            (opt_c, opt_r) => {
                let (auto_c, auto_r) = compute_focus_sphere_in_frame(
                    &ir,
                    &ctx.world_pos,
                    spec.loop_filter.as_deref(),
                    &spec.silhouette_side,
                    Some(&payload.world_xform),
                );
                (opt_c.unwrap_or(auto_c), opt_r.unwrap_or(auto_r))
            }
        };
        let scfg = MultiAngleSilhouetteConfig {
            size: spec.silhouette_size,
            max_corner_limit_deg: spec.max_corner_limit_deg,
            loop_filter: spec.loop_filter.clone(),
            ..Default::default()
        };
        let basis = local_orthonormal_basis(&payload.world_xform);
        let r = audit_multi_angle_silhouette_3d_in_frame(&ir, &ctx.world_pos, center, radius, basis, &scfg);
        passed &= r.passed;
        failures.extend(r.failures.iter().map(|f| format!("silhouette: {f}")));
        r
    });

    let mut out = Json::obj([
        ("entity", Json::from(payload.path.as_str())),
        ("mode", Json::from("mesh_fairness")),
        ("passed", Json::Bool(passed)),
        ("dihedral_fairness", dih_rep.to_json()),
        ("failures", Json::arr(failures.iter().map(|s| Json::from(s.as_str())))),
    ]);
    if let Some(h) = hair_rep { out.set("hair_card_planks", h.to_json()); }
    if let Some(s) = sil_rep { out.set("multi_angle_silhouette", s.to_json()); }
    Ok(out)
}

/// Pure worker-side single-pass evaluator for `sight_measure mode="hand_proportions"`.
pub(crate) fn evaluate_hand_proportions(
    payload: &PosedEntityPayload,
    skeleton: Option<&TaperSkeletonPayload>,
    spec: &HandProportionsSpec,
) -> Result<Json, String> {
    let ctx = prepare_taper_context(payload)?;
    if ctx.skin_joints.len() != ctx.world_pos.len() || ctx.skin_weights.len() != ctx.world_pos.len() {
        return Err(format!("entity '{}' has no skinning weights for hand_proportions", payload.path));
    }
    let skel = skeleton.ok_or_else(|| format!("entity '{}' has no skeleton for hand_proportions", payload.path))?;
    if skel.bone_names.len() != skel.bone_world_positions.len() {
        return Err(format!("entity '{}' skeleton bone_names/positions length mismatch", payload.path));
    }
    let tails: &[[f32; 3]] = if skel.bone_world_tails.len() == skel.bone_names.len() {
        &skel.bone_world_tails
    } else {
        &[]
    };
    let inp = HandProportionsInput {
        label: &payload.path,
        positions: &ctx.world_pos,
        indices: ctx.indices,
        skin_joints: &ctx.skin_joints,
        skin_weights: &ctx.skin_weights,
        bone_names: &skel.bone_names,
        bone_heads: &skel.bone_world_positions,
        bone_tails: tails,
    };
    let cfg = HandProportionsConfig {
        side: spec.side.clone(),
        is_gripped: spec.is_gripped,
        slice_count: spec.slices,
        r_bound_m: spec.r_bound_m,
        min_palm_thick_ratio: spec.min_palm_thick_ratio,
        max_palm_thick_ratio: spec.max_palm_thick_ratio,
        min_middle_to_palm: spec.min_middle_to_palm,
        max_middle_to_palm: spec.max_middle_to_palm,
        max_cmc_outside_mm: spec.max_cmc_outside_mm,
        max_cmc_protrusion_ratio: spec.max_cmc_protrusion_ratio,
        min_web_gap_mm: spec.min_web_gap_mm,
        check_digit_taper: spec.check_digit_taper,
    };
    let report = audit_hand_proportions(&inp, &cfg);
    Ok(Json::obj([
        ("entity", Json::from(payload.path.as_str())),
        ("mode", Json::from("hand_proportions")),
        ("passed", Json::Bool(report.passed)),
        ("hand_proportions", report.to_json()),
    ]))
}

/// Computes an SE(3)-invariant focus sphere `(center, radius)` for `loop_filter` and bilateral
/// `side` (`"l"`, `"r"`, `"both"`). Splits bilateral lobes along their PCA principal separation
/// axis (oriented consistently with the entity's local `+X` basis from `world_xform`) rather than
/// hardcoded world `p[0] > mid_x`, and computes a rotation-invariant bounding radius.
fn compute_focus_sphere_in_frame(
    ir: &AssetIR,
    pos: &[[f32; 3]],
    loop_filter: Option<&str>,
    side: &str,
    world_xform: Option<&Mat4>,
) -> ([f32; 3], f32) {
    let tris = ir.geometry.indices.as_chunks::<3>().0;
    let mut loop_pts = Vec::new();
    if let (Some(lf), Some(prov)) = (loop_filter, ir.provenance.as_ref()) {
        let needle = lf.strip_prefix("loop::").or_else(|| lf.strip_prefix("loop:")).unwrap_or(lf).to_ascii_lowercase();
        for e in &prov.entries {
            let HandleKind::DrivenBy(s) = &e.handle else { continue };
            if !s.strip_prefix("loop::").is_some_and(|n| n.eq_ignore_ascii_case(&needle)) { continue; }
            for &(s0, e0) in &e.triangle_ranges {
                let lo = (s0 as usize).min(tris.len());
                let hi = (e0 as usize).clamp(lo, tris.len());
                for tri in &tris[lo..hi] {
                    for &vi in tri {
                        if let Some(&p) = pos.get(vi as usize).filter(|p| p.iter().all(|c| c.is_finite())) {
                            loop_pts.push(p);
                        }
                    }
                }
            }
        }
    }
    let basis_x = local_x_axis(world_xform);
    let mut pts: Vec<[f32; 3]> = if !loop_pts.is_empty() && matches!(side, "l" | "r") {
        let (ctr, axis) = principal_split_axis(&loop_pts, basis_x);
        let (mut lo_s, mut hi_s) = (f64::INFINITY, f64::NEG_INFINITY);
        for &p in &loop_pts {
            let s = dot3_f64([f64::from(p[0]) - ctr[0], f64::from(p[1]) - ctr[1], f64::from(p[2]) - ctr[2]], axis);
            lo_s = lo_s.min(s);
            hi_s = hi_s.max(s);
        }
        let mid_s = 0.5 * (lo_s + hi_s);
        loop_pts
            .into_iter()
            .filter(|&p| {
                let s = dot3_f64([f64::from(p[0]) - ctr[0], f64::from(p[1]) - ctr[1], f64::from(p[2]) - ctr[2]], axis);
                if side == "l" { s > mid_s + 0.005 } else { s < mid_s - 0.005 }
            })
            .collect()
    } else {
        loop_pts
    };
    if pts.is_empty() {
        pts.extend(pos.iter().copied().filter(|p| p.iter().all(|c| c.is_finite())));
    }
    if pts.is_empty() { return ([0.0; 3], 0.1); }
    let frame = world_xform.map(local_orthonormal_basis);
    se3_invariant_sphere(&pts, frame)
}

fn local_orthonormal_basis(xf: &Mat4) -> [[f32; 3]; 3] {
    let m = xf.to_cols_array();
    let norm = |v: [f32; 3], fb: [f32; 3]| -> [f32; 3] {
        let len = (v[0] * v[0] + v[1] * v[1] + v[2] * v[2]).sqrt();
        if len.is_finite() && len > 1e-6 { [v[0] / len, v[1] / len, v[2] / len] } else { fb }
    };
    let x = norm([m[0], m[1], m[2]], [1.0, 0.0, 0.0]);
    let y0 = [m[4], m[5], m[6]];
    let dxy = x[0] * y0[0] + x[1] * y0[1] + x[2] * y0[2];
    let y = norm([y0[0] - dxy * x[0], y0[1] - dxy * x[1], y0[2] - dxy * x[2]], [0.0, 1.0, 0.0]);
    let z = norm([x[1] * y[2] - x[2] * y[1], x[2] * y[0] - x[0] * y[2], x[0] * y[1] - x[1] * y[0]], [0.0, 0.0, 1.0]);
    [x, y, z]
}

fn local_x_axis(world_xform: Option<&Mat4>) -> [f64; 3] {
    if let Some(xf) = world_xform {
        let m = xf.to_cols_array();
        let v = [f64::from(m[0]), f64::from(m[1]), f64::from(m[2])];
        let len = (v[0] * v[0] + v[1] * v[1] + v[2] * v[2]).sqrt();
        if len.is_finite() && len > 1e-8 {
            return [v[0] / len, v[1] / len, v[2] / len];
        }
    }
    [1.0, 0.0, 0.0]
}

fn dot3_f64(a: [f64; 3], b: [f64; 3]) -> f64 { a[0] * b[0] + a[1] * b[1] + a[2] * b[2] }

/// Computes `(centroid, unit_principal_axis)` of `pts` via deterministic 3×3 symmetric Jacobi
/// eigendecomposition in `f64`, oriented to agree with `hint_x` (with deterministic fallback).
fn principal_split_axis(pts: &[[f32; 3]], hint_x: [f64; 3]) -> ([f64; 3], [f64; 3]) {
    let inv_n = 1.0 / (pts.len().max(1) as f64);
    let mut c = [0.0f64; 3];
    for &p in pts {
        c[0] += f64::from(p[0]);
        c[1] += f64::from(p[1]);
        c[2] += f64::from(p[2]);
    }
    c = [c[0] * inv_n, c[1] * inv_n, c[2] * inv_n];

    let mut cov = [[0.0f64; 3]; 3];
    for &p in pts {
        let d = [f64::from(p[0]) - c[0], f64::from(p[1]) - c[1], f64::from(p[2]) - c[2]];
        for r in 0..3 {
            for k in 0..3 {
                cov[r][k] += d[r] * d[k];
            }
        }
    }
    let mut vecs = [[1.0, 0.0, 0.0], [0.0, 1.0, 0.0], [0.0, 0.0, 1.0]];
    for _ in 0..18 {
        let (mut p, mut q, mut best) = (0usize, 1usize, cov[0][1].abs());
        for (i, j) in [(0, 2), (1, 2)] {
            if cov[i][j].abs() > best { best = cov[i][j].abs(); p = i; q = j; }
        }
        if best <= 1e-18 { break; }
        let tau = (cov[q][q] - cov[p][p]) / (2.0 * cov[p][q]);
        let t = if tau >= 0.0 { 1.0 / (tau + (1.0 + tau * tau).sqrt()) } else { -1.0 / (-tau + (1.0 + tau * tau).sqrt()) };
        let cs = 1.0 / (1.0 + t * t).sqrt();
        let sn = t * cs;
        let (app, aqq, apq) = (cov[p][p], cov[q][q], cov[p][q]);
        cov[p][p] = app - t * apq;
        cov[q][q] = aqq + t * apq;
        cov[p][q] = 0.0;
        cov[q][p] = 0.0;
        for r in 0..3 {
            if r != p && r != q {
                let (arp, arq) = (cov[r][p], cov[r][q]);
                cov[r][p] = cs * arp - sn * arq;
                cov[p][r] = cov[r][p];
                cov[r][q] = sn * arp + cs * arq;
                cov[q][r] = cov[r][q];
            }
            let (vrp, vrq) = (vecs[r][p], vecs[r][q]);
            vecs[r][p] = cs * vrp - sn * vrq;
            vecs[r][q] = sn * vrp + cs * vrq;
        }
    }
    let best_col = (0..3).max_by(|&a, &b| cov[a][a].total_cmp(&cov[b][b])).unwrap_or(0);
    let mut axis = [vecs[0][best_col], vecs[1][best_col], vecs[2][best_col]];
    let len = dot3_f64(axis, axis).sqrt();
    if !len.is_finite() || len <= 1e-12 || cov[best_col][best_col] <= 1e-14 {
        axis = hint_x;
    } else {
        axis = [axis[0] / len, axis[1] / len, axis[2] / len];
        let sign_dot = dot3_f64(axis, hint_x);
        let flip = if sign_dot.abs() > 1e-4 {
            sign_dot < 0.0
        } else if axis[2].abs() > 1e-4 {
            axis[2] < 0.0
        } else {
            axis[1] < 0.0
        };
        if flip { axis = [-axis[0], -axis[1], -axis[2]]; }
    }
    (c, axis)
}

/// Computes an SE(3) rotation-invariant bounding sphere `(center, radius)`:
/// centers at the AABB midpoint in the entity's orthonormal local basis when provided, or in the
/// point set's deterministic 3-axis Jacobi PCA orthonormal eigenframe when `local_basis` is
/// `None` (strictly SE(3)-invariant AND immune to vertex-density centroid skew, matching the
/// canonical identity basis on axis-aligned clouds).
fn se3_invariant_sphere(pts: &[[f32; 3]], local_basis: Option<[[f32; 3]; 3]>) -> ([f32; 3], f32) {
    let ax: [[f64; 3]; 3] = if let Some(b) = local_basis {
        [
            [f64::from(b[0][0]), f64::from(b[0][1]), f64::from(b[0][2])],
            [f64::from(b[1][0]), f64::from(b[1][1]), f64::from(b[1][2])],
            [f64::from(b[2][0]), f64::from(b[2][1]), f64::from(b[2][2])],
        ]
    } else {
        let inv_n = 1.0 / (pts.len().max(1) as f64);
        let mut mean = [0.0f64; 3];
        for &p in pts {
            mean[0] += f64::from(p[0]);
            mean[1] += f64::from(p[1]);
            mean[2] += f64::from(p[2]);
        }
        mean = [mean[0] * inv_n, mean[1] * inv_n, mean[2] * inv_n];
        let mut cov = [[0.0f64; 3]; 3];
        for &p in pts {
            let d = [f64::from(p[0]) - mean[0], f64::from(p[1]) - mean[1], f64::from(p[2]) - mean[2]];
            for i in 0..3 { for j in 0..3 { cov[i][j] += d[i] * d[j]; } }
        }
        let mut eig = [[1.0, 0.0, 0.0], [0.0, 1.0, 0.0], [0.0, 0.0, 1.0]];
        for _ in 0..16 {
            let (mut p, mut q, mut best) = (0usize, 1usize, 0.0f64);
            for (a, b) in [(0, 1), (0, 2), (1, 2)] {
                if cov[a][b].abs() > best { best = cov[a][b].abs(); p = a; q = b; }
            }
            if best < 1e-14 { break; }
            let tau = (cov[q][q] - cov[p][p]) / (2.0 * cov[p][q]);
            let t = if tau >= 0.0 { 1.0 / (tau + (1.0 + tau * tau).sqrt()) } else { -1.0 / (-tau + (1.0 + tau * tau).sqrt()) };
            let co = 1.0 / (1.0 + t * t).sqrt();
            let si = t * co;
            let (app, aqq, apq) = (cov[p][p], cov[q][q], cov[p][q]);
            cov[p][p] = co * co * app - 2.0 * si * co * apq + si * si * aqq;
            cov[q][q] = si * si * app + 2.0 * si * co * apq + co * co * aqq;
            cov[p][q] = 0.0; cov[q][p] = 0.0;
            for r in 0..3 {
                if r != p && r != q {
                    let (arp, arq) = (cov[r][p], cov[r][q]);
                    cov[r][p] = co * arp - si * arq; cov[p][r] = cov[r][p];
                    cov[r][q] = si * arp + co * arq; cov[q][r] = cov[r][q];
                }
                let (ep, eq) = (eig[r][p], eig[r][q]);
                eig[r][p] = co * ep - si * eq;
                eig[r][q] = si * ep + co * eq;
            }
        }
        let col = |k: usize| {
            let v = [eig[0][k], eig[1][k], eig[2][k]];
            let l = dot3_f64(v, v).sqrt();
            if l > 1e-12 { [v[0] / l, v[1] / l, v[2] / l] } else { [f64::from(u8::from(k == 0)), f64::from(u8::from(k == 1)), f64::from(u8::from(k == 2))] }
        };
        [col(0), col(1), col(2)]
    };
    let (mut lo, mut hi) = ([f64::INFINITY; 3], [f64::NEG_INFINITY; 3]);
    for &p in pts {
        let pf = [f64::from(p[0]), f64::from(p[1]), f64::from(p[2])];
        for k in 0..3 {
            let s = dot3_f64(pf, ax[k]);
            lo[k] = lo[k].min(s);
            hi[k] = hi[k].max(s);
        }
    }
    let m = [0.5 * (lo[0] + hi[0]), 0.5 * (lo[1] + hi[1]), 0.5 * (lo[2] + hi[2])];
    let c = [
        m[0] * ax[0][0] + m[1] * ax[1][0] + m[2] * ax[2][0],
        m[0] * ax[0][1] + m[1] * ax[1][1] + m[2] * ax[2][1],
        m[0] * ax[0][2] + m[1] * ax[1][2] + m[2] * ax[2][2],
    ];
    let mut r2 = 0.0f64;
    for &p in pts {
        let d = [f64::from(p[0]) - c[0], f64::from(p[1]) - c[1], f64::from(p[2]) - c[2]];
        r2 = r2.max(dot3_f64(d, d));
    }
    ([c[0] as f32, c[1] as f32, c[2] as f32], (r2.sqrt() as f32).max(0.025))
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::sight_compact::SightOutputOpts;
    use crate::world::EntityKey;
    use specula_core::math::{Quat, Vec3};
    use std::collections::BTreeMap;
    use std::sync::Arc;

    #[test]
    fn mesh_fairness_evaluates_clean_sphere_model() {
        let style = specula_model::Style::parse(crate::models::MINIMAL_STYLE_HINT).unwrap();
        let model = specula_model::build(
            r#"{"recipe":1,"name":"orb","parts":[{"name":"body","material":"matte","shape":{"op":"sphere","radius":0.2,"subdivisions":3}}]}"#,
            &specula_model::BuildParams::new(&style),
        ).unwrap();
        let built = Arc::new(crate::models::Built {
            id: 1, model, content: 0, build_ms: 0.0, style: std::path::PathBuf::new(), anims: None,
            anim_note: None, textures: Vec::new(), materials: BTreeMap::new(), warnings: Vec::new(),
        });
        let payload = PosedEntityPayload {
            built, lod: 0, world_xform: Mat4::IDENTITY, bones: None, morph_weights: None, path: "/orb".into(),
        };
        let spec = MeshFairnessSpec {
            target_a: EntityKey::Path("/orb".into()), fairness_mode: specula_sight::FairnessMode::Organic,
            sharp_dihedral_deg: 26.0, normal_agree_deg: 15.0, crease_angle_deg: 30.0, max_p95_dihedral_deg: 24.0,
            max_sharp_edge_ratio: 0.04, submesh_filter: None, loop_filter: None, exempt_crease_loops: Vec::new(), audit_hair_cards: Some(false), volumetric_hair: false,
            card_match_tokens: None, max_card_width_mm: 12.0, p95_card_width_mm: 10.5, max_scalp_float_mm: 6.0,
            min_cross_section_curve_deg: None, audit_silhouette: true, silhouette_side: "both".into(),
            focus_center: None, focus_radius_m: None, silhouette_size: 128, max_corner_limit_deg: 24.0,
            lod: 0, time_s: None, output: SightOutputOpts::default(),
        };
        let res = evaluate_mesh_fairness(&payload, &spec).expect("fairness");
        assert_eq!(res.get("passed").and_then(Json::as_bool), Some(true), "res={res}");
        assert!(res.get("multi_angle_silhouette").and_then(|s| s.get("passed")).and_then(Json::as_bool) == Some(true));
    }

    #[test]
    fn compute_focus_sphere_is_se3_rotation_and_translation_invariant() {
        let style = specula_model::Style::parse(crate::models::MINIMAL_STYLE_HINT).unwrap();
        let model = specula_model::build(
            r#"{"recipe":1,"name":"orb","parts":[{"name":"body","material":"matte","shape":{"op":"box","size":[0.1,0.1,0.1]}}]}"#,
            &specula_model::BuildParams::new(&style),
        ).unwrap();
        let mut ir = AssetIR::from_specula_model(&model, None).unwrap();
        ir.geometry.indices = vec![0, 1, 2, 3, 4, 5];
        let base = vec![
            [0.08, 1.66, 0.0], [0.12, 1.66, 0.0], [0.10, 1.70, 0.0],
            [-0.12, 1.66, 0.0], [-0.08, 1.66, 0.0], [-0.10, 1.70, 0.0],
        ];
        ir.provenance = Some(specula_asset_ir::ProvenanceTableIR {
            entries: vec![specula_asset_ir::ProvenanceEntry {
                handle: HandleKind::DrivenBy("loop::face.ear".into()),
                triangle_ranges: vec![(0, 2)], vertex_ranges: vec![(0, 6)],
                triangle_count: 2, vertex_count: 6,
            }],
        });
        let (cl0, rl0) = compute_focus_sphere_in_frame(&ir, &base, Some("face.ear"), "l", Some(&Mat4::IDENTITY));
        let (cr0, rr0) = compute_focus_sphere_in_frame(&ir, &base, Some("face.ear"), "r", Some(&Mat4::IDENTITY));
        assert!((cl0[0] - 0.10).abs() < 1e-4 && (cr0[0] + 0.10).abs() < 1e-4);

        // Oblique SE(3) rotation (37°, -23°, 61°) + large translation (3, -2, 5):
        // left & right ear focus spheres MUST transform equivariantly with identical radius!
        let rot = Quat::from_euler_xyz_deg(37.0, -23.0, 61.0);
        let xf = Mat4::from_trs(Vec3::new(3.0, -2.0, 5.0), rot, Vec3::ONE);
        let rot_pos: Vec<[f32; 3]> = base.iter().map(|&p| {
            let w = xf.transform_point(Vec3::new(p[0], p[1], p[2]));
            [w.x, w.y, w.z]
        }).collect();
        let (cl1, rl1) = compute_focus_sphere_in_frame(&ir, &rot_pos, Some("face.ear"), "l", Some(&xf));
        let (cr1, rr1) = compute_focus_sphere_in_frame(&ir, &rot_pos, Some("face.ear"), "r", Some(&xf));
        let exp_l = xf.transform_point(Vec3::new(cl0[0], cl0[1], cl0[2]));
        let exp_r = xf.transform_point(Vec3::new(cr0[0], cr0[1], cr0[2]));
        assert!((Vec3::new(cl1[0], cl1[1], cl1[2]) - exp_l).length() < 1e-4, "left ear rotated center drift: got {cl1:?} exp {exp_l:?}");
        assert!((Vec3::new(cr1[0], cr1[1], cr1[2]) - exp_r).length() < 1e-4, "right ear rotated center drift: got {cr1:?} exp {exp_r:?}");
        assert!((rl1 - rl0).abs() < 1e-5 && (rr1 - rr0).abs() < 1e-5, "radius must be strictly SE(3)-invariant");

        // Even with identity world_xform (pre-rotated mesh by 90° Y so ears are along Z), PCA splits both lobes cleanly!
        let y90 = Mat4::from_trs(Vec3::ZERO, Quat::from_axis_angle(Vec3::Y, 90.0f32.to_radians()), Vec3::ONE);
        let z_pos: Vec<[f32; 3]> = base.iter().map(|&p| { let w = y90.transform_point(Vec3::new(p[0], p[1], p[2])); [w.x, w.y, w.z] }).collect();
        let (czl, rzl) = compute_focus_sphere_in_frame(&ir, &z_pos, Some("face.ear"), "l", None);
        let (czr, rzr) = compute_focus_sphere_in_frame(&ir, &z_pos, Some("face.ear"), "r", None);
        assert!((czl[2] - czr[2]).abs() > 1.8e-1 && (rzl - rl0).abs() < 1e-5 && (rzr - rr0).abs() < 1e-5);
    }
}
