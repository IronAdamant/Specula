//! Topology & Geometry Integrity audit passes.

use std::collections::{BTreeMap, BTreeSet};

use specula_core::dmath;
use specula_model::math3;

use crate::audit::{
    AuditCategory, AuditFinding, AuditProfile, AuditSeverity, GeometryAudit, SubmeshTopology,
    TopologyAudit,
};
use crate::ir::{AssetIR, GeometryIR, SkinWeightsIR};

pub(crate) fn push_finding(
    findings: &mut Vec<AuditFinding>,
    category: AuditCategory,
    severity: AuditSeverity,
    code: &str,
    target: impl Into<String>,
    message: impl Into<String>,
) {
    findings.push(AuditFinding {
        category,
        severity,
        code: code.to_owned(),
        target: target.into(),
        message: message.into(),
    });
}

#[inline]
pub(crate) fn quant_i64(v: f32, inv_eps: f64) -> i64 {
    dmath::round_f64(f64::from(v) * inv_eps) as i64
}

pub(crate) fn check_topology(
    geom: &GeometryIR,
    profile: &AuditProfile,
    findings: &mut Vec<AuditFinding>,
) -> TopologyAudit {
    let vertex_count = geom.positions.len();
    let index_count = geom.indices.len();
    let triangle_count = index_count / 3;
    let trailing_indices = index_count % 3;
    if trailing_indices != 0 {
        push_finding(
            findings,
            AuditCategory::Topology,
            AuditSeverity::Error,
            "trailing_indices",
            "geometry.indices",
            format!("index count {index_count} is not a multiple of 3 ({trailing_indices} trailing)"),
        );
    }

    let out_of_range_indices = geom.indices.iter().filter(|&&i| i as usize >= vertex_count).count();
    if out_of_range_indices > 0 {
        push_finding(
            findings,
            AuditCategory::Topology,
            AuditSeverity::Error,
            "index_out_of_range",
            "geometry.indices",
            format!("{out_of_range_indices} indices reference past vertex_count ({vertex_count})"),
        );
    }

    let mut submesh_coverage_valid = true;
    let mut submesh_stats = Vec::with_capacity(geom.submeshes.len());
    let mut cursor = 0usize;

    for (si, sub) in geom.submeshes.iter().enumerate() {
        let start = sub.first_index as usize;
        let count = sub.index_count as usize;
        let end = start.saturating_add(count);
        if !start.is_multiple_of(3) || !count.is_multiple_of(3) || end > index_count || start != cursor {
            submesh_coverage_valid = false;
            push_finding(
                findings,
                AuditCategory::Topology,
                AuditSeverity::Error,
                "invalid_submesh_range",
                sub.name.clone(),
                format!(
                    "submesh[{si}] range {start}..{end} is invalid or non-contiguous (expected start {cursor}, total indices {index_count})"
                ),
            );
        }
        cursor = end.min(index_count);

        let mut unique = BTreeSet::new();
        if start <= index_count {
            for &idx in &geom.indices[start..end.min(index_count)] {
                if (idx as usize) < vertex_count {
                    unique.insert(idx);
                }
            }
        }
        let unique_vertex_count = unique.len();
        let exceeds_vertex_cap =
            profile.max_vertices_per_submesh.is_some_and(|cap| unique_vertex_count > cap as usize);
        if exceeds_vertex_cap {
            let cap = profile.max_vertices_per_submesh.unwrap_or(0);
            push_finding(
                findings,
                AuditCategory::Topology,
                AuditSeverity::Error,
                "vertex_cap_exceeded",
                sub.name.clone(),
                format!("submesh uses {unique_vertex_count} unique vertices, exceeding cap {cap}"),
            );
        }
        submesh_stats.push(SubmeshTopology {
            name: sub.name.clone(),
            material_index: sub.material_index,
            unique_vertex_count,
            triangle_count: count / 3,
            zone_bit: sub.zone_bit,
            exceeds_vertex_cap,
        });
    }

    if !geom.submeshes.is_empty() && cursor != index_count {
        submesh_coverage_valid = false;
        push_finding(
            findings,
            AuditCategory::Topology,
            AuditSeverity::Error,
            "incomplete_submesh_coverage",
            "geometry.submeshes",
            format!("submeshes cover {cursor} indices out of {index_count}"),
        );
    }

    if geom.submeshes.is_empty() {
        if let Some(cap) = profile.max_vertices_per_submesh {
            if vertex_count > cap as usize {
                push_finding(
                    findings,
                    AuditCategory::Topology,
                    AuditSeverity::Error,
                    "vertex_cap_exceeded",
                    "geometry",
                    format!("geometry uses {vertex_count} vertices, exceeding submesh cap {cap}"),
                );
            }
        }
    }

    if let Some(cap) = profile.max_total_triangles {
        if triangle_count > cap as usize {
            push_finding(
                findings,
                AuditCategory::Topology,
                AuditSeverity::Error,
                "triangle_budget_exceeded",
                "geometry",
                format!("triangle count {triangle_count} exceeds budget {cap}"),
            );
        }
    }

    TopologyAudit {
        vertex_count,
        triangle_count,
        submesh_count: geom.submeshes.len(),
        index_count,
        trailing_indices,
        out_of_range_indices,
        submesh_coverage_valid,
        submesh_stats,
    }
}

