//! Starfield (Creation Engine 2) external `.mesh` binary geometry writer.
//!
//! Responsibilities:
//! - Enforces the hard `<= 65,535` vertex cap per `.mesh` (`CodecError::limit_exceeded` by default,
//!   with optional deterministic submesh-partitioning mode).
//! - Runs [`AuditEngine`] with a CE2 audit profile pre-write (enforcing finite coordinates, no
//!   degenerate triangles, consistent outward winding, valid submesh ranges, and valid UVs).
//! - Builds deterministic spatial-locality meshlets (`<= 64` vertices, `<= 126` triangles) with
//!   exact bounding spheres and backface normal cones via [`crate::mesh_pack::build_meshlets`].
//! - Serializes the binary `.mesh` buffer with quantized snorm16 positions + scale/offset bounds,
//!   10-10-10-2 packed normals and MikkTSpace tangents (with handedness sign), IEEE-754 `f16`
//!   `UV0`/`UV1`, RGBA8 vertex colors, 4/8-influence skinning weights, `u16` triangle indices,
//!   submesh ranges, and meshlet + culling-data sections.

use std::collections::BTreeMap;

use specula_asset_ir::{
    canon_f32, AssetIR, AuditEngine, AuditProfile, AuditReport, AuditSeverity, CodecError,
    CodecWarning, CoordinateSystem, GeometryIR, SkinWeightsIR, SubmeshIR,
};
use specula_core::bytes::ByteWriter;
use specula_core::hash::StableHasher;

use crate::mesh_pack::{
    build_meshlets, compute_aabb_and_sphere, f32_to_f16, pack_10_10_10_2, pack_rgba8,
    pack_snorm16_position, quantize_weights_u16, BuiltMeshlets,
};
use crate::space::{dir_to_ce2, point_to_ce2, tangent_to_ce2};

/// Magic tag identifying a Creation Engine 2 `.mesh` binary stream emitted by `specula-ce2`.
pub const CE2_MESH_MAGIC: [u8; 4] = *b"CE2M";

/// Binary format version for `CE2M` payloads.
pub const CE2_MESH_FORMAT_VERSION: u32 = 2;

/// Hard Creation Engine 2 vertex limit per external `.mesh` file (`u16` index space).
pub const CE2_MAX_VERTICES_PER_MESH: usize = 65_535;

/// Policy when a geometry buffer exceeds [`CE2_MAX_VERTICES_PER_MESH`].
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub enum SubmeshPartitionMode {
    /// Reject with [`CodecError::limit_exceeded`] (default CE2 single-mesh gate).
    #[default]
    Reject,
    /// Deterministically partition into multiple `.mesh` chunks, each `<= 65,535` vertices.
    Partition,
}

/// Bit flags recorded in the `.mesh` binary header.
pub const MESH_FLAG_HAS_NORMALS: u32 = 1 << 0;
pub const MESH_FLAG_HAS_TANGENTS: u32 = 1 << 1;
pub const MESH_FLAG_HAS_COLORS: u32 = 1 << 2;
pub const MESH_FLAG_HAS_SKIN: u32 = 1 << 3;

/// Encoded `.mesh` binary artifact and summary statistics for NIF linking.
#[derive(Clone, Debug, PartialEq)]
pub struct EncodedCe2Mesh {
    pub part_index: usize,
    pub bytes: Vec<u8>,
    pub content_hash: u64,
    pub vertex_count: u32,
    pub triangle_count: u32,
    pub meshlet_count: u32,
    pub aabb_min: [f32; 3],
    pub aabb_max: [f32; 3],
    pub sphere_center: [f32; 3],
    pub sphere_radius: f32,
    pub submeshes: Vec<SubmeshIR>,
}

/// Builds the Creation Engine 2 [`AuditProfile`] enforced before writing `.mesh` geometry.
pub fn ce2_audit_profile(
    partition_mode: SubmeshPartitionMode,
    strict_uv_unit_square: bool,
) -> AuditProfile {
    let mut profile = AuditProfile::custom("starfield_ce2")
        .strict_uv_unit_square(strict_uv_unit_square);
    if partition_mode == SubmeshPartitionMode::Reject {
        profile = profile.max_vertices_per_submesh(CE2_MAX_VERTICES_PER_MESH as u32);
    }
    profile
}

