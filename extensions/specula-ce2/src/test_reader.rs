//! Strictly `#[cfg(test)]` independent binary round-trip reader for Creation Engine 2 `.nif`,
//! `.mesh`, and `.mat` outputs emitted by `specula-ce2`.
//!
//! Never compiled into non-test library builds (`specula-ce2` is publicly export-only).

#![allow(dead_code)]

use std::collections::BTreeMap;

use specula_asset_ir::{
    canon_f32, AlphaModeIR, AssetIR, CoordinateSystem, ExportArtifact, GeometryIR, JointIR,
    MaterialSlotIR, MaterialSwapRef, SkeletonIR, SkinWeightsIR, SocketIR, SubmeshIR,
};
use specula_core::bytes::ByteReader;
use specula_core::Json;

#[derive(Clone, Debug)]
pub struct ParsedMeshlet {
    pub submesh_index: u32,
    pub vertex_offset: u32,
    pub vertex_count: u32,
    pub primitive_offset: u32,
    pub primitive_count: u32,
    pub sphere_center: [f32; 3],
    pub sphere_radius: f32,
    pub cone_axis: [f32; 3],
    pub cone_cutoff: f32,
}

#[derive(Clone, Debug)]
pub struct ParsedCe2Mesh {
    pub format_version: u32,
    pub flags: u32,
    pub aabb_min_ce2: [f32; 3],
    pub aabb_max_ce2: [f32; 3],
    pub sphere_center_ce2: [f32; 3],
    pub sphere_radius_ce2: f32,
    pub geometry_specula: GeometryIR,
    pub meshlets: Vec<ParsedMeshlet>,
    pub meshlet_vertex_indices: Vec<u16>,
    pub meshlet_primitive_indices: Vec<[u8; 3]>,
}

#[derive(Clone, Debug)]
pub struct ParsedNiNode {
    pub block_index: i32,
    pub block_type: String,
    pub name: String,
    pub extra_data_refs: Vec<i32>,
    pub flags: u32,
    pub translation_ce2: [f32; 3],
    pub rotation_mat3_ce2: [[f32; 3]; 3],
    pub scale: f32,
    pub children: Vec<i32>,
}

#[derive(Clone, Debug)]
pub struct ParsedConnectPoint {
    pub parent_name: String,
    pub name: String,
    pub rotation_ce2: [f32; 4],
    pub translation_ce2: [f32; 3],
    pub scale: f32,
    pub radius_m: f32,
    pub tags: BTreeMap<String, String>,
}

#[derive(Clone, Debug)]
pub struct ParsedLodRef {
    pub mesh_path: String,
    pub mesh_hash: u64,
    pub vertex_count: u32,
    pub triangle_count: u32,
    pub meshlet_count: u32,
}

#[derive(Clone, Debug)]
pub struct ParsedBsGeometry {
    pub block_index: i32,
    pub name: String,
    pub skin_ref: i32,
    pub shader_ref: i32,
    pub submesh_index: u32,
    pub first_index: u32,
    pub index_count: u32,
    pub lods: Vec<ParsedLodRef>,
}

#[derive(Clone, Debug)]
pub struct ParsedShaderProp {
    pub block_index: i32,
    pub material_path: String,
    pub slot_index: u32,
    pub flags: u32,
    pub alpha_cutoff: f32,
}

#[derive(Clone, Debug)]
pub struct ParsedNif {
    pub nif_version: u32,
    pub user_version: u32,
    pub bs_version: u32,
    pub block_types: Vec<String>,
    pub strings: Vec<String>,
    pub nodes: BTreeMap<i32, ParsedNiNode>,
    pub connect_points: Vec<ParsedConnectPoint>,
    pub geometries: Vec<ParsedBsGeometry>,
    pub shaders: BTreeMap<i32, ParsedShaderProp>,
    pub skin_bone_refs: Vec<i32>,
    pub bone_ibms_ce2: Vec<[f32; 16]>,
    pub roots: Vec<u32>,
}

#[derive(Clone, Debug)]
pub struct ParsedCe2Mat {
    pub path: String,
    pub parent: String,
    pub name: String,
    pub base_color: [f32; 4],
    pub metallic: f32,
    pub roughness: f32,
    pub specular: f32,
    pub emissive_color: [f32; 3],
    pub emissive_strength: f32,
    pub double_sided: bool,
    pub alpha_mode: AlphaModeIR,
    pub textures: BTreeMap<String, String>,
    pub swap: Option<(String, MaterialSwapRef)>,
}

#[derive(Clone, Debug)]
pub struct ParsedCe2Bundle {
    pub nif: ParsedNif,
    pub meshes: BTreeMap<String, ParsedCe2Mesh>,
    pub materials: BTreeMap<String, ParsedCe2Mat>,
    pub reconstructed: AssetIR,
}

fn f16_to_f32(h: u16) -> f32 {
    let sign = u32::from(h & 0x8000) << 16;
    let exp = u32::from((h >> 10) & 0x1f);
    let frac = u32::from(h & 0x03ff);
    if exp == 0 {
        if frac == 0 {
            return f32::from_bits(sign);
        }
        let mut f = frac;
        let mut e = -14i32;
        while (f & 0x0400) == 0 {
            f <<= 1;
            e -= 1;
        }
        f &= 0x03ff;
        return f32::from_bits(sign | (((e + 127) as u32) << 23) | (f << 13));
    }
    if exp == 31 {
        return if frac == 0 {
            f32::from_bits(sign | 0x7f80_0000)
        } else {
            f32::from_bits(sign | 0x7fc0_0000 | (frac << 13))
        };
    }
    f32::from_bits(sign | ((exp + 112) << 23) | (frac << 13))
}

