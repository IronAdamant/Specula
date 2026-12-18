//! Direct glTF 2.0 (`.glb` / `.gltf` + sidecar `.bin`) → `AssetIR` importer.

use std::collections::{BTreeMap, BTreeSet};

use specula_asset_ir::codec::{CodecError, CodecWarning, ImportOptions, ImportOutcome};
use specula_asset_ir::ir::{
    AlphaModeIR, AssetIR, ColliderIR, CoordinateSystem, GeometryIR, JointIR, MaterialSlotIR,
    MaterialSwapRef, MetaValue, SkeletonIR, SkinWeightsIR, SocketIR, SubmeshIR, SweepEnvelope,
    TextureColorSpace, TextureIR, TextureSemantic, ASSET_IR_VERSION,
};
use specula_asset_ir::provenance::ProvenanceTableIR;
use specula_core::{base64, png, Json};

use crate::doc::{CHUNK_BIN, CHUNK_JSON, GLB_MAGIC};

fn parse_container(
    primary_bytes: &[u8],
    sidecars: &BTreeMap<String, Vec<u8>>,
) -> Result<(Json, Vec<Vec<u8>>), CodecError> {
    if primary_bytes.len() >= 12
        && u32::from_le_bytes([primary_bytes[0], primary_bytes[1], primary_bytes[2], primary_bytes[3]]) == GLB_MAGIC
    {
        let version = u32::from_le_bytes([primary_bytes[4], primary_bytes[5], primary_bytes[6], primary_bytes[7]]);
        if version != 2 {
            return Err(CodecError::invalid_data("glb.version", format!("unsupported GLB version {version}")));
        }
        let mut off = 12usize;
        let mut json_bytes: Option<&[u8]> = None;
        let mut bin_bytes: Vec<u8> = Vec::new();
        while off + 8 <= primary_bytes.len() {
            let clen = u32::from_le_bytes([
                primary_bytes[off],
                primary_bytes[off + 1],
                primary_bytes[off + 2],
                primary_bytes[off + 3],
            ]) as usize;
            let ctype = u32::from_le_bytes([
                primary_bytes[off + 4],
                primary_bytes[off + 5],
                primary_bytes[off + 6],
                primary_bytes[off + 7],
            ]);
            off += 8;
            let end = off
                .checked_add(clen)
                .ok_or_else(|| CodecError::invalid_data("glb", "GLB chunk length overflow"))?;
            if end > primary_bytes.len() {
                return Err(CodecError::invalid_data("glb", "truncated GLB chunk"));
            }
            if ctype == CHUNK_JSON && json_bytes.is_none() {
                json_bytes = Some(&primary_bytes[off..end]);
            } else if ctype == CHUNK_BIN && bin_bytes.is_empty() {
                bin_bytes = primary_bytes[off..end].to_vec();
            }
            off = end;
        }
        let jb = json_bytes.ok_or_else(|| CodecError::invalid_data("glb", "missing JSON chunk"))?;
        let text = std::str::from_utf8(jb)
            .map_err(|e| CodecError::invalid_data("glb.json", format!("invalid UTF-8: {e}")))?;
        let root = Json::parse(text)
            .map_err(|e| CodecError::invalid_data("glb.json", format!("JSON parse error: {e}")))?;
        return Ok((root, vec![bin_bytes]));
    }

    let text = std::str::from_utf8(primary_bytes)
        .map_err(|e| CodecError::invalid_data("gltf", format!("invalid UTF-8: {e}")))?;
    let root = Json::parse(text)
        .map_err(|e| CodecError::invalid_data("gltf", format!("JSON parse error: {e}")))?;
    let mut buffers = Vec::new();
    if let Some(arr) = root.get("buffers").and_then(Json::as_array) {
        for (bi, b) in arr.iter().enumerate() {
            let uri = b.get("uri").and_then(Json::as_str).unwrap_or("");
            if let Some(rest) = uri.strip_prefix("data:") {
                let (_, b64) = rest
                    .split_once(";base64,")
                    .ok_or_else(|| CodecError::invalid_data(format!("buffers[{bi}].uri"), "unsupported data URI"))?;
                let bytes = base64::decode(b64)
                    .map_err(|e| CodecError::invalid_data(format!("buffers[{bi}].uri"), e.to_string()))?;
                buffers.push(bytes);
            } else if let Some(bytes) = sidecars.get(uri) {
                buffers.push(bytes.clone());
            } else {
                return Err(CodecError::new(
                    specula_asset_ir::codec::CodecErrorCode::MissingSidecar,
                    uri,
                    format!("missing sidecar buffer '{uri}'"),
                ));
            }
        }
    }
    Ok((root, buffers))
}

