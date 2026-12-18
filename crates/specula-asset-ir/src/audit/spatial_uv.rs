//! Spatial & Scale and UV & Material Health audit passes.

use std::collections::{BTreeMap, VecDeque};

use specula_model::math3;

use crate::audit::topo_geom::{push_finding, quant_i64};
use crate::audit::{
    AuditCategory, AuditFinding, AuditProfile, AuditSeverity, GeometryAudit, SpatialAudit,
    UvChannelAudit, UvMaterialAudit,
};
use crate::ir::{AssetIR, GeometryIR};

fn ritter_tightened_sphere(points: &[[f32; 3]]) -> ([f32; 3], f32) {
    let finite: Vec<[f64; 3]> = points
        .iter()
        .filter(|p| p.iter().all(|v| v.is_finite()))
        .map(|p| [f64::from(p[0]), f64::from(p[1]), f64::from(p[2])])
        .collect();
    if finite.is_empty() {
        return ([0.0; 3], 0.0);
    }
    let mut ext = [0usize; 6];
    for (i, p) in finite.iter().enumerate() {
        if p[0] < finite[ext[0]][0] { ext[0] = i; }
        if p[0] > finite[ext[1]][0] { ext[1] = i; }
        if p[1] < finite[ext[2]][1] { ext[2] = i; }
        if p[1] > finite[ext[3]][1] { ext[3] = i; }
        if p[2] < finite[ext[4]][2] { ext[4] = i; }
        if p[2] > finite[ext[5]][2] { ext[5] = i; }
    }
    let dist2 = |a: [f64; 3], b: [f64; 3]| -> f64 {
        let (dx, dy, dz) = (a[0] - b[0], a[1] - b[1], a[2] - b[2]);
        dx * dx + dy * dy + dz * dz
    };
    let mut best_pair = (ext[0], ext[1]);
    let mut best_d2 = -1.0f64;
    for a in 0..6 {
        for b in (a + 1)..6 {
            let d2 = dist2(finite[ext[a]], finite[ext[b]]);
            if d2 > best_d2 {
                best_d2 = d2;
                best_pair = (ext[a], ext[b]);
            }
        }
    }
    let (pa, pb) = (finite[best_pair.0], finite[best_pair.1]);
    let mut r_center = [0.5 * (pa[0] + pb[0]), 0.5 * (pa[1] + pb[1]), 0.5 * (pa[2] + pb[2])];
    let mut r_radius = 0.5 * best_d2.max(0.0).sqrt();
    for &p in &finite {
        let d2 = dist2(p, r_center);
        if d2 > r_radius * r_radius {
            let d = d2.sqrt();
            let new_r = 0.5 * (r_radius + d);
            let k = (new_r - r_radius) / d;
            r_center = [
                r_center[0] + (p[0] - r_center[0]) * k,
                r_center[1] + (p[1] - r_center[1]) * k,
                r_center[2] + (p[2] - r_center[2]) * k,
            ];
            r_radius = new_r;
        }
    }
    let r_exact = finite.iter().map(|&p| dist2(p, r_center)).fold(0.0f64, f64::max).sqrt();

    let b_center = [
        0.5 * (finite[ext[0]][0] + finite[ext[1]][0]),
        0.5 * (finite[ext[2]][1] + finite[ext[3]][1]),
        0.5 * (finite[ext[4]][2] + finite[ext[5]][2]),
    ];
    let b_exact = finite.iter().map(|&p| dist2(p, b_center)).fold(0.0f64, f64::max).sqrt();

    let (mut center, mut radius) = if b_exact < r_exact { (b_center, b_exact) } else { (r_center, r_exact) };

    for step in 0..16 {
        let mut far_idx = 0;
        let mut far_d2 = -1.0f64;
        for (i, &p) in finite.iter().enumerate() {
            let d2 = dist2(p, center);
            if d2 > far_d2 {
                far_d2 = d2;
                far_idx = i;
            }
        }
        let alpha = 0.5 / f64::from((step + 2) as u32);
        let cand = [
            center[0] + (finite[far_idx][0] - center[0]) * alpha,
            center[1] + (finite[far_idx][1] - center[1]) * alpha,
            center[2] + (finite[far_idx][2] - center[2]) * alpha,
        ];
        let cand_r = finite.iter().map(|&p| dist2(p, cand)).fold(0.0f64, f64::max).sqrt();
        if cand_r < radius {
            center = cand;
            radius = cand_r;
        }
    }
    let final_r = finite.iter().map(|&p| dist2(p, center)).fold(0.0f64, f64::max).sqrt();
    ([center[0] as f32, center[1] as f32, center[2] as f32], final_r as f32)
}