fn unpack_10_10_10_2(packed: u32) -> ([f32; 3], f32) {
    let x = ((packed & 0x3ff) as i32 - 511) as f32 / 511.0;
    let y = (((packed >> 10) & 0x3ff) as i32 - 511) as f32 / 511.0;
    let z = (((packed >> 20) & 0x3ff) as i32 - 511) as f32 / 511.0;
    let w = if (packed >> 30) == 0 { -1.0 } else { 1.0 };
    let len = (x * x + y * y + z * z).sqrt();
    let v = if len > 1e-12 { [x / len, y / len, z / len] } else { [0.0, 0.0, 1.0] };
    (v, w)
}

fn ce2_to_specula_v3(v: [f32; 3]) -> [f32; 3] {
    [canon_f32(v[0]), canon_f32(v[2]), canon_f32(-v[1])]
}

fn normalize_quat(q: [f32; 4]) -> [f32; 4] {
    let len2 = q[0] * q[0] + q[1] * q[1] + q[2] * q[2] + q[3] * q[3];
    if !len2.is_finite() || len2 <= 1e-24 {
        return [0.0, 0.0, 0.0, 1.0];
    }
    let inv = 1.0 / len2.sqrt();
    let mut out = [q[0] * inv, q[1] * inv, q[2] * inv, q[3] * inv];
    if out[3] < 0.0 {
        out = [-out[0], -out[1], -out[2], -out[3]];
    }
    [canon_f32(out[0]), canon_f32(out[1]), canon_f32(out[2]), canon_f32(out[3])]
}

fn ce2_to_specula_quat(q: [f32; 4]) -> [f32; 4] {
    let q = normalize_quat(q);
    normalize_quat([q[0], q[2], -q[1], q[3]])
}

fn mat3_to_quat(m: [[f32; 3]; 3]) -> [f32; 4] {
    let trace = m[0][0] + m[1][1] + m[2][2];
    let q = if trace > 0.0 {
        let s = (trace + 1.0).sqrt() * 2.0;
        [(m[2][1] - m[1][2]) / s, (m[0][2] - m[2][0]) / s, (m[1][0] - m[0][1]) / s, 0.25 * s]
    } else if m[0][0] > m[1][1] && m[0][0] > m[2][2] {
        let s = (1.0 + m[0][0] - m[1][1] - m[2][2]).sqrt() * 2.0;
        [0.25 * s, (m[0][1] + m[1][0]) / s, (m[0][2] + m[2][0]) / s, (m[2][1] - m[1][2]) / s]
    } else if m[1][1] > m[2][2] {
        let s = (1.0 + m[1][1] - m[0][0] - m[2][2]).sqrt() * 2.0;
        [(m[0][1] + m[1][0]) / s, 0.25 * s, (m[1][2] + m[2][1]) / s, (m[0][2] - m[2][0]) / s]
    } else {
        let s = (1.0 + m[2][2] - m[0][0] - m[1][1]).sqrt() * 2.0;
        [(m[0][2] + m[2][0]) / s, (m[1][2] + m[2][1]) / s, 0.25 * s, (m[1][0] - m[0][1]) / s]
    };
    normalize_quat(q)
}

fn mul_mat4(a: &[f32; 16], b: &[f32; 16]) -> [f32; 16] {
    let mut out = [0.0f32; 16];
    for col in 0..4 {
        for row in 0..4 {
            let mut sum = 0.0f32;
            for k in 0..4 {
                sum += a[k * 4 + row] * b[col * 4 + k];
            }
            out[col * 4 + row] = canon_f32(sum);
        }
    }
    out
}

fn ce2_to_specula_mat4(m: [f32; 16]) -> [f32; 16] {
    const C: [f32; 16] = [
        1.0, 0.0, 0.0, 0.0,
        0.0, 0.0, 1.0, 0.0,
        0.0, -1.0, 0.0, 0.0,
        0.0, 0.0, 0.0, 1.0,
    ];
    const CT: [f32; 16] = [
        1.0, 0.0, 0.0, 0.0,
        0.0, 0.0, -1.0, 0.0,
        0.0, 1.0, 0.0, 0.0,
        0.0, 0.0, 0.0, 1.0,
    ];
    mul_mat4(&mul_mat4(&CT, &m), &C)
}