fn view_slice<'a>(root: &Json, buffers: &'a [Vec<u8>], view_idx: usize) -> Result<&'a [u8], CodecError> {
    let v = root
        .get("bufferViews")
        .and_then(Json::as_array)
        .and_then(|a| a.get(view_idx))
        .ok_or_else(|| CodecError::invalid_data("bufferViews", format!("missing bufferView {view_idx}")))?;
    let buf = v.get("buffer").and_then(Json::as_u64).unwrap_or(0) as usize;
    let off = v.get("byteOffset").and_then(Json::as_u64).unwrap_or(0) as usize;
    let len = v.get("byteLength").and_then(Json::as_u64).unwrap_or(0) as usize;
    let data = buffers
        .get(buf)
        .ok_or_else(|| CodecError::invalid_data("buffers", format!("missing buffer {buf}")))?;
    let end = off
        .checked_add(len)
        .ok_or_else(|| CodecError::invalid_data("bufferViews", format!("bufferView {view_idx} offset overflow")))?;
    data.get(off..end)
        .ok_or_else(|| CodecError::invalid_data("bufferViews", format!("bufferView {view_idx} out of bounds")))
}

fn validate_accessor_span(
    count: usize,
    off: usize,
    dims: usize,
    csize: usize,
    stride: usize,
    raw_len: usize,
    max_count: usize,
) -> Result<usize, CodecError> {
    if count > max_count {
        return Err(CodecError::limit_exceeded(
            "accessors",
            format!("accessor count {count} exceeds limit {max_count}"),
        ));
    }
    let elem_bytes = dims
        .checked_mul(csize)
        .ok_or_else(|| CodecError::invalid_data("accessors", "element size overflow"))?;
    if stride < elem_bytes {
        return Err(CodecError::invalid_data(
            "accessors",
            format!("byteStride {stride} is smaller than element size {elem_bytes}"),
        ));
    }
    let total_elems = count
        .checked_mul(dims)
        .ok_or_else(|| CodecError::invalid_data("accessors", "element count overflow"))?;
    if count > 0 {
        let last_off = (count - 1)
            .checked_mul(stride)
            .and_then(|s| s.checked_add(elem_bytes))
            .and_then(|s| off.checked_add(s))
            .ok_or_else(|| CodecError::invalid_data("accessors", "accessor byte span overflow"))?;
        if last_off > raw_len {
            return Err(CodecError::invalid_data(
                "accessors",
                format!("accessor span ({last_off} bytes) exceeds bufferView length ({raw_len} bytes)"),
            ));
        }
    }
    Ok(total_elems)
}

fn read_accessor_f32(
    root: &Json,
    buffers: &[Vec<u8>],
    acc_idx: usize,
    dims: usize,
    max_count: usize,
) -> Result<Vec<f32>, CodecError> {
    let a = root
        .get("accessors")
        .and_then(Json::as_array)
        .and_then(|a| a.get(acc_idx))
        .ok_or_else(|| CodecError::invalid_data("accessors", format!("missing accessor {acc_idx}")))?;
    let view_idx = a
        .get("bufferView")
        .and_then(Json::as_u64)
        .ok_or_else(|| CodecError::invalid_data("accessors", "accessor missing bufferView"))? as usize;
    let count = a.get("count").and_then(Json::as_u64).unwrap_or(0) as usize;
    let off = a.get("byteOffset").and_then(Json::as_u64).unwrap_or(0) as usize;
    let ctype = a.get("componentType").and_then(Json::as_u64).unwrap_or(0);
    let norm = a.get("normalized").and_then(Json::as_bool).unwrap_or(false);
    let raw = view_slice(root, buffers, view_idx)?;
    let v = &root.get("bufferViews").and_then(Json::as_array).unwrap()[view_idx];
    let csize = match ctype {
        5126 => 4,
        5121 => 1,
        5123 => 2,
        _ => return Err(CodecError::invalid_data("accessors", format!("unsupported float componentType {ctype}"))),
    };
    let stride = v.get("byteStride").and_then(Json::as_u64).map_or(dims * csize, |s| s as usize);
    let total_elems = validate_accessor_span(count, off, dims, csize, stride, raw.len(), max_count)?;
    let mut out = Vec::with_capacity(total_elems);
    for i in 0..count {
        let base = off + i * stride;
        for k in 0..dims {
            let p = base + k * csize;
            let val = match ctype {
                5126 => {
                    let b = raw.get(p..p + 4).ok_or_else(|| CodecError::invalid_data("accessors", "oob f32"))?;
                    f32::from_le_bytes([b[0], b[1], b[2], b[3]])
                }
                5121 => {
                    let b = *raw.get(p).ok_or_else(|| CodecError::invalid_data("accessors", "oob u8"))?;
                    if norm { f32::from(b) / 255.0 } else { f32::from(b) }
                }
                5123 => {
                    let b = raw.get(p..p + 2).ok_or_else(|| CodecError::invalid_data("accessors", "oob u16"))?;
                    let u = u16::from_le_bytes([b[0], b[1]]);
                    if norm { f32::from(u) / 65535.0 } else { f32::from(u) }
                }
                _ => unreachable!(),
            };
            out.push(val);
        }
    }
    Ok(out)
}