/// Runs [`AuditEngine`] pre-write and converts any blocking geometry/topology/UV errors into
/// structured [`CodecError`] values while surfacing non-fatal findings as [`CodecWarning`].
pub fn run_prewrite_audit(
    asset: &AssetIR,
    partition_mode: SubmeshPartitionMode,
    strict_uv_unit_square: bool,
) -> Result<(AuditReport, Vec<CodecWarning>), CodecError> {
    let profile = ce2_audit_profile(partition_mode, strict_uv_unit_square);
    let report = AuditEngine::audit(asset, &profile);

    // Explicitly enforce UV channel length consistency and finiteness.
    let vcount = asset.geometry.vertex_count();
    for (ci, ch) in asset.geometry.uv_channels.iter().enumerate() {
        if ch.len() != vcount {
            return Err(CodecError::validation_failed(
                format!("geometry.uv_channels[{ci}]"),
                format!("UV channel length {} does not match vertex count {vcount}", ch.len()),
            ));
        }
        if ch.iter().any(|uv| !uv[0].is_finite() || !uv[1].is_finite()) {
            return Err(CodecError::validation_failed(
                format!("geometry.uv_channels[{ci}]"),
                "UV channel contains non-finite coordinates",
            ));
        }
    }

    if partition_mode == SubmeshPartitionMode::Reject && vcount > CE2_MAX_VERTICES_PER_MESH {
        return Err(CodecError::limit_exceeded(
            "geometry.positions",
            format!(
                "vertex count {vcount} exceeds CE2 hard cap of {CE2_MAX_VERTICES_PER_MESH} per .mesh"
            ),
        ));
    }

    for f in &report.findings {
        if f.severity != AuditSeverity::Error {
            continue;
        }
        if f.code == "vertex_cap_exceeded" {
            return Err(CodecError::limit_exceeded(&f.target, &f.message));
        }
        // Reject finite/degenerate/winding/index/UV errors strictly.
        return Err(CodecError::validation_failed(
            &f.target,
            format!("CE2 pre-write audit failed [{}]: {}", f.code, f.message),
        ));
    }

    let warnings = report
        .findings
        .iter()
        .filter(|f| f.severity == AuditSeverity::Warning)
        .map(|f| CodecWarning::new(f.code.clone(), f.target.clone(), f.message.clone()))
        .collect();

    Ok((report, warnings))
}