/// Parses an emitted binary CE2 `.mesh` buffer back into canonical Specula geometry + meshlets.
pub fn parse_ce2_mesh(bytes: &[u8]) -> Result<ParsedCe2Mesh, String> {
    let mut r = ByteReader::new(bytes);
    let magic = r.raw("magic", 4).map_err(|e| e.to_string())?;
    if magic != b"CE2M" {
        return Err(format!("bad CE2M magic: {magic:?}"));
    }
    let format_version = r.u32("version").map_err(|e| e.to_string())?;
    if format_version != 2 {
        return Err(format!("unsupported CE2M version {format_version}"));
    }
    let flags = r.u32("flags").map_err(|e| e.to_string())?;
    let vcount = r.u32("vcount").map_err(|e| e.to_string())? as usize;
    let icount = r.u32("icount").map_err(|e| e.to_string())? as usize;
    let scount = r.u32("scount").map_err(|e| e.to_string())? as usize;
    let mcount = r.u32("mcount").map_err(|e| e.to_string())? as usize;
    let mvcount = r.u32("mvcount").map_err(|e| e.to_string())? as usize;
    let mpcount = r.u32("mpcount").map_err(|e| e.to_string())? as usize;
    let uv_channels = r.u8("uv_channels").map_err(|e| e.to_string())? as usize;
    let weights_per_vertex = r.u8("weights_per_vertex").map_err(|e| e.to_string())?;
    let _reserved = r.u16("reserved").map_err(|e| e.to_string())?;

    let read_v3 = |r: &mut ByteReader<'_>, f: &str| -> Result<[f32; 3], String> {
        Ok([
            r.f32(f).map_err(|e| e.to_string())?,
            r.f32(f).map_err(|e| e.to_string())?,
            r.f32(f).map_err(|e| e.to_string())?,
        ])
    };
    let aabb_min_ce2 = read_v3(&mut r, "aabb_min")?;
    let aabb_max_ce2 = read_v3(&mut r, "aabb_max")?;
    let sphere_center_ce2 = read_v3(&mut r, "sphere_center")?;
    let sphere_radius_ce2 = r.f32("sphere_radius").map_err(|e| e.to_string())?;
    let pos_offset = read_v3(&mut r, "pos_offset")?;
    let pos_half_extent = read_v3(&mut r, "pos_half_extent")?;

    let mut positions = Vec::with_capacity(vcount.min(r.remaining() / 6));
    for _ in 0..vcount {
        let qx = r.u16("px").map_err(|e| e.to_string())? as i16;
        let qy = r.u16("py").map_err(|e| e.to_string())? as i16;
        let qz = r.u16("pz").map_err(|e| e.to_string())? as i16;
        let ce2 = [
            pos_offset[0] + (f32::from(qx) / 32767.0) * pos_half_extent[0],
            pos_offset[1] + (f32::from(qy) / 32767.0) * pos_half_extent[1],
            pos_offset[2] + (f32::from(qz) / 32767.0) * pos_half_extent[2],
        ];
        positions.push(ce2_to_specula_v3(ce2));
    }

    let mut normals = Vec::new();
    if (flags & 1) != 0 {
        normals.reserve(vcount.min(r.remaining() / 4));
        for _ in 0..vcount {
            let p = r.u32("normal").map_err(|e| e.to_string())?;
            let (n_ce2, _) = unpack_10_10_10_2(p);
            normals.push(ce2_to_specula_v3(n_ce2));
        }
    }

    let mut tangents = Vec::new();
    if (flags & 2) != 0 {
        tangents.reserve(vcount.min(r.remaining() / 4));
        for _ in 0..vcount {
            let p = r.u32("tangent").map_err(|e| e.to_string())?;
            let (t_ce2, w) = unpack_10_10_10_2(p);
            let ts = ce2_to_specula_v3(t_ce2);
            tangents.push([ts[0], ts[1], ts[2], w]);
        }
    }

    let min_uv_ch_bytes = vcount.saturating_mul(4).max(1);
    let mut uvs = Vec::with_capacity(uv_channels.min(r.remaining() / min_uv_ch_bytes));
    for _ in 0..uv_channels {
        let mut ch = Vec::with_capacity(vcount.min(r.remaining() / 4));
        for _ in 0..vcount {
            let u = f16_to_f32(r.u16("u").map_err(|e| e.to_string())?);
            let v = f16_to_f32(r.u16("v").map_err(|e| e.to_string())?);
            ch.push([u, v]);
        }
        uvs.push(ch);
    }

    let mut colors = Vec::new();
    if (flags & 4) != 0 {
        colors.reserve(vcount.min(r.remaining() / 4));
        for _ in 0..vcount {
            let cr = r.u8("r").map_err(|e| e.to_string())? as f32 / 255.0;
            let cg = r.u8("g").map_err(|e| e.to_string())? as f32 / 255.0;
            let cb = r.u8("b").map_err(|e| e.to_string())? as f32 / 255.0;
            let ca = r.u8("a").map_err(|e| e.to_string())? as f32 / 255.0;
            colors.push([cr, cg, cb, ca]);
        }
    }

    let skin = match weights_per_vertex {
        0 => None,
        4 => {
            let cap = vcount.min(r.remaining() / 16);
            let mut joints = Vec::with_capacity(cap);
            let mut weights = Vec::with_capacity(cap);
            for _ in 0..vcount {
                let mut j = [0u16; 4];
                let mut w = [0.0f32; 4];
                for k in 0..4 {
                    j[k] = r.u16("j4").map_err(|e| e.to_string())?;
                    w[k] = f32::from(r.u16("w4").map_err(|e| e.to_string())?) / 65_535.0;
                }
                joints.push(j);
                weights.push(w);
            }
            Some(SkinWeightsIR::Four { joints, weights })
        }
        8 => {
            let cap = vcount.min(r.remaining() / 32);
            let mut joints = Vec::with_capacity(cap);
            let mut weights = Vec::with_capacity(cap);
            for _ in 0..vcount {
                let mut j = [0u16; 8];
                let mut w = [0.0f32; 8];
                for k in 0..8 {
                    j[k] = r.u16("j8").map_err(|e| e.to_string())?;
                    w[k] = f32::from(r.u16("w8").map_err(|e| e.to_string())?) / 65_535.0;
                }
                joints.push(j);
                weights.push(w);
            }
            Some(SkinWeightsIR::Eight { joints, weights })
        }
        other => return Err(format!("invalid weights_per_vertex {other}")),
    };

    let mut indices = Vec::with_capacity(icount.min(r.remaining() / 2));
    for _ in 0..icount {
        indices.push(u32::from(r.u16("index").map_err(|e| e.to_string())?));
    }

    let mut submeshes = Vec::with_capacity(scount.min(r.remaining() / 17));
    for _ in 0..scount {
        let material_index = r.u32("mat_idx").map_err(|e| e.to_string())? as usize;
        let first_index = r.u32("first_idx").map_err(|e| e.to_string())?;
        let index_count = r.u32("idx_cnt").map_err(|e| e.to_string())?;
        let zb = r.u8("zone_bit").map_err(|e| e.to_string())?;
        let name = r.str("submesh_name", 1024).map_err(|e| e.to_string())?;
        submeshes.push(SubmeshIR {
            name,
            material_index,
            first_index,
            index_count,
            zone_bit: if zb == 0xff { None } else { Some(zb) },
        });
    }

    let mut meshlet_hdrs = Vec::with_capacity(mcount.min(r.remaining() / 20));
    for _ in 0..mcount {
        meshlet_hdrs.push((
            r.u32("m_sub").map_err(|e| e.to_string())?,
            r.u32("m_voff").map_err(|e| e.to_string())?,
            r.u32("m_vcnt").map_err(|e| e.to_string())?,
            r.u32("m_poff").map_err(|e| e.to_string())?,
            r.u32("m_pcnt").map_err(|e| e.to_string())?,
        ));
    }
    let mut meshlet_vertex_indices = Vec::with_capacity(mvcount.min(r.remaining() / 2));
    for _ in 0..mvcount {
        meshlet_vertex_indices.push(r.u16("mv").map_err(|e| e.to_string())?);
    }
    let mut meshlet_primitive_indices = Vec::with_capacity(mpcount.min(r.remaining() / 3));
    for _ in 0..mpcount {
        meshlet_primitive_indices.push([
            r.u8("mp0").map_err(|e| e.to_string())?,
            r.u8("mp1").map_err(|e| e.to_string())?,
            r.u8("mp2").map_err(|e| e.to_string())?,
        ]);
    }
    let mut meshlets = Vec::with_capacity(meshlet_hdrs.len().min(r.remaining() / 32));
    for (submesh_index, vertex_offset, vertex_count, primitive_offset, primitive_count) in meshlet_hdrs {
        let sphere_center = read_v3(&mut r, "m_center")?;
        let sphere_radius = r.f32("m_radius").map_err(|e| e.to_string())?;
        let cone_axis = read_v3(&mut r, "m_axis")?;
        let cone_cutoff = r.f32("m_cutoff").map_err(|e| e.to_string())?;
        meshlets.push(ParsedMeshlet {
            submesh_index,
            vertex_offset,
            vertex_count,
            primitive_offset,
            primitive_count,
            sphere_center,
            sphere_radius,
            cone_axis,
            cone_cutoff,
        });
    }
    r.finish().map_err(|e| e.to_string())?;

    Ok(ParsedCe2Mesh {
        format_version,
        flags,
        aabb_min_ce2,
        aabb_max_ce2,
        sphere_center_ce2,
        sphere_radius_ce2,
        geometry_specula: GeometryIR {
            positions,
            normals,
            tangents,
            bitangents: Vec::new(),
            uv_channels: uvs,
            colors,
            skin,
            indices,
            submeshes,
        },
        meshlets,
        meshlet_vertex_indices,
        meshlet_primitive_indices,
    })
}