fn read_accessor_u32(
    root: &Json,
    buffers: &[Vec<u8>],
    acc_idx: usize,
    dims: usize,
    max_count: usize,
) -> Result<Vec<u32>, CodecError> {
    let a = root
        .get("accessors")
        .and_then(Json::as_array)
        .and_then(|a| a.get(acc_idx))
        .ok_or_else(|| CodecError::invalid_data("accessors", format!("missing accessor {acc_idx}")))?;
    let view_idx = a
        .get("bufferView")
        .and_then(Json::as_u64)
        .ok_or_else(|| CodecError::invalid_data("accessors", "accessor missing bufferView"))? as usize;
    let count = a.get("count").and_then(Json::as_u64).unwrap_or(0) as usize;
    let off = a.get("byteOffset").and_then(Json::as_u64).unwrap_or(0) as usize;
    let ctype = a.get("componentType").and_then(Json::as_u64).unwrap_or(0);
    let raw = view_slice(root, buffers, view_idx)?;
    let v = &root.get("bufferViews").and_then(Json::as_array).unwrap()[view_idx];
    let csize = match ctype {
        5121 => 1,
        5123 => 2,
        5125 => 4,
        _ => return Err(CodecError::invalid_data("accessors", format!("unsupported uint componentType {ctype}"))),
    };
    let stride = v.get("byteStride").and_then(Json::as_u64).map_or(dims * csize, |s| s as usize);
    let total_elems = validate_accessor_span(count, off, dims, csize, stride, raw.len(), max_count)?;
    let mut out = Vec::with_capacity(total_elems);
    for i in 0..count {
        let base = off + i * stride;
        for k in 0..dims {
            let p = base + k * csize;
            let val = match ctype {
                5121 => u32::from(*raw.get(p).ok_or_else(|| CodecError::invalid_data("accessors", "oob u8"))?),
                5123 => {
                    let b = raw.get(p..p + 2).ok_or_else(|| CodecError::invalid_data("accessors", "oob u16"))?;
                    u32::from(u16::from_le_bytes([b[0], b[1]]))
                }
                5125 => {
                    let b = raw.get(p..p + 4).ok_or_else(|| CodecError::invalid_data("accessors", "oob u32"))?;
                    u32::from_le_bytes([b[0], b[1], b[2], b[3]])
                }
                _ => unreachable!(),
            };
            out.push(val);
        }
    }
    Ok(out)
}

fn json_v3(j: Option<&Json>, def: [f32; 3]) -> [f32; 3] {
    let Some(a) = j.and_then(Json::as_array) else { return def };
    if a.len() < 3 {
        return def;
    }
    [
        a[0].as_f64().unwrap_or(f64::from(def[0])) as f32,
        a[1].as_f64().unwrap_or(f64::from(def[1])) as f32,
        a[2].as_f64().unwrap_or(f64::from(def[2])) as f32,
    ]
}

fn json_v4(j: Option<&Json>, def: [f32; 4]) -> [f32; 4] {
    let Some(a) = j.and_then(Json::as_array) else { return def };
    if a.len() < 4 {
        return def;
    }
    [
        a[0].as_f64().unwrap_or(f64::from(def[0])) as f32,
        a[1].as_f64().unwrap_or(f64::from(def[1])) as f32,
        a[2].as_f64().unwrap_or(f64::from(def[2])) as f32,
        a[3].as_f64().unwrap_or(f64::from(def[3])) as f32,
    ]
}

fn parse_collider(j: &Json) -> Option<ColliderIR> {
    let kind = j.get("kind").and_then(Json::as_str)?;
    match kind {
        "aabb" => Some(ColliderIR::Aabb {
            min: json_v3(j.get("min"), [0.0; 3]),
            max: json_v3(j.get("max"), [0.0; 3]),
        }),
        "capsule" => Some(ColliderIR::Capsule {
            a: json_v3(j.get("a"), [0.0; 3]),
            b: json_v3(j.get("b"), [0.0; 3]),
            radius: j.get("radius").and_then(Json::as_f64).unwrap_or(0.0) as f32,
        }),
        "convex_hull" => {
            let pts = j
                .get("points")
                .and_then(Json::as_array)?
                .iter()
                .map(|p| json_v3(Some(p), [0.0; 3]))
                .collect();
            let idx = j
                .get("indices")
                .and_then(Json::as_array)?
                .iter()
                .filter_map(|i| i.as_u64().map(|v| v as u32))
                .collect();
            Some(ColliderIR::ConvexHull { points: pts, indices: idx })
        }
        "triangle_mesh" => {
            let pos = j
                .get("positions")
                .and_then(Json::as_array)?
                .iter()
                .map(|p| json_v3(Some(p), [0.0; 3]))
                .collect();
            let idx = j
                .get("indices")
                .and_then(Json::as_array)?
                .iter()
                .filter_map(|i| i.as_u64().map(|v| v as u32))
                .collect();
            Some(ColliderIR::TriangleMesh { positions: pos, indices: idx })
        }
        _ => None,
    }
}