pub(crate) fn check_geometry(
    asset: &AssetIR,
    profile: &AuditProfile,
    findings: &mut Vec<AuditFinding>,
) -> GeometryAudit {
    let geom = &asset.geometry;
    let non_finite_positions =
        geom.positions.iter().filter(|p| p.iter().any(|v| !v.is_finite())).count();
    let non_finite_normals =
        geom.normals.iter().filter(|n| n.iter().any(|v| !v.is_finite())).count();
    let mut non_finite_attributes = geom
        .tangents
        .iter()
        .filter(|t| t.iter().any(|v| !v.is_finite()))
        .count()
        + geom.bitangents.iter().filter(|b| b.iter().any(|v| !v.is_finite())).count()
        + geom.colors.iter().filter(|c| c.iter().any(|v| !v.is_finite())).count();
    for ch in &geom.uv_channels {
        non_finite_attributes += ch.iter().filter(|uv| !uv[0].is_finite() || !uv[1].is_finite()).count();
    }
    if let Some(skin) = &geom.skin {
        non_finite_attributes += match skin {
            SkinWeightsIR::Four { weights, .. } => {
                weights.iter().filter(|w| w.iter().any(|v| !v.is_finite())).count()
            }
            SkinWeightsIR::Eight { weights, .. } => {
                weights.iter().filter(|w| w.iter().any(|v| !v.is_finite())).count()
            }
        };
    }
    for s in &asset.sockets {
        let bad_env = s.sweep_envelope.is_some_and(|e| {
            !e.pitch_deg.iter().chain(&e.yaw_deg).chain(&e.fold_deg).all(|v| v.is_finite())
                || !e.swept_radius_m.is_finite()
        });
        if s.position.iter().any(|v| !v.is_finite())
            || s.rotation.iter().any(|v| !v.is_finite())
            || s.scale.iter().any(|v| !v.is_finite())
            || !s.radius_m.is_finite()
            || bad_env
        {
            non_finite_attributes += 1;
        }
    }

    if non_finite_positions + non_finite_normals + non_finite_attributes > 0 {
        push_finding(
            findings,
            AuditCategory::Geometry,
            AuditSeverity::Error,
            "non_finite_value",
            "geometry",
            format!(
                "non-finite values found (positions: {non_finite_positions}, normals: {non_finite_normals}, attributes/sockets: {non_finite_attributes})"
            ),
        );
    }

    let inv_eps = 1.0 / f64::from(profile.duplicate_vertex_eps_m.max(1e-9));
    let mut pos_map: BTreeMap<[i64; 3], u32> = BTreeMap::new();
    let mut welded_id: Vec<Option<u32>> = vec![None; geom.positions.len()];
    let mut duplicate_positions = 0usize;
    let mut full_vtx_set: BTreeSet<[i64; 8]> = BTreeSet::new();
    let mut duplicate_vertices = 0usize;
    let uv0 = geom.uv_channels.first();

    for (vi, &p) in geom.positions.iter().enumerate() {
        if !p.iter().all(|v| v.is_finite()) {
            continue;
        }
        let qp = [quant_i64(p[0], inv_eps), quant_i64(p[1], inv_eps), quant_i64(p[2], inv_eps)];
        let next_id = pos_map.len() as u32;
        let wid = match pos_map.get(&qp) {
            Some(&existing) => {
                duplicate_positions += 1;
                existing
            }
            None => {
                pos_map.insert(qp, next_id);
                next_id
            }
        };
        welded_id[vi] = Some(wid);

        let n = geom.normals.get(vi).copied().unwrap_or([0.0, 0.0, 0.0]);
        let uv = uv0.and_then(|c| c.get(vi).copied()).unwrap_or([0.0, 0.0]);
        if n.iter().all(|v| v.is_finite()) && uv.iter().all(|v| v.is_finite()) {
            let key = [
                qp[0],
                qp[1],
                qp[2],
                quant_i64(n[0], 1e4),
                quant_i64(n[1], 1e4),
                quant_i64(n[2], 1e4),
                quant_i64(uv[0], 1e4),
                quant_i64(uv[1], 1e4),
            ];
            if !full_vtx_set.insert(key) {
                duplicate_vertices += 1;
            }
        }
    }

    if duplicate_vertices > 0 {
        push_finding(
            findings,
            AuditCategory::Geometry,
            AuditSeverity::Warning,
            "duplicate_vertices",
            "geometry",
            format!("{duplicate_vertices} redundant quantized duplicate vertices detected"),
        );
    }

    let mut edges: BTreeMap<(u32, u32), (u32, u32)> = BTreeMap::new();
    let mut degenerate_triangles = 0usize;
    let mut valid_triangles = 0usize;
    let mut signed_vol6 = 0.0f64;

    for &[ia, ib, ic] in geom.indices.as_chunks::<3>().0 {
        let (a, b, c) = (ia as usize, ib as usize, ic as usize);
        if a >= geom.positions.len() || b >= geom.positions.len() || c >= geom.positions.len() {
            continue;
        }
        if a == b || b == c || c == a {
            degenerate_triangles += 1;
            continue;
        }
        let (pa, pb, pc) = (geom.positions[a], geom.positions[b], geom.positions[c]);
        if !pa.iter().chain(&pb).chain(&pc).all(|v| v.is_finite()) {
            continue;
        }
        let area2 = math3::length(math3::tri_normal(pa, pb, pc));
        if !area2.is_finite() || 0.5 * area2 < profile.min_triangle_area_m2 {
            degenerate_triangles += 1;
            continue;
        }
        valid_triangles += 1;

        let pa64 = [f64::from(pa[0]), f64::from(pa[1]), f64::from(pa[2])];
        let pb64 = [f64::from(pb[0]), f64::from(pb[1]), f64::from(pb[2])];
        let pc64 = [f64::from(pc[0]), f64::from(pc[1]), f64::from(pc[2])];
        let cross = [
            pb64[1] * pc64[2] - pb64[2] * pc64[1],
            pb64[2] * pc64[0] - pb64[0] * pc64[2],
            pb64[0] * pc64[1] - pb64[1] * pc64[0],
        ];
        signed_vol6 += pa64[0] * cross[0] + pa64[1] * cross[1] + pa64[2] * cross[2];

        if let (Some(wa), Some(wb), Some(wc)) = (welded_id[a], welded_id[b], welded_id[c]) {
            if wa != wb && wb != wc && wc != wa {
                for (u, v) in [(wa, wb), (wb, wc), (wc, wa)] {
                    let (lo, hi, fwd) = if u < v { (u, v, true) } else { (v, u, false) };
                    let entry = edges.entry((lo, hi)).or_insert((0, 0));
                    if fwd {
                        entry.0 += 1;
                    } else {
                        entry.1 += 1;
                    }
                }
            }
        }
    }

    if degenerate_triangles > 0 {
        push_finding(
            findings,
            AuditCategory::Geometry,
            AuditSeverity::Error,
            "degenerate_triangle",
            "geometry.indices",
            format!("{degenerate_triangles} degenerate or zero-area triangles detected"),
        );
    }

    let mut open_edges = 0usize;
    let mut non_manifold_edges = 0usize;
    let mut winding_conflicts = 0usize;
    for &(fwd, bwd) in edges.values() {
        let total = fwd + bwd;
        if total == 1 {
            open_edges += 1;
        } else if total > 2 {
            non_manifold_edges += 1;
        } else if total == 2 && (fwd == 2 || bwd == 2) {
            winding_conflicts += 1;
        }
    }

    if open_edges > 0 {
        let sev = if profile.require_watertight { AuditSeverity::Error } else { AuditSeverity::Warning };
        push_finding(
            findings,
            AuditCategory::Geometry,
            sev,
            "open_edge",
            "geometry",
            format!("{open_edges} open boundary edges detected"),
        );
    }
    if non_manifold_edges > 0 {
        push_finding(
            findings,
            AuditCategory::Geometry,
            AuditSeverity::Error,
            "non_manifold_edge",
            "geometry",
            format!("{non_manifold_edges} non-manifold edges (shared by >2 faces) detected"),
        );
    }
    if winding_conflicts > 0 {
        push_finding(
            findings,
            AuditCategory::Geometry,
            AuditSeverity::Error,
            "winding_conflict",
            "geometry",
            format!("{winding_conflicts} manifold edges have conflicting triangle winding"),
        );
    }

    let signed_volume_m3 = signed_vol6 / 6.0;
    let is_watertight =
        valid_triangles > 0 && open_edges == 0 && non_manifold_edges == 0 && winding_conflicts == 0;
    if is_watertight && signed_volume_m3 < 0.0 {
        push_finding(
            findings,
            AuditCategory::Geometry,
            AuditSeverity::Error,
            "inverted_winding",
            "geometry",
            format!("closed shell has negative signed volume ({signed_volume_m3:.6} m^3)"),
        );
    }

    let non_unit_normals = geom
        .normals
        .iter()
        .filter(|n| {
            n.iter().all(|v| v.is_finite())
                && (math3::length(**n) - 1.0).abs() > profile.normal_unit_tol
        })
        .count();
    if non_unit_normals > 0 {
        push_finding(
            findings,
            AuditCategory::Geometry,
            AuditSeverity::Error,
            "non_unit_normal",
            "geometry.normals",
            format!("{non_unit_normals} vertex normals deviate from unit length"),
        );
    }

    let non_unit_tangents = geom
        .tangents
        .iter()
        .filter(|t| {
            if !t.iter().all(|v| v.is_finite()) || *t == &[0.0, 0.0, 0.0, 0.0] {
                return false;
            }
            let xyz_len = math3::length([t[0], t[1], t[2]]);
            (xyz_len - 1.0).abs() > profile.tangent_unit_tol
                || (t[3].abs() - 1.0).abs() > profile.tangent_unit_tol
        })
        .count();
    if non_unit_tangents > 0 {
        push_finding(
            findings,
            AuditCategory::Geometry,
            AuditSeverity::Error,
            "non_unit_tangent",
            "geometry.tangents",
            format!("{non_unit_tangents} vertex tangents have non-unit xyz or invalid handedness w"),
        );
    }

    GeometryAudit {
        non_finite_positions,
        non_finite_normals,
        non_finite_attributes,
        degenerate_triangles,
        open_edges,
        non_manifold_edges,
        winding_conflicts,
        is_watertight,
        signed_volume_m3,
        duplicate_positions,
        duplicate_vertices,
        non_unit_normals,
        non_unit_tangents,
    }
}