fn read_short_str(r: &mut ByteReader<'_>, field: &str) -> Result<String, String> {
    let n = r.u8(field).map_err(|e| e.to_string())? as usize;
    let b = r.raw(field, n).map_err(|e| e.to_string())?;
    std::str::from_utf8(b).map(str::to_owned).map_err(|e| e.to_string())
}

fn lookup_str(strings: &[String], idx: i32) -> Result<String, String> {
    if idx < 0 {
        return Ok(String::new());
    }
    strings
        .get(idx as usize)
        .cloned()
        .ok_or_else(|| format!("string index {idx} out of range ({})", strings.len()))
}

/// Parses an emitted Bethesda `.nif` binary container (`BSVersion 172` Starfield or sibling).
pub fn parse_nif(bytes: &[u8]) -> Result<ParsedNif, String> {
    let mut r = ByteReader::new(bytes);
    let banner = "Gamebryo File Format, Version 20.2.0.7\n";
    let hdr_bytes = r.raw("header_string", banner.len()).map_err(|e| e.to_string())?;
    if hdr_bytes != banner.as_bytes() {
        return Err("invalid NIF header banner".to_owned());
    }
    let nif_version = r.u32("nif_version").map_err(|e| e.to_string())?;
    let endian = r.u8("endian").map_err(|e| e.to_string())?;
    if endian != 1 {
        return Err(format!("expected little-endian NIF (1), got {endian}"));
    }
    let user_version = r.u32("user_version").map_err(|e| e.to_string())?;
    let num_blocks = r.u32("num_blocks").map_err(|e| e.to_string())? as usize;
    let bs_version = r.u32("bs_version").map_err(|e| e.to_string())?;
    let _author = read_short_str(&mut r, "author")?;
    let _process = read_short_str(&mut r, "process_script")?;
    let _export = read_short_str(&mut r, "export_script")?;

    let num_block_types = r.u16("num_block_types").map_err(|e| e.to_string())? as usize;
    let mut block_types = Vec::with_capacity(num_block_types.min(r.remaining() / 4));
    for _ in 0..num_block_types {
        block_types.push(r.str("block_type", 256).map_err(|e| e.to_string())?);
    }
    let mut block_type_indices = Vec::with_capacity(num_blocks.min(r.remaining() / 2));
    for _ in 0..num_blocks {
        block_type_indices.push(r.u16("block_type_index").map_err(|e| e.to_string())? as usize);
    }
    let mut block_sizes = Vec::with_capacity(num_blocks.min(r.remaining() / 4));
    for _ in 0..num_blocks {
        block_sizes.push(r.u32("block_size").map_err(|e| e.to_string())? as usize);
    }

    let num_strings = r.u32("num_strings").map_err(|e| e.to_string())? as usize;
    let _max_str = r.u32("max_string_length").map_err(|e| e.to_string())?;
    let mut strings = Vec::with_capacity(num_strings.min(r.remaining() / 4));
    for _ in 0..num_strings {
        strings.push(r.str("string_entry", 4096).map_err(|e| e.to_string())?);
    }
    let num_groups = r.u32("num_groups").map_err(|e| e.to_string())?;
    if num_groups != 0 {
        return Err(format!("unexpected NIF group count {num_groups}"));
    }

    let mut nodes = BTreeMap::new();
    let mut connect_points = Vec::new();
    let mut geometries = Vec::new();
    let mut shaders = BTreeMap::new();
    let mut skin_bone_refs = Vec::new();
    let mut bone_ibms_ce2 = Vec::new();

    for bi in 0..num_blocks {
        let bt = block_types
            .get(block_type_indices[bi])
            .ok_or_else(|| format!("block {bi} type index out of range"))?
            .as_str();
        let payload = r.raw("block_payload", block_sizes[bi]).map_err(|e| e.to_string())?;
        let mut br = ByteReader::new(payload);

        match bt {
            "BSFadeNode" | "NiNode" => {
                let name = lookup_str(&strings, br.i32("name").map_err(|e| e.to_string())?)?;
                let ec = br.u32("extra_cnt").map_err(|e| e.to_string())? as usize;
                let mut extra_data_refs = Vec::with_capacity(ec.min(br.remaining() / 4));
                for _ in 0..ec {
                    extra_data_refs.push(br.i32("extra_ref").map_err(|e| e.to_string())?);
                }
                let flags = br.u32("flags").map_err(|e| e.to_string())?;
                let translation_ce2 = [
                    br.f32("tx").map_err(|e| e.to_string())?,
                    br.f32("ty").map_err(|e| e.to_string())?,
                    br.f32("tz").map_err(|e| e.to_string())?,
                ];
                let mut rotation_mat3_ce2 = [[0.0f32; 3]; 3];
                for row in &mut rotation_mat3_ce2 {
                    for c in row {
                        *c = br.f32("rot").map_err(|e| e.to_string())?;
                    }
                }
                let scale = br.f32("scale").map_err(|e| e.to_string())?;
                let cc = br.u32("child_cnt").map_err(|e| e.to_string())? as usize;
                let mut children = Vec::with_capacity(cc.min(br.remaining() / 4));
                for _ in 0..cc {
                    children.push(br.i32("child").map_err(|e| e.to_string())?);
                }
                br.finish().map_err(|e| e.to_string())?;
                nodes.insert(
                    bi as i32,
                    ParsedNiNode {
                        block_index: bi as i32,
                        block_type: bt.to_owned(),
                        name,
                        extra_data_refs,
                        flags,
                        translation_ce2,
                        rotation_mat3_ce2,
                        scale,
                        children,
                    },
                );
            }
            "BSConnectPoint::Parents" => {
                let _extra_name = lookup_str(&strings, br.i32("name").map_err(|e| e.to_string())?)?;
                let count = br.u32("cp_count").map_err(|e| e.to_string())? as usize;
                for _ in 0..count {
                    let parent_name = br.str("cp_parent", 1024).map_err(|e| e.to_string())?;
                    let name = br.str("cp_name", 1024).map_err(|e| e.to_string())?;
                    let rotation_ce2 = [
                        br.f32("qx").map_err(|e| e.to_string())?,
                        br.f32("qy").map_err(|e| e.to_string())?,
                        br.f32("qz").map_err(|e| e.to_string())?,
                        br.f32("qw").map_err(|e| e.to_string())?,
                    ];
                    let translation_ce2 = [
                        br.f32("tx").map_err(|e| e.to_string())?,
                        br.f32("ty").map_err(|e| e.to_string())?,
                        br.f32("tz").map_err(|e| e.to_string())?,
                    ];
                    let scale = br.f32("scale").map_err(|e| e.to_string())?;
                    let radius_m = br.f32("radius").map_err(|e| e.to_string())?;
                    let tcnt = br.u32("tag_cnt").map_err(|e| e.to_string())? as usize;
                    let mut tags = BTreeMap::new();
                    for _ in 0..tcnt {
                        let k = br.str("tk", 512).map_err(|e| e.to_string())?;
                        let v = br.str("tv", 512).map_err(|e| e.to_string())?;
                        tags.insert(k, v);
                    }
                    connect_points.push(ParsedConnectPoint {
                        parent_name,
                        name,
                        rotation_ce2,
                        translation_ce2,
                        scale,
                        radius_m,
                        tags,
                    });
                }
                br.finish().map_err(|e| e.to_string())?;
            }
            "BSGeometry" => {
                let name = lookup_str(&strings, br.i32("name").map_err(|e| e.to_string())?)?;
                let ec = br.u32("ec").map_err(|e| e.to_string())? as usize;
                for _ in 0..ec {
                    let _ = br.i32("er").map_err(|e| e.to_string())?;
                }
                let _flags = br.u32("flags").map_err(|e| e.to_string())?;
                for _ in 0..(3 + 9 + 1 + 4) {
                    let _ = br.f32("xform_or_sphere").map_err(|e| e.to_string())?;
                }
                let skin_ref = br.i32("skin_ref").map_err(|e| e.to_string())?;
                let shader_ref = br.i32("shader_ref").map_err(|e| e.to_string())?;
                let _alpha_ref = br.i32("alpha_ref").map_err(|e| e.to_string())?;
                let submesh_index = br.u32("submesh_index").map_err(|e| e.to_string())?;
                let first_index = br.u32("first_index").map_err(|e| e.to_string())?;
                let index_count = br.u32("index_count").map_err(|e| e.to_string())?;
                let lod_cnt = br.u32("lod_cnt").map_err(|e| e.to_string())? as usize;
                let mut lods = Vec::with_capacity(lod_cnt.min(br.remaining() / 28));
                for _ in 0..lod_cnt {
                    let _ext_flags = br.u32("ext_flags").map_err(|e| e.to_string())?;
                    let path_idx = br.i32("mesh_path_idx").map_err(|e| e.to_string())?;
                    let mesh_path = lookup_str(&strings, path_idx)?;
                    let mesh_hash = br.u64("mesh_hash").map_err(|e| e.to_string())?;
                    let vertex_count = br.u32("vc").map_err(|e| e.to_string())?;
                    let triangle_count = br.u32("tc").map_err(|e| e.to_string())?;
                    let meshlet_count = br.u32("mc").map_err(|e| e.to_string())?;
                    lods.push(ParsedLodRef {
                        mesh_path,
                        mesh_hash,
                        vertex_count,
                        triangle_count,
                        meshlet_count,
                    });
                }
                br.finish().map_err(|e| e.to_string())?;
                geometries.push(ParsedBsGeometry {
                    block_index: bi as i32,
                    name,
                    skin_ref,
                    shader_ref,
                    submesh_index,
                    first_index,
                    index_count,
                    lods,
                });
            }
            "SkinAttach" => {
                let _bd_ref = br.i32("bd_ref").map_err(|e| e.to_string())?;
                let n = br.u32("bone_cnt").map_err(|e| e.to_string())? as usize;
                if skin_bone_refs.is_empty() {
                    for _ in 0..n {
                        skin_bone_refs.push(br.i32("bref").map_err(|e| e.to_string())?);
                    }
                }
            }
            "BSSkin::BoneData" => {
                let n = br.u32("bone_cnt").map_err(|e| e.to_string())? as usize;
                if bone_ibms_ce2.is_empty() {
                    for _ in 0..n {
                        for _ in 0..(4 + 9 + 3 + 1) {
                            let _ = br.f32("bone_header").map_err(|e| e.to_string())?;
                        }
                        let mut m = [0.0f32; 16];
                        for x in &mut m {
                            *x = br.f32("ibm").map_err(|e| e.to_string())?;
                        }
                        bone_ibms_ce2.push(m);
                    }
                }
            }
            "BSLightingShaderProperty" if bs_version >= 172 => {
                let material_path = lookup_str(&strings, br.i32("mat_path").map_err(|e| e.to_string())?)?;
                let _hash = br.u64("mat_hash").map_err(|e| e.to_string())?;
                let slot_index = br.u32("slot_index").map_err(|e| e.to_string())?;
                let flags = br.u32("flags").map_err(|e| e.to_string())?;
                let alpha_cutoff = br.f32("alpha_cutoff").map_err(|e| e.to_string())?;
                br.finish().map_err(|e| e.to_string())?;
                shaders.insert(
                    bi as i32,
                    ParsedShaderProp { block_index: bi as i32, material_path, slot_index, flags, alpha_cutoff },
                );
            }
            _ => {}
        }
    }

    let num_roots = r.u32("num_roots").map_err(|e| e.to_string())? as usize;
    let mut roots = Vec::with_capacity(num_roots.min(r.remaining() / 4));
    for _ in 0..num_roots {
        roots.push(r.u32("root").map_err(|e| e.to_string())?);
    }
    r.finish().map_err(|e| e.to_string())?;

    Ok(ParsedNif {
        nif_version,
        user_version,
        bs_version,
        block_types,
        strings,
        nodes,
        connect_points,
        geometries,
        shaders,
        skin_bone_refs,
        bone_ibms_ce2,
        roots,
    })
}