pub(crate) fn import_asset(
    primary_bytes: &[u8],
    sidecars: &BTreeMap<String, Vec<u8>>,
    options: &ImportOptions,
) -> Result<ImportOutcome, CodecError> {
    let (root, buffers) = parse_container(primary_bytes, sidecars)?;
    let mut warnings = Vec::new();
    let root_ir_extra = root.get("extras").and_then(|e| e.get("specula_asset_ir"));
    let id = root_ir_extra
        .and_then(|e| e.get("id"))
        .and_then(Json::as_str)
        .or_else(|| {
            root.get("meshes")
                .and_then(Json::as_array)
                .and_then(|m| m.first())
                .and_then(|m| m.get("name"))
                .and_then(Json::as_str)
        })
        .unwrap_or("gltf_asset")
        .to_owned();

    // 1. Textures.
    let mut textures = Vec::new();
    let mut gltf_tex_to_ir: Vec<Option<usize>> = Vec::new();
    let images_arr = root.get("images").and_then(Json::as_array).unwrap_or(&[]);
    let textures_arr = root.get("textures").and_then(Json::as_array).unwrap_or(&[]);
    for t in textures_arr {
        let Some(src_i) = t.get("source").and_then(Json::as_u64).map(|v| v as usize) else {
            gltf_tex_to_ir.push(None);
            continue;
        };
        let Some(img) = images_arr.get(src_i) else {
            gltf_tex_to_ir.push(None);
            continue;
        };
        let extra = img.get("extras").and_then(|e| e.get("specula_texture"));
        let color_space = match extra.and_then(|e| e.get("color_space")).and_then(Json::as_str) {
            Some("linear") => TextureColorSpace::Linear,
            _ => TextureColorSpace::Srgb,
        };
        let semantic = match extra.and_then(|e| e.get("semantic")).and_then(Json::as_str) {
            Some("normal") => TextureSemantic::Normal,
            Some("metallic_roughness") => TextureSemantic::MetallicRoughness,
            Some("occlusion") => TextureSemantic::Occlusion,
            Some("emissive") => TextureSemantic::Emissive,
            Some("custom") => TextureSemantic::Custom,
            _ => TextureSemantic::BaseColor,
        };
        let name = img.get("name").and_then(Json::as_str).unwrap_or("texture").to_owned();
        let uri = extra
            .and_then(|e| e.get("uri"))
            .and_then(Json::as_str)
            .or_else(|| img.get("uri").and_then(Json::as_str))
            .map(str::to_owned);
        let (width, height, rgba8) = if let Some(bv) = img.get("bufferView").and_then(Json::as_u64) {
            let raw = view_slice(&root, &buffers, bv as usize)?;
            match png::decode(raw) {
                Ok(decoded) => (decoded.width, decoded.height, decoded.rgba),
                Err(e) => {
                    warnings.push(CodecWarning::new("texture_decode", name.as_str(), e.to_string()));
                    (0, 0, Vec::new())
                }
            }
        } else {
            (0, 0, Vec::new())
        };
        let idx = textures.len();
        textures.push(TextureIR { name, width, height, color_space, semantic, rgba8, uri });
        gltf_tex_to_ir.push(Some(idx));
    }

    // 2. Materials (skipping KHR_materials_variants stub duplicates).
    let mut materials = Vec::new();
    let mut gltf_mat_to_ir: Vec<Option<usize>> = Vec::new();
    if let Some(mats) = root.get("materials").and_then(Json::as_array) {
        for m in mats {
            if m.get("extras")
                .and_then(|e| e.get("specula_variant_stub"))
                .and_then(Json::as_bool)
                .unwrap_or(false)
            {
                gltf_mat_to_ir.push(None);
                continue;
            }
            let pbr = m.get("pbrMetallicRoughness");
            let tex_ref = |parent: Option<&Json>, key: &str| -> Option<usize> {
                let ti = parent?.get(key)?.get("index")?.as_u64()? as usize;
                gltf_tex_to_ir.get(ti).copied().flatten()
            };
            let alpha_mode = match m.get("alphaMode").and_then(Json::as_str) {
                Some("MASK") => AlphaModeIR::Mask {
                    cutoff: m.get("alphaCutoff").and_then(Json::as_f64).unwrap_or(0.5) as f32,
                },
                Some("BLEND") => AlphaModeIR::Blend,
                _ => AlphaModeIR::Opaque,
            };
            let m_extra = m.get("extras").and_then(|e| e.get("specula_asset_ir"));
            let emissive_strength = m_extra
                .and_then(|e| e.get("emissive_strength"))
                .and_then(Json::as_f64)
                .or_else(|| {
                    m.get("extensions")
                        .and_then(|e| e.get("KHR_materials_emissive_strength"))
                        .and_then(|e| e.get("emissiveStrength"))
                        .and_then(Json::as_f64)
                })
                .unwrap_or(0.0) as f32;
            let specular_factor = m_extra
                .and_then(|e| e.get("specular_factor"))
                .and_then(Json::as_f64)
                .unwrap_or(0.5) as f32;
            let mut material_swaps = BTreeMap::new();
            if let Some(swaps) = m_extra.and_then(|e| e.get("material_swaps")).and_then(Json::as_object) {
                for (sk, sv) in swaps {
                    let target_material = sv
                        .get("target_material")
                        .and_then(Json::as_str)
                        .unwrap_or("")
                        .to_owned();
                    let label = sv.get("label").and_then(Json::as_str).map(str::to_owned);
                    let mut tags = BTreeMap::new();
                    if let Some(t_obj) = sv.get("tags").and_then(Json::as_object) {
                        for (tk, tv) in t_obj {
                            if let Some(s) = tv.as_str() {
                                tags.insert(tk.clone(), s.to_owned());
                            }
                        }
                    }
                    material_swaps.insert(sk.clone(), MaterialSwapRef { target_material, label, tags });
                }
            }
            let mut extra = BTreeMap::new();
            if let Some(ex) = m_extra.and_then(|e| e.get("extra")).and_then(Json::as_object) {
                for (ek, ev) in ex {
                    extra.insert(ek.clone(), MetaValue::from_json(ev));
                }
            }
            let idx = materials.len();
            materials.push(MaterialSlotIR {
                name: m.get("name").and_then(Json::as_str).unwrap_or("material").to_owned(),
                base_color_factor: json_v4(pbr.and_then(|p| p.get("baseColorFactor")), [1.0, 1.0, 1.0, 1.0]),
                metallic_factor: pbr.and_then(|p| p.get("metallicFactor")).and_then(Json::as_f64).unwrap_or(0.0) as f32,
                roughness_factor: pbr.and_then(|p| p.get("roughnessFactor")).and_then(Json::as_f64).unwrap_or(0.5) as f32,
                emissive_factor: json_v3(m.get("emissiveFactor"), [0.0; 3]),
                emissive_strength,
                specular_factor,
                alpha_mode,
                double_sided: m.get("doubleSided").and_then(Json::as_bool).unwrap_or(false),
                base_color_texture: tex_ref(pbr, "baseColorTexture"),
                normal_texture: tex_ref(Some(m), "normalTexture"),
                metallic_roughness_texture: tex_ref(pbr, "metallicRoughnessTexture"),
                occlusion_texture: tex_ref(Some(m), "occlusionTexture"),
                emissive_texture: tex_ref(Some(m), "emissiveTexture"),
                material_swaps,
                extra,
            });
            gltf_mat_to_ir.push(Some(idx));
        }
    }

    // 3. Geometry from mesh 0 primitives (detecting shared vs per-primitive vertex buffers).
    let mut geom = GeometryIR::default();
    if let Some(mesh0) = root.get("meshes").and_then(Json::as_array).and_then(|m| m.first()) {
        if let Some(prims) = mesh0.get("primitives").and_then(Json::as_array) {
            let mut pos_acc_base: BTreeMap<usize, u32> = BTreeMap::new();
            for (pi, prim) in prims.iter().enumerate() {
                let attrs = prim
                    .get("attributes")
                    .and_then(Json::as_object)
                    .ok_or_else(|| CodecError::invalid_data("primitives", "missing attributes"))?;
                let get_attr = |k: &str| -> Option<usize> {
                    attrs.iter().find(|(ak, _)| ak == k).and_then(|(_, v)| v.as_u64()).map(|v| v as usize)
                };
                let pos_acc = get_attr("POSITION")
                    .ok_or_else(|| CodecError::invalid_data("primitives", "missing POSITION"))?;
                let base_v = if let Some(&existing) = pos_acc_base.get(&pos_acc) {
                    existing
                } else {
                    let base = geom.positions.len();
                    let rem_verts = options.limits.max_vertices.saturating_sub(base);
                    let p_f = read_accessor_f32(&root, &buffers, pos_acc, 3, rem_verts)?;
                    let vc = p_f.len() / 3;
                    for c in p_f.as_chunks::<3>().0 {
                        geom.positions.push(*c);
                    }
                    if let Some(na) = get_attr("NORMAL") {
                        let nf = read_accessor_f32(&root, &buffers, na, 3, vc)?;
                        if nf.len() != vc * 3 {
                            return Err(CodecError::invalid_data("primitives.NORMAL", "NORMAL count mismatch"));
                        }
                        for c in nf.as_chunks::<3>().0 {
                            geom.normals.push(*c);
                        }
                    }
                    if let Some(ta) = get_attr("TANGENT") {
                        let tf = read_accessor_f32(&root, &buffers, ta, 4, vc)?;
                        if tf.len() != vc * 4 {
                            return Err(CodecError::invalid_data("primitives.TANGENT", "TANGENT count mismatch"));
                        }
                        for c in tf.as_chunks::<4>().0 {
                            geom.tangents.push(*c);
                        }
                    }
                    for ci in 0..4usize {
                        if let Some(ua) = get_attr(&format!("TEXCOORD_{ci}")) {
                            let uf = read_accessor_f32(&root, &buffers, ua, 2, vc)?;
                            if uf.len() != vc * 2 {
                                return Err(CodecError::invalid_data(
                                    format!("primitives.TEXCOORD_{ci}"),
                                    "TEXCOORD count mismatch",
                                ));
                            }
                            while geom.uv_channels.len() <= ci {
                                geom.uv_channels.push(Vec::new());
                            }
                            for c in uf.as_chunks::<2>().0 {
                                geom.uv_channels[ci].push(*c);
                            }
                        }
                    }
                    if let Some(ca) = get_attr("COLOR_0") {
                        let cf = read_accessor_f32(&root, &buffers, ca, 4, vc)?;
                        if cf.len() != vc * 4 {
                            return Err(CodecError::invalid_data("primitives.COLOR_0", "COLOR_0 count mismatch"));
                        }
                        for c in cf.as_chunks::<4>().0 {
                            geom.colors.push(*c);
                        }
                    }
                    if let (Some(j0a), Some(w0a)) = (get_attr("JOINTS_0"), get_attr("WEIGHTS_0")) {
                        let j0 = read_accessor_u32(&root, &buffers, j0a, 4, vc)?;
                        let w0 = read_accessor_f32(&root, &buffers, w0a, 4, vc)?;
                        if j0.len() != vc * 4 || w0.len() != vc * 4 {
                            return Err(CodecError::invalid_data(
                                "primitives.skin",
                                "JOINTS_0/WEIGHTS_0 count does not match POSITION count",
                            ));
                        }
                        if let (Some(j1a), Some(w1a)) = (get_attr("JOINTS_1"), get_attr("WEIGHTS_1")) {
                            let j1 = read_accessor_u32(&root, &buffers, j1a, 4, vc)?;
                            let w1 = read_accessor_f32(&root, &buffers, w1a, 4, vc)?;
                            if j1.len() != vc * 4 || w1.len() != vc * 4 {
                                return Err(CodecError::invalid_data(
                                    "primitives.skin",
                                    "JOINTS_1/WEIGHTS_1 count does not match POSITION count",
                                ));
                            }
                            let mut j8 = Vec::with_capacity(vc);
                            let mut w8 = Vec::with_capacity(vc);
                            for v in 0..vc {
                                j8.push([
                                    j0[v * 4] as u16, j0[v * 4 + 1] as u16, j0[v * 4 + 2] as u16, j0[v * 4 + 3] as u16,
                                    j1[v * 4] as u16, j1[v * 4 + 1] as u16, j1[v * 4 + 2] as u16, j1[v * 4 + 3] as u16,
                                ]);
                                w8.push([
                                    w0[v * 4], w0[v * 4 + 1], w0[v * 4 + 2], w0[v * 4 + 3],
                                    w1[v * 4], w1[v * 4 + 1], w1[v * 4 + 2], w1[v * 4 + 3],
                                ]);
                            }
                            extend_skin_eight(&mut geom.skin, base, j8, w8);
                        } else {
                            let mut j4 = Vec::with_capacity(vc);
                            let mut w4 = Vec::with_capacity(vc);
                            for v in 0..vc {
                                j4.push([
                                    j0[v * 4] as u16, j0[v * 4 + 1] as u16, j0[v * 4 + 2] as u16, j0[v * 4 + 3] as u16,
                                ]);
                                w4.push([w0[v * 4], w0[v * 4 + 1], w0[v * 4 + 2], w0[v * 4 + 3]]);
                            }
                            extend_skin_four(&mut geom.skin, base, j4, w4);
                        }
                    } else if let Some(skin) = &mut geom.skin {
                        match skin {
                            SkinWeightsIR::Four { joints, weights } => {
                                joints.resize(base + vc, [0; 4]);
                                weights.resize(base + vc, [1.0, 0.0, 0.0, 0.0]);
                            }
                            SkinWeightsIR::Eight { joints, weights } => {
                                joints.resize(base + vc, [0; 8]);
                                weights.resize(base + vc, [1.0, 0.0, 0.0, 0.0, 0.0, 0.0, 0.0, 0.0]);
                            }
                        }
                    }
                    let base_u32 = base as u32;
                    pos_acc_base.insert(pos_acc, base_u32);
                    base_u32
                };

                let first_index = geom.indices.len() as u32;
                let max_indices = options.limits.max_triangles.saturating_mul(3).saturating_sub(geom.indices.len());
                let prim_indices = if let Some(ia) = prim.get("indices").and_then(Json::as_u64) {
                    read_accessor_u32(&root, &buffers, ia as usize, 1, max_indices)?
                } else {
                    let count = geom.positions.len() - base_v as usize;
                    if count > max_indices {
                        return Err(CodecError::limit_exceeded("geometry.indices", "triangle limit exceeded"));
                    }
                    (0..count as u32).collect()
                };
                for idx in prim_indices {
                    geom.indices.push(base_v + idx);
                }
                let index_count = geom.indices.len() as u32 - first_index;
                let mat_idx = prim
                    .get("material")
                    .and_then(Json::as_u64)
                    .and_then(|m| gltf_mat_to_ir.get(m as usize).copied().flatten())
                    .unwrap_or(0);
                let sub_ex = prim.get("extras").and_then(|e| e.get("specula_submesh"));
                let sub_name = sub_ex
                    .and_then(|e| e.get("name"))
                    .and_then(Json::as_str)
                    .map(str::to_owned)
                    .unwrap_or_else(|| format!("submesh_{pi}"));
                let zone_bit = sub_ex.and_then(|e| e.get("zone_bit")).and_then(Json::as_u64).map(|z| z as u8);
                geom.submeshes.push(SubmeshIR {
                    name: sub_name,
                    material_index: mat_idx,
                    first_index,
                    index_count,
                    zone_bit,
                });
            }
        }
    }

    // 4. Skeleton & Sockets from nodes.
    let nodes_arr = root.get("nodes").and_then(Json::as_array).unwrap_or(&[]);
    let mut node_parent: Vec<Option<usize>> = vec![None; nodes_arr.len()];
    for (ni, n) in nodes_arr.iter().enumerate() {
        if let Some(children) = n.get("children").and_then(Json::as_array) {
            for c in children {
                if let Some(ci) = c.as_u64().map(|v| v as usize) {
                    if ci < node_parent.len() {
                        node_parent[ci] = Some(ni);
                    }
                }
            }
        }
    }

    let mut joint_node_set = BTreeSet::new();
    let mut joint_idx_by_node: BTreeMap<usize, u16> = BTreeMap::new();
    let mut skeleton = None;
    if let Some(skin0) = root.get("skins").and_then(Json::as_array).and_then(|s| s.first()) {
        if let Some(jnodes) = skin0.get("joints").and_then(Json::as_array) {
            if jnodes.len() > options.limits.max_joints {
                return Err(CodecError::limit_exceeded("skeleton.joints", "joint limit exceeded"));
            }
            let ibm = if let Some(ia) = skin0.get("inverseBindMatrices").and_then(Json::as_u64) {
                read_accessor_f32(&root, &buffers, ia as usize, 16, options.limits.max_joints)?
            } else {
                Vec::new()
            };
            let mut joints = Vec::with_capacity(jnodes.len());
            for (ji, jv) in jnodes.iter().enumerate() {
                if let Some(ni) = jv.as_u64().map(|v| v as usize) {
                    joint_node_set.insert(ni);
                    joint_idx_by_node.insert(ni, ji as u16);
                }
            }
            for (ji, jv) in jnodes.iter().enumerate() {
                let ni = jv.as_u64().unwrap_or(0) as usize;
                let n = nodes_arr
                    .get(ni)
                    .ok_or_else(|| CodecError::invalid_data("skins", format!("joint node {ni} out of range")))?;
                let parent = node_parent.get(ni).copied().flatten().and_then(|p| joint_idx_by_node.get(&p).copied());
                let mut mat = [
                    1.0, 0.0, 0.0, 0.0, 0.0, 1.0, 0.0, 0.0, 0.0, 0.0, 1.0, 0.0, 0.0, 0.0, 0.0, 1.0,
                ];
                if (ji + 1) * 16 <= ibm.len() {
                    mat.copy_from_slice(&ibm[ji * 16..(ji + 1) * 16]);
                }
                let tail_hint = n
                    .get("extras")
                    .and_then(|e| e.get("specula_joint"))
                    .and_then(|e| e.get("tail_hint"))
                    .map(|t| json_v3(Some(t), [0.0; 3]));
                joints.push(JointIR {
                    name: n.get("name").and_then(Json::as_str).unwrap_or("joint").to_owned(),
                    parent,
                    bind_translation: json_v3(n.get("translation"), [0.0; 3]),
                    bind_rotation: json_v4(n.get("rotation"), [0.0, 0.0, 0.0, 1.0]),
                    bind_scale: json_v3(n.get("scale"), [1.0, 1.0, 1.0]),
                    inverse_bind_matrix: mat,
                    tail_hint,
                });
            }
            skeleton = Some(SkeletonIR { joints });
        }
    }

    let mut sockets = Vec::new();
    for (ni, n) in nodes_arr.iter().enumerate() {
        if joint_node_set.contains(&ni) || n.get("mesh").is_some() {
            continue;
        }
        let sock_ex = n.get("extras").and_then(|e| e.get("specula_socket"));
        let name = n.get("name").and_then(Json::as_str).unwrap_or("");
        if sock_ex.is_none() && !name.starts_with("AP_") && !name.starts_with("Bone_") {
            continue;
        }
        let parent_joint = node_parent
            .get(ni)
            .copied()
            .flatten()
            .and_then(|pn| joint_idx_by_node.get(&pn).copied())
            .and_then(|ji| skeleton.as_ref().and_then(|s| s.joints.get(ji as usize)))
            .map(|j| j.name.clone());
        let radius_m = sock_ex.and_then(|e| e.get("radius_m")).and_then(Json::as_f64).unwrap_or(0.0) as f32;
        let sweep_envelope = sock_ex.and_then(|e| e.get("sweep_envelope")).map(|se| {
            let v2 = |k: &str| -> [f32; 2] {
                match se.get(k).and_then(Json::as_array) {
                    Some(a) if a.len() >= 2 => [
                        a[0].as_f64().unwrap_or(0.0) as f32,
                        a[1].as_f64().unwrap_or(0.0) as f32,
                    ],
                    _ => [0.0, 0.0],
                }
            };
            SweepEnvelope {
                pitch_deg: v2("pitch_deg"),
                yaw_deg: v2("yaw_deg"),
                fold_deg: v2("fold_deg"),
                swept_radius_m: se.get("swept_radius_m").and_then(Json::as_f64).unwrap_or(0.0) as f32,
            }
        });
        let mut tags = BTreeMap::new();
        if let Some(t_obj) = sock_ex.and_then(|e| e.get("tags")).and_then(Json::as_object) {
            for (tk, tv) in t_obj {
                if let Some(s) = tv.as_str() {
                    tags.insert(tk.clone(), s.to_owned());
                }
            }
        }
        sockets.push(SocketIR {
            name: name.to_owned(),
            parent_joint,
            position: json_v3(n.get("translation"), [0.0; 3]),
            rotation: json_v4(n.get("rotation"), [0.0, 0.0, 0.0, 1.0]),
            scale: json_v3(n.get("scale"), [1.0, 1.0, 1.0]),
            radius_m,
            sweep_envelope,
            tags,
        });
    }

    let mut colliders = Vec::new();
    if let Some(arr) = root_ir_extra.and_then(|e| e.get("colliders")).and_then(Json::as_array) {
        for c in arr {
            if let Some(parsed) = parse_collider(c) {
                colliders.push(parsed);
            }
        }
    }
    let mut metadata = BTreeMap::new();
    if let Some(obj) = root_ir_extra.and_then(|e| e.get("metadata")).and_then(Json::as_object) {
        for (k, v) in obj {
            metadata.insert(k.clone(), MetaValue::from_json(v));
        }
    }

    let coordinate_system = root_ir_extra
        .and_then(|e| e.get("coordinate_system"))
        .and_then(Json::as_str)
        .and_then(CoordinateSystem::from_str_tag)
        .unwrap_or(CoordinateSystem::RightHandedYUpMeters);

    let mut asset = AssetIR {
        version: ASSET_IR_VERSION,
        id,
        coordinate_system,
        geometry: geom,
        lods: Vec::new(),
        lod_ratios: Vec::new(),
        skeleton,
        sockets,
        materials,
        textures,
        colliders,
        provenance: None,
        metadata,
    };
    if options.canonicalize {
        asset.canonicalize();
    }
    asset.provenance = Some(ProvenanceTableIR::generate_synthetic(&asset));
    Ok(ImportOutcome { asset, warnings })
}