/// Deterministically partitions a [`GeometryIR`] exceeding `CE2_MAX_VERTICES_PER_MESH` into
/// `<= 65,535`-vertex chunks preserving submesh material indices and triangle order.
fn partition_geometry(geom: &GeometryIR) -> Result<Vec<GeometryIR>, CodecError> {
    if geom.vertex_count() <= CE2_MAX_VERTICES_PER_MESH {
        return Ok(vec![geom.clone()]);
    }
    let submeshes: Vec<SubmeshIR> = if geom.submeshes.is_empty() {
        vec![SubmeshIR {
            name: "mesh_0".to_owned(),
            material_index: 0,
            first_index: 0,
            index_count: geom.indices.len() as u32,
            zone_bit: None,
        }]
    } else {
        geom.submeshes.clone()
    };

    let mut chunks: Vec<GeometryIR> = Vec::new();
    let mut cur = GeometryIR::default();
    let mut cur_vmap: BTreeMap<u32, u32> = BTreeMap::new();

    let flush_chunk = |chunks: &mut Vec<GeometryIR>, cur: &mut GeometryIR, vmap: &mut BTreeMap<u32, u32>| {
        if !cur.indices.is_empty() {
            chunks.push(std::mem::take(cur));
            vmap.clear();
        }
    };

    let vcount = geom.positions.len();
    let has_normals = geom.normals.len() == vcount;
    let has_tangents = geom.tangents.len() == vcount;
    let has_colors = geom.colors.len() == vcount;
    let uv_count = geom.uv_channels.len().min(2);
    for (ci, ch) in geom.uv_channels.iter().enumerate() {
        if ch.len() != vcount {
            return Err(CodecError::validation_failed(
                format!("geometry.uv_channels[{ci}]"),
                format!("UV channel length {} does not match vertex count {vcount}", ch.len()),
            ));
        }
    }
    match &geom.skin {
        Some(SkinWeightsIR::Four { joints, weights })
            if joints.len() != vcount || weights.len() != vcount =>
        {
            return Err(CodecError::invalid_data(
                "geometry.skin",
                "4-influence skin buffer length does not match vertex count",
            ));
        }
        Some(SkinWeightsIR::Eight { joints, weights })
            if joints.len() != vcount || weights.len() != vcount =>
        {
            return Err(CodecError::invalid_data(
                "geometry.skin",
                "8-influence skin buffer length does not match vertex count",
            ));
        }
        _ => {}
    }

    let init_chunk = |c: &mut GeometryIR| {
        if c.uv_channels.is_empty() && uv_count > 0 {
            c.uv_channels = vec![Vec::new(); uv_count];
        }
        if c.skin.is_none() {
            c.skin = match &geom.skin {
                Some(SkinWeightsIR::Four { .. }) => {
                    Some(SkinWeightsIR::Four { joints: Vec::new(), weights: Vec::new() })
                }
                Some(SkinWeightsIR::Eight { .. }) => {
                    Some(SkinWeightsIR::Eight { joints: Vec::new(), weights: Vec::new() })
                }
                None => None,
            };
        }
    };

    init_chunk(&mut cur);

    for sub in &submeshes {
        let start = sub.first_index as usize;
        let end = start.checked_add(sub.index_count as usize).ok_or_else(|| {
            CodecError::invalid_data(
                "geometry.submeshes",
                format!("submesh '{}' index range overflow", sub.name),
            )
        })?;
        if start > end || end > geom.indices.len() || !(end - start).is_multiple_of(3) {
            return Err(CodecError::invalid_data(
                "geometry.submeshes",
                format!("submesh '{}' range {start}..{end} out of bounds", sub.name),
            ));
        }

        let mut sub_first_in_chunk = cur.indices.len() as u32;
        let mut sub_count_in_chunk = 0u32;

        for tri in geom.indices[start..end].as_chunks::<3>().0 {
            let mut needed = 0usize;
            for (idx_i, &v) in tri.iter().enumerate() {
                if !cur_vmap.contains_key(&v) && !tri[..idx_i].contains(&v) {
                    needed += 1;
                }
            }
            if cur.positions.len() + needed > CE2_MAX_VERTICES_PER_MESH {
                if sub_count_in_chunk > 0 {
                    cur.submeshes.push(SubmeshIR {
                        name: sub.name.clone(),
                        material_index: sub.material_index,
                        first_index: sub_first_in_chunk,
                        index_count: sub_count_in_chunk,
                        zone_bit: sub.zone_bit,
                    });
                }
                flush_chunk(&mut chunks, &mut cur, &mut cur_vmap);
                init_chunk(&mut cur);
                sub_first_in_chunk = 0;
                sub_count_in_chunk = 0;
            }

            for &old_v in tri {
                let new_v = match cur_vmap.get(&old_v) {
                    Some(&nv) => nv,
                    None => {
                        let nv = cur.positions.len() as u32;
                        let oi = old_v as usize;
                        if oi >= vcount {
                            return Err(CodecError::invalid_data(
                                "geometry.indices",
                                format!("vertex index {old_v} out of range for {vcount} vertices"),
                            ));
                        }
                        cur.positions.push(geom.positions[oi]);
                        if has_normals {
                            cur.normals.push(geom.normals[oi]);
                        }
                        if has_tangents {
                            cur.tangents.push(geom.tangents[oi]);
                        }
                        if has_colors {
                            cur.colors.push(geom.colors[oi]);
                        }
                        for ci in 0..uv_count {
                            cur.uv_channels[ci].push(geom.uv_channels[ci][oi]);
                        }
                        match (&geom.skin, &mut cur.skin) {
                            (
                                Some(SkinWeightsIR::Four { joints: sj, weights: sw }),
                                Some(SkinWeightsIR::Four { joints: dj, weights: dw }),
                            ) => {
                                dj.push(sj[oi]);
                                dw.push(sw[oi]);
                            }
                            (
                                Some(SkinWeightsIR::Eight { joints: sj, weights: sw }),
                                Some(SkinWeightsIR::Eight { joints: dj, weights: dw }),
                            ) => {
                                dj.push(sj[oi]);
                                dw.push(sw[oi]);
                            }
                            _ => {}
                        }
                        cur_vmap.insert(old_v, nv);
                        nv
                    }
                };
                cur.indices.push(new_v);
            }
            sub_count_in_chunk += 3;
        }

        if sub_count_in_chunk > 0 {
            cur.submeshes.push(SubmeshIR {
                name: sub.name.clone(),
                material_index: sub.material_index,
                first_index: sub_first_in_chunk,
                index_count: sub_count_in_chunk,
                zone_bit: sub.zone_bit,
            });
        }
    }

    flush_chunk(&mut chunks, &mut cur, &mut cur_vmap);
    Ok(chunks)
}