pub(crate) fn check_spatial(
    geom: &GeometryIR,
    geom_audit: &GeometryAudit,
    profile: &AuditProfile,
) -> SpatialAudit {
    let (aabb_min, aabb_max) = geom.aabb().unwrap_or(([0.0; 3], [0.0; 3]));
    let extents = math3::sub(aabb_max, aabb_min);
    let (bounding_sphere_center, bounding_sphere_radius) = ritter_tightened_sphere(&geom.positions);

    let mut surface_area_m2 = 0.0f64;
    let mut area_weighted = [0.0f64; 3];
    let mut vol_weighted = [0.0f64; 3];

    for &[ia, ib, ic] in geom.indices.as_chunks::<3>().0 {
        let (a, b, c) = (ia as usize, ib as usize, ic as usize);
        if a >= geom.positions.len() || b >= geom.positions.len() || c >= geom.positions.len() {
            continue;
        }
        let (pa, pb, pc) = (geom.positions[a], geom.positions[b], geom.positions[c]);
        if !pa.iter().chain(&pb).chain(&pc).all(|v| v.is_finite()) {
            continue;
        }
        let area = 0.5 * f64::from(math3::length(math3::tri_normal(pa, pb, pc)));
        if area.is_finite() && area > 0.0 {
            surface_area_m2 += area;
            for k in 0..3 {
                let c_tri = (f64::from(pa[k]) + f64::from(pb[k]) + f64::from(pc[k])) / 3.0;
                area_weighted[k] += area * c_tri;
            }
        }
        let pa64 = [f64::from(pa[0]), f64::from(pa[1]), f64::from(pa[2])];
        let pb64 = [f64::from(pb[0]), f64::from(pb[1]), f64::from(pb[2])];
        let pc64 = [f64::from(pc[0]), f64::from(pc[1]), f64::from(pc[2])];
        let cr = [
            pb64[1] * pc64[2] - pb64[2] * pc64[1],
            pb64[2] * pc64[0] - pb64[0] * pc64[2],
            pb64[0] * pc64[1] - pb64[1] * pc64[0],
        ];
        let v_tet = (pa64[0] * cr[0] + pa64[1] * cr[1] + pa64[2] * cr[2]) / 6.0;
        for k in 0..3 {
            vol_weighted[k] += v_tet * 0.25 * (pa64[k] + pb64[k] + pc64[k]);
        }
    }

    let area_centroid = if surface_area_m2 > 1e-12 {
        [
            (area_weighted[0] / surface_area_m2) as f32,
            (area_weighted[1] / surface_area_m2) as f32,
            (area_weighted[2] / surface_area_m2) as f32,
        ]
    } else {
        math3::scale(math3::add(aabb_min, aabb_max), 0.5)
    };

    let volume_centroid = if geom_audit.is_watertight && geom_audit.signed_volume_m3.abs() > 1e-12 {
        let v = geom_audit.signed_volume_m3;
        Some([(vol_weighted[0] / v) as f32, (vol_weighted[1] / v) as f32, (vol_weighted[2] / v) as f32])
    } else {
        None
    };

    let ground_delta_y = aabb_min[1];
    let origin_xz_offset = [0.5 * (aabb_min[0] + aabb_max[0]), 0.5 * (aabb_min[2] + aabb_max[2])];
    let is_ground_snapped = ground_delta_y.abs() <= profile.ground_snap_tol_m;

    SpatialAudit {
        aabb_min,
        aabb_max,
        extents,
        bounding_sphere_center,
        bounding_sphere_radius,
        surface_area_m2,
        area_centroid,
        volume_centroid,
        ground_delta_y,
        origin_xz_offset,
        is_ground_snapped,
    }
}