fn extend_skin_four(
    slot: &mut Option<SkinWeightsIR>,
    prior_verts: usize,
    j4: Vec<[u16; 4]>,
    w4: Vec<[f32; 4]>,
) {
    match slot {
        None => {
            let mut joints = vec![[0u16; 4]; prior_verts];
            let mut weights = vec![[1.0f32, 0.0, 0.0, 0.0]; prior_verts];
            joints.extend(j4);
            weights.extend(w4);
            *slot = Some(SkinWeightsIR::Four { joints, weights });
        }
        Some(SkinWeightsIR::Four { joints, weights }) => {
            joints.extend(j4);
            weights.extend(w4);
        }
        Some(SkinWeightsIR::Eight { joints, weights }) => {
            for j in j4 {
                joints.push([j[0], j[1], j[2], j[3], 0, 0, 0, 0]);
            }
            for w in w4 {
                weights.push([w[0], w[1], w[2], w[3], 0.0, 0.0, 0.0, 0.0]);
            }
        }
    }
}

fn extend_skin_eight(
    slot: &mut Option<SkinWeightsIR>,
    prior_verts: usize,
    j8: Vec<[u16; 8]>,
    w8: Vec<[f32; 8]>,
) {
    match slot.take() {
        None => {
            let mut joints = vec![[0u16; 8]; prior_verts];
            let mut weights = vec![[1.0f32, 0.0, 0.0, 0.0, 0.0, 0.0, 0.0, 0.0]; prior_verts];
            joints.extend(j8);
            weights.extend(w8);
            *slot = Some(SkinWeightsIR::Eight { joints, weights });
        }
        Some(SkinWeightsIR::Four { joints: old_j, weights: old_w }) => {
            let mut joints: Vec<[u16; 8]> =
                old_j.into_iter().map(|j| [j[0], j[1], j[2], j[3], 0, 0, 0, 0]).collect();
            let mut weights: Vec<[f32; 8]> =
                old_w.into_iter().map(|w| [w[0], w[1], w[2], w[3], 0.0, 0.0, 0.0, 0.0]).collect();
            joints.extend(j8);
            weights.extend(w8);
            *slot = Some(SkinWeightsIR::Eight { joints, weights });
        }
        Some(SkinWeightsIR::Eight { mut joints, mut weights }) => {
            joints.extend(j8);
            weights.extend(w8);
            *slot = Some(SkinWeightsIR::Eight { joints, weights });
        }
    }
}