/// Parses one layered Starfield `.mat` JSON file.
pub fn parse_ce2_mat(path: &str, bytes: &[u8]) -> Result<ParsedCe2Mat, String> {
    let text = std::str::from_utf8(bytes).map_err(|e| e.to_string())?;
    let root = Json::parse(text).map_err(|e| e.to_string())?;
    let obj = root
        .get("Objects")
        .and_then(Json::as_array)
        .and_then(|a| a.first())
        .ok_or_else(|| format!("{path}: missing Objects[0]"))?;
    let parent = obj.get("Parent").and_then(Json::as_str).unwrap_or("").to_owned();
    let name = obj.get("Name").and_then(Json::as_str).unwrap_or("").to_owned();
    let comps = obj
        .get("Components")
        .and_then(Json::as_array)
        .ok_or_else(|| format!("{path}: missing Components"))?;

    let mut base_color = [1.0f32; 4];
    let mut metallic = 0.0f32;
    let mut roughness = 0.5f32;
    let mut specular = 0.5f32;
    let mut emissive_color = [0.0f32; 3];
    let mut emissive_strength = 0.0f32;
    let mut double_sided = false;
    let mut alpha_mode = AlphaModeIR::Opaque;
    let mut textures = BTreeMap::new();
    let mut swap = None;

    for c in comps {
        let ty = c.get("Type").and_then(Json::as_str).unwrap_or("");
        let Some(data) = c.get("Data") else { continue };
        match ty {
            "BSMaterial::ShaderModelComponent" => {
                double_sided = data.get("DoubleSided").and_then(Json::as_bool).unwrap_or(false);
                let mode = data.get("AlphaMode").and_then(Json::as_str).unwrap_or("Opaque");
                let cutoff = data.get("AlphaTestThreshold").and_then(Json::as_f64).unwrap_or(0.0) as f32;
                alpha_mode = match mode {
                    "Mask" => AlphaModeIR::Mask { cutoff },
                    "Blend" => AlphaModeIR::Blend,
                    _ => AlphaModeIR::Opaque,
                };
            }
            "BSMaterial::Color" => {
                base_color = [
                    data.get("r").and_then(Json::as_f64).unwrap_or(1.0) as f32,
                    data.get("g").and_then(Json::as_f64).unwrap_or(1.0) as f32,
                    data.get("b").and_then(Json::as_f64).unwrap_or(1.0) as f32,
                    data.get("a").and_then(Json::as_f64).unwrap_or(1.0) as f32,
                ];
            }
            "BSMaterial::MaterialParamFloat" => {
                roughness = data.get("Roughness").and_then(Json::as_f64).unwrap_or(0.5) as f32;
                metallic = data.get("Metallic").and_then(Json::as_f64).unwrap_or(0.0) as f32;
                specular = data.get("Specular").and_then(Json::as_f64).unwrap_or(0.5) as f32;
            }
            "BSMaterial::EmissiveSettingsComponent" => {
                emissive_strength = data.get("EmissiveScale").and_then(Json::as_f64).unwrap_or(0.0) as f32;
                if let Some(tint) = data.get("EmissiveTint") {
                    emissive_color = [
                        tint.get("r").and_then(Json::as_f64).unwrap_or(0.0) as f32,
                        tint.get("g").and_then(Json::as_f64).unwrap_or(0.0) as f32,
                        tint.get("b").and_then(Json::as_f64).unwrap_or(0.0) as f32,
                    ];
                }
            }
            "BSMaterial::TextureFile" => {
                if let (Some(slot), Some(file)) = (
                    data.get("Slot").and_then(Json::as_str),
                    data.get("FileName").and_then(Json::as_str),
                ) {
                    textures.insert(slot.to_owned(), file.to_owned());
                }
            }
            "BSMaterial::MaterialSwapComponent" => {
                if let (Some(sk), Some(tm)) = (
                    data.get("SwapKey").and_then(Json::as_str),
                    data.get("TargetMaterial").and_then(Json::as_str),
                ) {
                    let label = data.get("Label").and_then(Json::as_str).map(str::to_owned);
                    let mut tags = BTreeMap::new();
                    if let Some(pairs) = data.get("Tags").and_then(Json::as_object) {
                        for (k, v) in pairs {
                            if let Some(sv) = v.as_str() {
                                tags.insert(k.clone(), sv.to_owned());
                            }
                        }
                    }
                    swap = Some((
                        sk.to_owned(),
                        MaterialSwapRef { target_material: tm.to_owned(), label, tags },
                    ));
                }
            }
            _ => {}
        }
    }

    Ok(ParsedCe2Mat {
        path: path.to_owned(),
        parent,
        name,
        base_color,
        metallic,
        roughness,
        specular,
        emissive_color,
        emissive_strength,
        double_sided,
        alpha_mode,
        textures,
        swap,
    })
}