pub(crate) fn check_uv_material(
    asset: &AssetIR,
    profile: &AuditProfile,
    findings: &mut Vec<AuditFinding>,
) -> UvMaterialAudit {
    let geom = &asset.geometry;
    let has_tris = geom.triangle_count() > 0;
    let missing_uvs = has_tris && geom.uv_channels.is_empty();
    let missing_tangents = has_tris && geom.tangents.is_empty();
    if missing_uvs {
        push_finding(
            findings,
            AuditCategory::UvMaterial,
            AuditSeverity::Warning,
            "missing_uv",
            "geometry.uv_channels",
            "geometry has triangles but no UV channels",
        );
    }
    if missing_tangents {
        push_finding(
            findings,
            AuditCategory::UvMaterial,
            AuditSeverity::Warning,
            "missing_tangent",
            "geometry.tangents",
            "geometry has triangles but no tangents",
        );
    }

    let mut channels = Vec::with_capacity(geom.uv_channels.len());
    for (ci, uvs) in geom.uv_channels.iter().enumerate() {
        let mut out_of_unit = 0usize;
        let mut uv_min = [f32::INFINITY; 2];
        let mut uv_max = [f32::NEG_INFINITY; 2];
        for &uv in uvs {
            if !uv[0].is_finite() || !uv[1].is_finite() {
                continue;
            }
            if uv[0] < 0.0 || uv[0] > 1.0 || uv[1] < 0.0 || uv[1] > 1.0 {
                out_of_unit += 1;
            }
            uv_min[0] = uv_min[0].min(uv[0]);
            uv_min[1] = uv_min[1].min(uv[1]);
            uv_max[0] = uv_max[0].max(uv[0]);
            uv_max[1] = uv_max[1].max(uv[1]);
        }
        if !uv_min[0].is_finite() {
            uv_min = [0.0; 2];
            uv_max = [0.0; 2];
        }
        if out_of_unit > 0 {
            let sev = if profile.strict_uv_unit_square {
                AuditSeverity::Error
            } else {
                AuditSeverity::Warning
            };
            push_finding(
                findings,
                AuditCategory::UvMaterial,
                sev,
                "uv_out_of_unit_square",
                format!("uv_channels[{ci}]"),
                format!("{out_of_unit} vertices lie outside [0, 1] UV unit square"),
            );
        }

        let tri_count = geom.triangle_count();
        let mut edge_tris: BTreeMap<([i64; 2], [i64; 2]), Vec<usize>> = BTreeMap::new();
        let mut uv_area_coverage = 0.0f64;
        let mut densities: Vec<f64> = Vec::new();
        let mut valid_tri = vec![false; tri_count];

        for (ti, &[ia, ib, ic]) in geom.indices.as_chunks::<3>().0.iter().enumerate() {
            let (a, b, c) = (ia as usize, ib as usize, ic as usize);
            if a >= uvs.len() || b >= uvs.len() || c >= uvs.len()
                || a >= geom.positions.len() || b >= geom.positions.len() || c >= geom.positions.len()
            {
                continue;
            }
            let (ua, ub, uc) = (uvs[a], uvs[b], uvs[c]);
            if !ua.iter().chain(&ub).chain(&uc).all(|v| v.is_finite()) {
                continue;
            }
            valid_tri[ti] = true;
            let du1 = f64::from(ub[0] - ua[0]);
            let dv1 = f64::from(ub[1] - ua[1]);
            let du2 = f64::from(uc[0] - ua[0]);
            let dv2 = f64::from(uc[1] - ua[1]);
            let uv_area = 0.5 * (du1 * dv2 - du2 * dv1).abs();
            uv_area_coverage += uv_area;

            let world_area = 0.5 * f64::from(math3::length(math3::tri_normal(
                geom.positions[a],
                geom.positions[b],
                geom.positions[c],
            )));
            if world_area > f64::from(profile.min_triangle_area_m2) && uv_area > 1e-12 {
                densities.push((uv_area / world_area).sqrt());
            }

            let qa = [quant_i64(ua[0], 1e5), quant_i64(ua[1], 1e5)];
            let qb = [quant_i64(ub[0], 1e5), quant_i64(ub[1], 1e5)];
            let qc = [quant_i64(uc[0], 1e5), quant_i64(uc[1], 1e5)];
            for (p, q) in [(qa, qb), (qb, qc), (qc, qa)] {
                let key = if p <= q { (p, q) } else { (q, p) };
                edge_tris.entry(key).or_default().push(ti);
            }
        }

        let mut adj: Vec<Vec<usize>> = vec![Vec::new(); tri_count];
        for tris in edge_tris.values() {
            for pair in tris.windows(2) {
                if pair[0] != pair[1] {
                    adj[pair[0]].push(pair[1]);
                    adj[pair[1]].push(pair[0]);
                }
            }
        }
        let mut visited = vec![false; tri_count];
        let mut island_count = 0usize;
        let mut queue = VecDeque::new();
        for t in 0..tri_count {
            if !valid_tri[t] || visited[t] {
                continue;
            }
            island_count += 1;
            visited[t] = true;
            queue.push_back(t);
            while let Some(cur) = queue.pop_front() {
                for &nxt in &adj[cur] {
                    if !visited[nxt] {
                        visited[nxt] = true;
                        queue.push_back(nxt);
                    }
                }
            }
        }

        let texel_density_cov = if densities.len() >= 2 {
            let mean = densities.iter().copied().sum::<f64>() / densities.len() as f64;
            if mean > 1e-12 {
                let var = densities.iter().map(|&d| (d - mean) * (d - mean)).sum::<f64>()
                    / densities.len() as f64;
                var.sqrt() / mean
            } else {
                0.0
            }
        } else {
            0.0
        };

        channels.push(UvChannelAudit {
            channel: ci,
            out_of_unit_square_vertices: out_of_unit,
            uv_min,
            uv_max,
            island_count,
            uv_area_coverage,
            texel_density_cov,
        });
    }

    let mut used = vec![false; asset.materials.len()];
    let mut invalid_material_refs = Vec::new();
    for sub in &geom.submeshes {
        if sub.material_index < asset.materials.len() {
            used[sub.material_index] = true;
        } else {
            invalid_material_refs.push((sub.name.clone(), sub.material_index));
            push_finding(
                findings,
                AuditCategory::UvMaterial,
                AuditSeverity::Error,
                "invalid_material_slot",
                sub.name.clone(),
                format!(
                    "submesh references material_index {} but only {} materials exist",
                    sub.material_index,
                    asset.materials.len()
                ),
            );
        }
    }
    let mut unassigned_material_slots = Vec::new();
    for (i, mat) in asset.materials.iter().enumerate() {
        if !used[i] {
            unassigned_material_slots.push(mat.name.clone());
            push_finding(
                findings,
                AuditCategory::UvMaterial,
                AuditSeverity::Warning,
                "unassigned_material_slot",
                mat.name.clone(),
                format!("material slot[{i}] '{}' is not referenced by any submesh", mat.name),
            );
        }
    }

    UvMaterialAudit {
        uv_channel_count: geom.uv_channels.len(),
        missing_uvs,
        missing_tangents,
        channels,
        material_count: asset.materials.len(),
        invalid_material_refs,
        unassigned_material_slots,
    }
}