/// Encodes one [`GeometryIR`] (which must fit in `<= 65,535` vertices) into Starfield CE2 `.mesh`
/// binary bytes in CE2 `+Z` up space.
fn encode_single_mesh(
    geom: &GeometryIR,
    source_space: CoordinateSystem,
    part_index: usize,
) -> Result<EncodedCe2Mesh, CodecError> {
    let vcount = geom.positions.len();
    if vcount > CE2_MAX_VERTICES_PER_MESH {
        return Err(CodecError::limit_exceeded(
            "geometry.positions",
            format!(
                "vertex count {vcount} exceeds CE2 hard cap of {CE2_MAX_VERTICES_PER_MESH} per .mesh"
            ),
        ));
    }

    // Transform positions, normals, and tangents deterministically into CE2 +Z up space (metres).
    let ce2_positions: Vec<[f32; 3]> =
        geom.positions.iter().map(|&p| point_to_ce2(p, source_space, 1.0)).collect();
    let has_normals = geom.normals.len() == vcount && vcount > 0;
    let has_tangents = geom.tangents.len() == vcount && vcount > 0;
    let has_colors = geom.colors.len() == vcount && vcount > 0;
    let uv_channels = geom.uv_channels.len().min(2);
    for (ci, ch) in geom.uv_channels.iter().enumerate() {
        if ch.len() != vcount {
            return Err(CodecError::validation_failed(
                format!("geometry.uv_channels[{ci}]"),
                format!("UV channel length {} does not match vertex count {vcount}", ch.len()),
            ));
        }
    }
    let weights_per_vertex: u8 = match &geom.skin {
        None => 0,
        Some(SkinWeightsIR::Four { joints, weights }) => {
            if joints.len() != vcount || weights.len() != vcount {
                return Err(CodecError::invalid_data(
                    "geometry.skin",
                    "4-influence skin buffer length does not match vertex count",
                ));
            }
            4
        }
        Some(SkinWeightsIR::Eight { joints, weights }) => {
            if joints.len() != vcount || weights.len() != vcount {
                return Err(CodecError::invalid_data(
                    "geometry.skin",
                    "8-influence skin buffer length does not match vertex count",
                ));
            }
            8
        }
    };

    let (aabb_min, aabb_max, sphere_center, sphere_radius) = compute_aabb_and_sphere(&ce2_positions);
    let pos_offset = [
        canon_f32(0.5 * (aabb_min[0] + aabb_max[0])),
        canon_f32(0.5 * (aabb_min[1] + aabb_max[1])),
        canon_f32(0.5 * (aabb_min[2] + aabb_max[2])),
    ];
    let pos_half_extent = [
        canon_f32(0.5 * (aabb_max[0] - aabb_min[0])),
        canon_f32(0.5 * (aabb_max[1] - aabb_min[1])),
        canon_f32(0.5 * (aabb_max[2] - aabb_min[2])),
    ];

    let mut indices_u16: Vec<u16> = Vec::with_capacity(geom.indices.len());
    for &idx in &geom.indices {
        if idx as usize >= vcount || idx > CE2_MAX_VERTICES_PER_MESH as u32 {
            return Err(CodecError::invalid_data(
                "geometry.indices",
                format!("index {idx} out of range for vertex count {vcount}"),
            ));
        }
        indices_u16.push(idx as u16);
    }

    let submeshes: Vec<SubmeshIR> = if geom.submeshes.is_empty() && !indices_u16.is_empty() {
        vec![SubmeshIR {
            name: format!("submesh_{part_index}"),
            material_index: 0,
            first_index: 0,
            index_count: indices_u16.len() as u32,
            zone_bit: None,
        }]
    } else {
        geom.submeshes.clone()
    };
    for s in &submeshes {
        let start = s.first_index as usize;
        let end = start.checked_add(s.index_count as usize).ok_or_else(|| {
            CodecError::invalid_data(
                "geometry.submeshes",
                format!("submesh '{}' index range overflow", s.name),
            )
        })?;
        if start > end || end > indices_u16.len() {
            return Err(CodecError::invalid_data(
                "geometry.submeshes",
                format!(
                    "submesh '{}' range {start}..{end} out of bounds ({})",
                    s.name,
                    indices_u16.len()
                ),
            ));
        }
    }

    let built: BuiltMeshlets = build_meshlets(&ce2_positions, &indices_u16, &submeshes);

    let mut flags = 0u32;
    if has_normals {
        flags |= MESH_FLAG_HAS_NORMALS;
    }
    if has_tangents {
        flags |= MESH_FLAG_HAS_TANGENTS;
    }
    if has_colors {
        flags |= MESH_FLAG_HAS_COLORS;
    }
    if weights_per_vertex > 0 {
        flags |= MESH_FLAG_HAS_SKIN;
    }

    let mut w = ByteWriter::new();
    // 1. Header
    for &b in &CE2_MESH_MAGIC {
        w.u8(b);
    }
    w.u32(CE2_MESH_FORMAT_VERSION);
    w.u32(flags);
    w.u32(vcount as u32);
    w.u32(indices_u16.len() as u32);
    w.u32(submeshes.len() as u32);
    w.u32(built.meshlets.len() as u32);
    w.u32(built.vertex_indices.len() as u32);
    w.u32(built.primitive_indices.len() as u32);
    w.u8(uv_channels as u8);
    w.u8(weights_per_vertex);
    w.u16(0); // reserved alignment

    // 2. Exact AABB, bounding sphere, and position quantization transform
    for &x in &aabb_min {
        w.f32(x);
    }
    for &x in &aabb_max {
        w.f32(x);
    }
    for &x in &sphere_center {
        w.f32(x);
    }
    w.f32(sphere_radius);
    for &x in &pos_offset {
        w.f32(x);
    }
    for &x in &pos_half_extent {
        w.f32(x);
    }

    // 3. Quantized snorm16 positions
    for &p in &ce2_positions {
        let q = pack_snorm16_position(p, pos_offset, pos_half_extent);
        for c in q {
            w.u16(c as u16);
        }
    }

    // 4. Packed 10-10-10-2 normals
    if has_normals {
        for &n in &geom.normals {
            let n_ce2 = dir_to_ce2(n, source_space);
            w.u32(pack_10_10_10_2(n_ce2, 1.0));
        }
    }

    // 5. Packed 10-10-10-2 MikkTSpace tangents (with handedness sign in W)
    if has_tangents {
        for &t in &geom.tangents {
            let t_ce2 = tangent_to_ce2(t, source_space);
            w.u32(pack_10_10_10_2([t_ce2[0], t_ce2[1], t_ce2[2]], t_ce2[3]));
        }
    }

    // 6. IEEE-754 f16 UV0 / UV1 streams
    for ch in geom.uv_channels.iter().take(uv_channels) {
        for &uv in ch {
            w.u16(f32_to_f16(uv[0]));
            w.u16(f32_to_f16(uv[1]));
        }
    }

    // 7. RGBA8 vertex colors
    if has_colors {
        for &c in &geom.colors {
            for b in pack_rgba8(c) {
                w.u8(b);
            }
        }
    }

    // 8. 4/8-influence skinning weights (u16 bone index + u16 normalized weight)
    if let Some(skin) = &geom.skin {
        match skin {
            SkinWeightsIR::Four { joints, weights } => {
                for (j, wt) in joints.iter().zip(weights.iter()) {
                    let qw = quantize_weights_u16(*wt);
                    for k in 0..4 {
                        w.u16(j[k]);
                        w.u16(qw[k]);
                    }
                }
            }
            SkinWeightsIR::Eight { joints, weights } => {
                for (j, wt) in joints.iter().zip(weights.iter()) {
                    let qw = quantize_weights_u16(*wt);
                    for k in 0..8 {
                        w.u16(j[k]);
                        w.u16(qw[k]);
                    }
                }
            }
        }
    }

    // 9. u16 triangle indices
    for &idx in &indices_u16 {
        w.u16(idx);
    }

    // 10. Submesh descriptors
    for s in &submeshes {
        w.u32(s.material_index as u32);
        w.u32(s.first_index);
        w.u32(s.index_count);
        w.u8(s.zone_bit.unwrap_or(0xff));
        w.str(&s.name);
    }

    // 11. Meshlet descriptors, vertex/primitive index tables, and culling data
    for m in &built.meshlets {
        w.u32(m.submesh_index);
        w.u32(m.vertex_offset);
        w.u32(m.vertex_count);
        w.u32(m.primitive_offset);
        w.u32(m.primitive_count);
    }
    for &vi in &built.vertex_indices {
        w.u16(vi);
    }
    for &tri in &built.primitive_indices {
        w.u8(tri[0]);
        w.u8(tri[1]);
        w.u8(tri[2]);
    }
    for m in &built.meshlets {
        for &c in &m.sphere_center {
            w.f32(c);
        }
        w.f32(m.sphere_radius);
        for &a in &m.cone_axis {
            w.f32(a);
        }
        w.f32(m.cone_cutoff);
    }

    let bytes = w.into_bytes();
    let mut hasher = StableHasher::with_seed(0x4345_324D_4553_4832); // "CE2MESH2"
    hasher.write_bytes(&bytes);
    let content_hash = hasher.finish();

    Ok(EncodedCe2Mesh {
        part_index,
        bytes,
        content_hash,
        vertex_count: vcount as u32,
        triangle_count: (indices_u16.len() / 3) as u32,
        meshlet_count: built.meshlets.len() as u32,
        aabb_min,
        aabb_max,
        sphere_center,
        sphere_radius,
        submeshes,
    })
}

/// Encodes `geom` into one (or more, when `SubmeshPartitionMode::Partition` is active) Creation
/// Engine 2 `.mesh` binary files.
pub fn encode_ce2_meshes(
    geom: &GeometryIR,
    source_space: CoordinateSystem,
    partition_mode: SubmeshPartitionMode,
) -> Result<Vec<EncodedCe2Mesh>, CodecError> {
    if partition_mode == SubmeshPartitionMode::Reject && geom.vertex_count() > CE2_MAX_VERTICES_PER_MESH {
        return Err(CodecError::limit_exceeded(
            "geometry.positions",
            format!(
                "vertex count {} exceeds CE2 hard cap of {CE2_MAX_VERTICES_PER_MESH} per .mesh",
                geom.vertex_count()
            ),
        ));
    }
    let parts = match partition_mode {
        SubmeshPartitionMode::Reject => vec![geom.clone()],
        SubmeshPartitionMode::Partition => partition_geometry(geom)?,
    };
    let mut out = Vec::with_capacity(parts.len());
    for (pi, part) in parts.iter().enumerate() {
        out.push(encode_single_mesh(part, source_space, pi)?);
    }
    Ok(out)
}