/// Parses an entire [`ExportArtifact`] emitted by `StarfieldExporter` back into a
/// [`ParsedCe2Bundle`] containing the reconstructed canonical `AssetIR'`.
pub fn parse_ce2_artifact(artifact: &ExportArtifact) -> Result<ParsedCe2Bundle, String> {
    let nif = parse_nif(&artifact.primary_bytes)?;
    let mut meshes = BTreeMap::new();
    let mut materials = BTreeMap::new();

    for (path, bytes) in &artifact.sidecars {
        if path.ends_with(".mesh") {
            meshes.insert(path.clone(), parse_ce2_mesh(bytes)?);
        } else if path.ends_with(".mat") {
            materials.insert(path.clone(), parse_ce2_mat(path, bytes)?);
        }
    }

    let root_name = nif.nodes.get(&0).map(|n| n.name.clone()).unwrap_or_default();
    let mut ir = AssetIR::new(root_name.clone());
    ir.coordinate_system = CoordinateSystem::RightHandedYUpMeters;

    // Reconstruct primary geometry from LOD0 `.mesh` referenced by first BSGeometry.
    if let Some(first_geom) = nif.geometries.first() {
        if let Some(lod0) = first_geom.lods.first() {
            if let Some(parsed_mesh) = meshes.get(&lod0.mesh_path) {
                ir.geometry = parsed_mesh.geometry_specula.clone();
            }
        }
    }

    // Reconstruct skeleton from SkinAttach bone NiNodes + BSSkin::BoneData IBMs.
    let mut parent_of_block: BTreeMap<i32, i32> = BTreeMap::new();
    for (&parent_idx, node) in &nif.nodes {
        for &child in &node.children {
            parent_of_block.insert(child, parent_idx);
        }
    }
    let mut bone_block_to_joint: BTreeMap<i32, u16> = BTreeMap::new();
    if !nif.skin_bone_refs.is_empty() {
        let mut joints = Vec::with_capacity(nif.skin_bone_refs.len());
        for (ji, &bref) in nif.skin_bone_refs.iter().enumerate() {
            let node = nif
                .nodes
                .get(&bref)
                .ok_or_else(|| format!("missing bone NiNode block {bref}"))?;
            let parent_joint = parent_of_block
                .get(&bref)
                .and_then(|pb| bone_block_to_joint.get(pb).copied());
            let ibm = nif
                .bone_ibms_ce2
                .get(ji)
                .copied()
                .map(ce2_to_specula_mat4)
                .unwrap_or([
                    1.0, 0.0, 0.0, 0.0, 0.0, 1.0, 0.0, 0.0, 0.0, 0.0, 1.0, 0.0, 0.0, 0.0, 0.0, 1.0,
                ]);
            joints.push(JointIR {
                name: node.name.clone(),
                parent: parent_joint,
                bind_translation: ce2_to_specula_v3(node.translation_ce2),
                bind_rotation: ce2_to_specula_quat(mat3_to_quat(node.rotation_mat3_ce2)),
                bind_scale: [node.scale, node.scale, node.scale],
                inverse_bind_matrix: ibm,
                tail_hint: None,
            });
            bone_block_to_joint.insert(bref, ji as u16);
        }
        ir.skeleton = Some(SkeletonIR { joints });
    }

    // Reconstruct sockets from socket NiNodes cross-checked with BSConnectPoint::Parents.
    let mut cpa_by_name: BTreeMap<&str, &ParsedConnectPoint> = BTreeMap::new();
    for cp in &nif.connect_points {
        cpa_by_name.insert(cp.name.as_str(), cp);
    }
    for (&bidx, node) in &nif.nodes {
        if bidx == 0 || bone_block_to_joint.contains_key(&bidx) {
            continue;
        }
        let cp = cpa_by_name.get(node.name.as_str()).copied();
        let parent_block = parent_of_block.get(&bidx).copied().unwrap_or(0);
        let parent_joint = if parent_block == 0 {
            None
        } else {
            nif.nodes.get(&parent_block).map(|p| p.name.clone())
        };
        ir.sockets.push(SocketIR {
            name: node.name.clone(),
            parent_joint,
            position: ce2_to_specula_v3(node.translation_ce2),
            rotation: ce2_to_specula_quat(mat3_to_quat(node.rotation_mat3_ce2)),
            scale: [node.scale, node.scale, node.scale],
            radius_m: cp.map_or(0.0, |c| c.radius_m),
            sweep_envelope: None,
            tags: cp.map(|c| c.tags.clone()).unwrap_or_default(),
        });
    }

    // Reconstruct materials + attached faction swaps from parsed `.mat` sidecars.
    let mut base_by_path: BTreeMap<String, MaterialSlotIR> = BTreeMap::new();
    for (path, mat) in &materials {
        if mat.swap.is_none() {
            base_by_path.insert(
                path.clone(),
                MaterialSlotIR {
                    name: mat.name.clone(),
                    base_color_factor: mat.base_color,
                    metallic_factor: mat.metallic,
                    roughness_factor: mat.roughness,
                    emissive_factor: mat.emissive_color,
                    emissive_strength: mat.emissive_strength,
                    specular_factor: mat.specular,
                    alpha_mode: mat.alpha_mode,
                    double_sided: mat.double_sided,
                    ..MaterialSlotIR::default()
                },
            );
        }
    }
    for mat in materials.values() {
        if let Some((swap_key, swap_ref)) = &mat.swap {
            if let Some(base_slot) = base_by_path.get_mut(&mat.parent) {
                base_slot.material_swaps.insert(swap_key.clone(), swap_ref.clone());
            }
        }
    }
    ir.materials = base_by_path.into_values().collect();
    ir.canonicalize();

    Ok(ParsedCe2Bundle { nif, meshes, materials, reconstructed: ir })
}
