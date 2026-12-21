//! Direct glTF 2.0 (`.glb` / `.gltf` + sidecar `.bin`) → `AssetIR` importer.

use std::borrow::Cow;
use std::collections::{BTreeMap, BTreeSet};

use specula_asset_ir::codec::{CodecError, CodecWarning, ImportOptions, ImportOutcome};
use specula_asset_ir::ir::{
    AlphaModeIR, AssetIR, ColliderIR, CoordinateSystem, GeometryIR, JointIR, MaterialSlotIR,
    MaterialSwapRef, MetaValue, MorphDeltaIR, MorphTargetIR, SkeletonIR, SkinWeightsIR, SocketIR,
    SubmeshIR, SweepEnvelope, TextureColorSpace, TextureIR, TextureSemantic, ASSET_IR_VERSION,
};
use specula_asset_ir::provenance::ProvenanceTableIR;
use specula_core::{base64, png, Json};

use crate::doc::{CHUNK_BIN, CHUNK_JSON, GLB_MAGIC};

type BufferData<'a> = Cow<'a, [u8]>;

fn parse_container<'a>(
    primary_bytes: &'a [u8],
    sidecars: &'a BTreeMap<String, Vec<u8>>,
    max_input_bytes: u64,
) -> Result<(Json, Vec<BufferData<'a>>), CodecError> {
    if primary_bytes.len() >= 12
        && u32::from_le_bytes([primary_bytes[0], primary_bytes[1], primary_bytes[2], primary_bytes[3]]) == GLB_MAGIC
    {
        let version = u32::from_le_bytes([primary_bytes[4], primary_bytes[5], primary_bytes[6], primary_bytes[7]]);
        if version != 2 {
            return Err(CodecError::invalid_data("glb.version", format!("unsupported GLB version {version}")));
        }
        let mut off = 12usize;
        let mut json_bytes: Option<&[u8]> = None;
        let mut bin_bytes: &[u8] = &[];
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
                bin_bytes = &primary_bytes[off..end];
            }
            off = end;
        }
        let jb = json_bytes.ok_or_else(|| CodecError::invalid_data("glb", "missing JSON chunk"))?;
        let text = std::str::from_utf8(jb)
            .map_err(|e| CodecError::invalid_data("glb.json", format!("invalid UTF-8: {e}")))?;
        let root = Json::parse(text)
            .map_err(|e| CodecError::invalid_data("glb.json", format!("JSON parse error: {e}")))?;
        return Ok((root, vec![Cow::Borrowed(bin_bytes)]));
    }

    let text = std::str::from_utf8(primary_bytes)
        .map_err(|e| CodecError::invalid_data("gltf", format!("invalid UTF-8: {e}")))?;
    let root = Json::parse(text)
        .map_err(|e| CodecError::invalid_data("gltf", format!("JSON parse error: {e}")))?;
    let mut buffers = Vec::new();
    let mut decoded_bytes = primary_bytes.len() as u64;
    if let Some(arr) = root.get("buffers").and_then(Json::as_array) {
        for (bi, b) in arr.iter().enumerate() {
            let uri = b.get("uri").and_then(Json::as_str).unwrap_or("");
            if let Some(rest) = uri.strip_prefix("data:") {
                let (_, b64) = rest
                    .split_once(";base64,")
                    .ok_or_else(|| CodecError::invalid_data(format!("buffers[{bi}].uri"), "unsupported data URI"))?;
                let bytes = base64::decode(b64)
                    .map_err(|e| CodecError::invalid_data(format!("buffers[{bi}].uri"), e.to_string()))?;
                decoded_bytes = decoded_bytes.saturating_add(bytes.len() as u64);
                if decoded_bytes > max_input_bytes {
                    return Err(CodecError::limit_exceeded(
                        format!("buffers[{bi}].uri"),
                        format!("decoded buffer bytes {decoded_bytes} exceed limit {max_input_bytes}"),
                    ));
                }
                buffers.push(Cow::Owned(bytes));
            } else if let Some(bytes) = sidecars.get(uri) {
                decoded_bytes = decoded_bytes.saturating_add(bytes.len() as u64);
                if decoded_bytes > max_input_bytes {
                    return Err(CodecError::limit_exceeded(
                        format!("buffers[{bi}].uri"),
                        format!("decoded buffer bytes {decoded_bytes} exceed limit {max_input_bytes}"),
                    ));
                }
                buffers.push(Cow::Borrowed(bytes.as_slice()));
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

fn view_slice<'a>(root: &Json, buffers: &'a [BufferData<'_>], view_idx: usize) -> Result<&'a [u8], CodecError> {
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

fn read_f32_elem(raw: &[u8], p: usize, ctype: u64, norm: bool, acc_idx: usize) -> Result<f32, CodecError> {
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
        _ => return Err(CodecError::invalid_data("accessors", format!("unsupported float componentType {ctype}"))),
    };
    if !val.is_finite() {
        return Err(CodecError::invalid_data(
            format!("accessors[{acc_idx}]"),
            "non-finite float in accessor",
        ));
    }
    Ok(val)
}

fn read_accessor_f32(
    root: &Json,
    buffers: &[BufferData<'_>],
    acc_idx: usize,
    dims: usize,
    max_count: usize,
) -> Result<Vec<f32>, CodecError> {
    let a = root
        .get("accessors")
        .and_then(Json::as_array)
        .and_then(|a| a.get(acc_idx))
        .ok_or_else(|| CodecError::invalid_data("accessors", format!("missing accessor {acc_idx}")))?;
    let count = a.get("count").and_then(Json::as_u64).unwrap_or(0) as usize;
    let ctype = a.get("componentType").and_then(Json::as_u64).unwrap_or(0);
    let norm = a.get("normalized").and_then(Json::as_bool).unwrap_or(false);
    let csize = match ctype {
        5126 => 4,
        5121 => 1,
        5123 => 2,
        _ => return Err(CodecError::invalid_data("accessors", format!("unsupported float componentType {ctype}"))),
    };
    let mut out = if let Some(view_idx) = a.get("bufferView").and_then(Json::as_u64).map(|v| v as usize) {
        let off = a.get("byteOffset").and_then(Json::as_u64).unwrap_or(0) as usize;
        let raw = view_slice(root, buffers, view_idx)?;
        let v = &root.get("bufferViews").and_then(Json::as_array).unwrap()[view_idx];
        let stride = v.get("byteStride").and_then(Json::as_u64).map_or(dims * csize, |s| s as usize);
        let total_elems = validate_accessor_span(count, off, dims, csize, stride, raw.len(), max_count)?;
        let mut buf = Vec::with_capacity(total_elems);
        for i in 0..count {
            let base = off + i * stride;
            for k in 0..dims {
                buf.push(read_f32_elem(raw, base + k * csize, ctype, norm, acc_idx)?);
            }
        }
        buf
    } else if a.get("sparse").is_some() {
        if count > max_count {
            return Err(CodecError::limit_exceeded(
                "accessors",
                format!("accessor count {count} exceeds limit {max_count}"),
            ));
        }
        let total_elems = count
            .checked_mul(dims)
            .ok_or_else(|| CodecError::invalid_data("accessors", "element count overflow"))?;
        vec![0.0f32; total_elems]
    } else {
        return Err(CodecError::invalid_data("accessors", "accessor missing bufferView"));
    };

    if let Some(sp) = a.get("sparse") {
        let scount = sp.get("count").and_then(Json::as_u64).unwrap_or(0) as usize;
        if scount > count {
            return Err(CodecError::invalid_data(
                format!("accessors[{acc_idx}].sparse.count"),
                format!("sparse count {scount} exceeds accessor count {count}"),
            ));
        }
        let idx_obj = sp
            .get("indices")
            .ok_or_else(|| CodecError::invalid_data(format!("accessors[{acc_idx}].sparse"), "missing indices"))?;
        let val_obj = sp
            .get("values")
            .ok_or_else(|| CodecError::invalid_data(format!("accessors[{acc_idx}].sparse"), "missing values"))?;
        let iv = idx_obj
            .get("bufferView")
            .and_then(Json::as_u64)
            .ok_or_else(|| CodecError::invalid_data("accessors.sparse.indices", "missing bufferView"))? as usize;
        let ioff = idx_obj.get("byteOffset").and_then(Json::as_u64).unwrap_or(0) as usize;
        let ictype = idx_obj.get("componentType").and_then(Json::as_u64).unwrap_or(0);
        let icsize = match ictype {
            5121 => 1,
            5123 => 2,
            5125 => 4,
            _ => return Err(CodecError::invalid_data("accessors.sparse.indices", format!("unsupported componentType {ictype}"))),
        };
        let iraw = view_slice(root, buffers, iv)?;
        validate_accessor_span(scount, ioff, 1, icsize, icsize, iraw.len(), count)?;

        let vv = val_obj
            .get("bufferView")
            .and_then(Json::as_u64)
            .ok_or_else(|| CodecError::invalid_data("accessors.sparse.values", "missing bufferView"))? as usize;
        let voff = val_obj.get("byteOffset").and_then(Json::as_u64).unwrap_or(0) as usize;
        let vraw = view_slice(root, buffers, vv)?;
        validate_accessor_span(scount, voff, dims, csize, dims * csize, vraw.len(), count)?;

        for s in 0..scount {
            let ip = ioff + s * icsize;
            let idx = match ictype {
                5121 => usize::from(iraw[ip]),
                5123 => usize::from(u16::from_le_bytes([iraw[ip], iraw[ip + 1]])),
                5125 => u32::from_le_bytes([iraw[ip], iraw[ip + 1], iraw[ip + 2], iraw[ip + 3]]) as usize,
                _ => unreachable!(),
            };
            if idx >= count {
                return Err(CodecError::invalid_data(
                    format!("accessors[{acc_idx}].sparse.indices"),
                    format!("sparse index {idx} out of range ({count})"),
                ));
            }
            let vp = voff + s * dims * csize;
            for k in 0..dims {
                out[idx * dims + k] = read_f32_elem(vraw, vp + k * csize, ctype, norm, acc_idx)?;
            }
        }
    }
    Ok(out)
}

fn read_accessor_u32(
    root: &Json,
    buffers: &[BufferData<'_>],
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

fn json_f32_checked(j: Option<&Json>, def: f32, path: &str) -> Result<f32, CodecError> {
    let Some(val) = j else { return Ok(def) };
    let Some(n) = val.as_f64() else {
        return Ok(def);
    };
    let f = n as f32;
    if !f.is_finite() {
        return Err(CodecError::invalid_data(path, "non-finite float in JSON"));
    }
    Ok(f)
}

fn json_v2_checked(j: Option<&Json>, def: [f32; 2], path: &str) -> Result<[f32; 2], CodecError> {
    let Some(a) = j.and_then(Json::as_array) else { return Ok(def) };
    if a.len() < 2 {
        return Ok(def);
    }
    Ok([
        json_f32_checked(Some(&a[0]), def[0], path)?,
        json_f32_checked(Some(&a[1]), def[1], path)?,
    ])
}

fn json_v3_checked(j: Option<&Json>, def: [f32; 3], path: &str) -> Result<[f32; 3], CodecError> {
    let Some(a) = j.and_then(Json::as_array) else { return Ok(def) };
    if a.len() < 3 {
        return Ok(def);
    }
    Ok([
        json_f32_checked(Some(&a[0]), def[0], path)?,
        json_f32_checked(Some(&a[1]), def[1], path)?,
        json_f32_checked(Some(&a[2]), def[2], path)?,
    ])
}

fn json_v4_checked(j: Option<&Json>, def: [f32; 4], path: &str) -> Result<[f32; 4], CodecError> {
    let Some(a) = j.and_then(Json::as_array) else { return Ok(def) };
    if a.len() < 4 {
        return Ok(def);
    }
    Ok([
        json_f32_checked(Some(&a[0]), def[0], path)?,
        json_f32_checked(Some(&a[1]), def[1], path)?,
        json_f32_checked(Some(&a[2]), def[2], path)?,
        json_f32_checked(Some(&a[3]), def[3], path)?,
    ])
}

fn parse_collider(j: &Json) -> Result<Option<ColliderIR>, CodecError> {
    let Some(kind) = j.get("kind").and_then(Json::as_str) else {
        return Ok(None);
    };
    match kind {
        "aabb" => Ok(Some(ColliderIR::Aabb {
            min: json_v3_checked(j.get("min"), [0.0; 3], "colliders.aabb.min")?,
            max: json_v3_checked(j.get("max"), [0.0; 3], "colliders.aabb.max")?,
        })),
        "capsule" => Ok(Some(ColliderIR::Capsule {
            a: json_v3_checked(j.get("a"), [0.0; 3], "colliders.capsule.a")?,
            b: json_v3_checked(j.get("b"), [0.0; 3], "colliders.capsule.b")?,
            radius: json_f32_checked(j.get("radius"), 0.0, "colliders.capsule.radius")?,
        })),
        "convex_hull" => {
            let Some(pts_arr) = j.get("points").and_then(Json::as_array) else { return Ok(None) };
            let Some(idx_arr) = j.get("indices").and_then(Json::as_array) else { return Ok(None) };
            let mut pts = Vec::with_capacity(pts_arr.len());
            for p in pts_arr {
                pts.push(json_v3_checked(Some(p), [0.0; 3], "colliders.convex_hull.points")?);
            }
            let idx = idx_arr
                .iter()
                .filter_map(|i| i.as_u64().and_then(|v| u32::try_from(v).ok()))
                .collect();
            Ok(Some(ColliderIR::ConvexHull { points: pts, indices: idx }))
        }
        "triangle_mesh" => {
            let Some(pos_arr) = j.get("positions").and_then(Json::as_array) else { return Ok(None) };
            let Some(idx_arr) = j.get("indices").and_then(Json::as_array) else { return Ok(None) };
            let mut pos = Vec::with_capacity(pos_arr.len());
            for p in pos_arr {
                pos.push(json_v3_checked(Some(p), [0.0; 3], "colliders.triangle_mesh.positions")?);
            }
            let idx = idx_arr
                .iter()
                .filter_map(|i| i.as_u64().and_then(|v| u32::try_from(v).ok()))
                .collect();
            Ok(Some(ColliderIR::TriangleMesh { positions: pos, indices: idx }))
        }
        _ => Ok(None),
    }
}

#[derive(Clone, Debug, PartialEq, Eq, PartialOrd, Ord)]
struct PrimAttrKey {
    position: usize,
    normal: Option<usize>,
    tangent: Option<usize>,
    texcoords: [Option<usize>; 4],
    color: Option<usize>,
    joints0: Option<usize>,
    weights0: Option<usize>,
    joints1: Option<usize>,
    weights1: Option<usize>,
    targets: Vec<(Option<usize>, Option<usize>)>,
}

pub(crate) fn import_asset(
    primary_bytes: &[u8],
    sidecars: &BTreeMap<String, Vec<u8>>,
    options: &ImportOptions,
) -> Result<ImportOutcome, CodecError> {
    if sidecars.len() > options.limits.max_sidecars {
        return Err(CodecError::limit_exceeded(
            "sidecars",
            format!("sidecar count {} exceeds limit {}", sidecars.len(), options.limits.max_sidecars),
        ));
    }
    let total_input_bytes: u64 = sidecars
        .values()
        .fold(primary_bytes.len() as u64, |acc, b| acc.saturating_add(b.len() as u64));
    if total_input_bytes > options.limits.max_input_bytes {
        return Err(CodecError::limit_exceeded(
            "input",
            format!("input {total_input_bytes} bytes exceeds limit {}", options.limits.max_input_bytes),
        ));
    }

    let (root, buffers) = parse_container(primary_bytes, sidecars, options.limits.max_input_bytes)?;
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

    // 1. Textures (cached by image source index; enforcing max_textures and cumulative max_texture_bytes).
    let mut textures = Vec::new();
    let mut gltf_tex_to_ir: Vec<Option<usize>> = Vec::new();
    let mut image_src_to_ir: BTreeMap<usize, usize> = BTreeMap::new();
    let mut cumulative_tex_bytes = 0u64;
    let images_arr = root.get("images").and_then(Json::as_array).unwrap_or(&[]);
    let textures_arr = root.get("textures").and_then(Json::as_array).unwrap_or(&[]);
    for t in textures_arr {
        let Some(src_i) = t.get("source").and_then(Json::as_u64).map(|v| v as usize) else {
            gltf_tex_to_ir.push(None);
            continue;
        };
        if let Some(&cached_idx) = image_src_to_ir.get(&src_i) {
            gltf_tex_to_ir.push(Some(cached_idx));
            continue;
        }
        let Some(img) = images_arr.get(src_i) else {
            gltf_tex_to_ir.push(None);
            continue;
        };
        if textures.len() >= options.limits.max_textures {
            return Err(CodecError::limit_exceeded(
                "textures",
                format!("texture count exceeds limit {}", options.limits.max_textures),
            ));
        }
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
        cumulative_tex_bytes = cumulative_tex_bytes.saturating_add(rgba8.len() as u64);
        if cumulative_tex_bytes > options.limits.max_texture_bytes {
            return Err(CodecError::limit_exceeded(
                "textures",
                format!(
                    "decoded texture bytes {cumulative_tex_bytes} exceed limit {}",
                    options.limits.max_texture_bytes
                ),
            ));
        }
        let idx = textures.len();
        textures.push(TextureIR { name, width, height, color_space, semantic, rgba8, uri });
        image_src_to_ir.insert(src_i, idx);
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
                    cutoff: json_f32_checked(m.get("alphaCutoff"), 0.5, "materials.alphaCutoff")?,
                },
                Some("BLEND") => AlphaModeIR::Blend,
                _ => AlphaModeIR::Opaque,
            };
            let m_extra = m.get("extras").and_then(|e| e.get("specula_asset_ir"));
            let emissive_strength = json_f32_checked(
                m_extra.and_then(|e| e.get("emissive_strength")).or_else(|| {
                    m.get("extensions")
                        .and_then(|e| e.get("KHR_materials_emissive_strength"))
                        .and_then(|e| e.get("emissiveStrength"))
                }),
                0.0,
                "materials.emissiveStrength",
            )?;
            let specular_factor = json_f32_checked(
                m_extra.and_then(|e| e.get("specular_factor")),
                0.5,
                "materials.specular_factor",
            )?;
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
                base_color_factor: json_v4_checked(
                    pbr.and_then(|p| p.get("baseColorFactor")),
                    [1.0, 1.0, 1.0, 1.0],
                    "materials.baseColorFactor",
                )?,
                metallic_factor: json_f32_checked(
                    pbr.and_then(|p| p.get("metallicFactor")),
                    0.0,
                    "materials.metallicFactor",
                )?,
                roughness_factor: json_f32_checked(
                    pbr.and_then(|p| p.get("roughnessFactor")),
                    0.5,
                    "materials.roughnessFactor",
                )?,
                emissive_factor: json_v3_checked(
                    m.get("emissiveFactor"),
                    [0.0; 3],
                    "materials.emissiveFactor",
                )?,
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

    // 3. Geometry & morph targets from mesh 0 primitives (keyed by full attribute-accessor tuple; padding missing attrs).
    let mut geom = GeometryIR::default();
    let mut morph_targets: Vec<MorphTargetIR> = Vec::new();
    if let Some(mesh0) = root.get("meshes").and_then(Json::as_array).and_then(|m| m.first()) {
        let mesh_weights: Vec<f32> = match mesh0.get("weights").and_then(Json::as_array) {
            Some(ws) => {
                let mut out = Vec::with_capacity(ws.len());
                for (wi, wv) in ws.iter().enumerate() {
                    out.push(json_f32_checked(Some(wv), 0.0, &format!("meshes[0].weights[{wi}]"))?);
                }
                out
            }
            None => Vec::new(),
        };
        let mesh_target_names: Vec<String> = mesh0
            .get("extras")
            .and_then(|e| e.get("targetNames"))
            .and_then(Json::as_array)
            .map(|arr| arr.iter().filter_map(|v| v.as_str().map(str::to_owned)).collect())
            .unwrap_or_default();
        if let Some(prims) = mesh0.get("primitives").and_then(Json::as_array) {
            if prims.len() > options.limits.max_submeshes {
                return Err(CodecError::limit_exceeded(
                    "geometry.submeshes",
                    format!("submesh count {} exceeds limit {}", prims.len(), options.limits.max_submeshes),
                ));
            }
            let mut attr_key_base: BTreeMap<PrimAttrKey, (u32, usize)> = BTreeMap::new();
            for (pi, prim) in prims.iter().enumerate() {
                if geom.submeshes.len() >= options.limits.max_submeshes {
                    return Err(CodecError::limit_exceeded(
                        "geometry.submeshes",
                        format!("submesh count exceeds limit {}", options.limits.max_submeshes),
                    ));
                }
                let attrs = prim
                    .get("attributes")
                    .and_then(Json::as_object)
                    .ok_or_else(|| CodecError::invalid_data("primitives", "missing attributes"))?;
                let get_attr = |k: &str| -> Option<usize> {
                    attrs.iter().find(|(ak, _)| ak == k).and_then(|(_, v)| v.as_u64()).map(|v| v as usize)
                };
                let pos_acc = get_attr("POSITION")
                    .ok_or_else(|| CodecError::invalid_data("primitives", "missing POSITION"))?;
                let prim_target_names: Vec<String> = prim
                    .get("extras")
                    .and_then(|e| e.get("targetNames"))
                    .and_then(Json::as_array)
                    .map(|arr| arr.iter().filter_map(|v| v.as_str().map(str::to_owned)).collect())
                    .unwrap_or_default();
                let mut prim_targets: Vec<(usize, Option<usize>, Option<usize>)> = Vec::new();
                if let Some(t_arr) = prim.get("targets").and_then(Json::as_array) {
                    for (ti, t_obj) in t_arr.iter().enumerate() {
                        let Some(tpairs) = t_obj.as_object() else {
                            return Err(CodecError::invalid_data(
                                format!("meshes[0].primitives[{pi}].targets[{ti}]"),
                                "morph target must be an object",
                            ));
                        };
                        let tpos = tpairs.iter().find(|(k, _)| k == "POSITION").and_then(|(_, v)| v.as_u64()).map(|v| v as usize);
                        let tnrm = tpairs.iter().find(|(k, _)| k == "NORMAL").and_then(|(_, v)| v.as_u64()).map(|v| v as usize);
                        if tpos.is_none() && tnrm.is_none() {
                            warnings.push(CodecWarning::new(
                                "morph_targets_ignored",
                                format!("meshes[0].primitives[{pi}].targets[{ti}]"),
                                "morph target has no POSITION or NORMAL attribute; ignored",
                            ));
                            continue;
                        }
                        for (k, _) in tpairs {
                            if k != "POSITION" && k != "NORMAL" {
                                warnings.push(CodecWarning::new(
                                    "morph_target_attribute_ignored",
                                    format!("meshes[0].primitives[{pi}].targets[{ti}].{k}"),
                                    format!("morph target attribute '{k}' is ignored (POSITION and NORMAL are supported)"),
                                ));
                            }
                        }
                        prim_targets.push((ti, tpos, tnrm));
                    }
                }
                let attr_key = PrimAttrKey {
                    position: pos_acc,
                    normal: get_attr("NORMAL"),
                    tangent: get_attr("TANGENT"),
                    texcoords: [
                        get_attr("TEXCOORD_0"),
                        get_attr("TEXCOORD_1"),
                        get_attr("TEXCOORD_2"),
                        get_attr("TEXCOORD_3"),
                    ],
                    color: get_attr("COLOR_0"),
                    joints0: get_attr("JOINTS_0"),
                    weights0: get_attr("WEIGHTS_0"),
                    joints1: get_attr("JOINTS_1"),
                    weights1: get_attr("WEIGHTS_1"),
                    targets: prim_targets.iter().map(|&(_, p, n)| (p, n)).collect(),
                };
                let (base_v, prim_vcount) = if let Some(&existing) = attr_key_base.get(&attr_key) {
                    existing
                } else {
                    let base = geom.positions.len();
                    let rem_verts = options.limits.max_vertices.saturating_sub(base);
                    let p_f = read_accessor_f32(&root, &buffers, pos_acc, 3, rem_verts)?;
                    let vc = p_f.len() / 3;
                    let new_total_v = base + vc;
                    for c in p_f.as_chunks::<3>().0 {
                        geom.positions.push(*c);
                    }
                    if let Some(na) = attr_key.normal {
                        let nf = read_accessor_f32(&root, &buffers, na, 3, vc)?;
                        if nf.len() != vc * 3 {
                            return Err(CodecError::invalid_data("primitives.NORMAL", "NORMAL count mismatch"));
                        }
                        if geom.normals.len() < base {
                            geom.normals.resize(base, [0.0, 1.0, 0.0]);
                        }
                        for c in nf.as_chunks::<3>().0 {
                            geom.normals.push(*c);
                        }
                    } else if !geom.normals.is_empty() {
                        geom.normals.resize(new_total_v, [0.0, 1.0, 0.0]);
                    }
                    if let Some(ta) = attr_key.tangent {
                        let tf = read_accessor_f32(&root, &buffers, ta, 4, vc)?;
                        if tf.len() != vc * 4 {
                            return Err(CodecError::invalid_data("primitives.TANGENT", "TANGENT count mismatch"));
                        }
                        if geom.tangents.len() < base {
                            geom.tangents.resize(base, [1.0, 0.0, 0.0, 1.0]);
                        }
                        for c in tf.as_chunks::<4>().0 {
                            geom.tangents.push(*c);
                        }
                    } else if !geom.tangents.is_empty() {
                        geom.tangents.resize(new_total_v, [1.0, 0.0, 0.0, 1.0]);
                    }
                    for (ci, ua_opt) in attr_key.texcoords.iter().enumerate() {
                        if let Some(ua) = *ua_opt {
                            let uf = read_accessor_f32(&root, &buffers, ua, 2, vc)?;
                            if uf.len() != vc * 2 {
                                return Err(CodecError::invalid_data(
                                    format!("primitives.TEXCOORD_{ci}"),
                                    "TEXCOORD count mismatch",
                                ));
                            }
                            while geom.uv_channels.len() <= ci {
                                geom.uv_channels.push(vec![[0.0, 0.0]; base]);
                            }
                            if geom.uv_channels[ci].len() < base {
                                geom.uv_channels[ci].resize(base, [0.0, 0.0]);
                            }
                            for c in uf.as_chunks::<2>().0 {
                                geom.uv_channels[ci].push(*c);
                            }
                        }
                    }
                    for ch in &mut geom.uv_channels {
                        if ch.len() < new_total_v {
                            ch.resize(new_total_v, [0.0, 0.0]);
                        }
                    }
                    if let Some(ca) = attr_key.color {
                        let cf = read_accessor_f32(&root, &buffers, ca, 4, vc)?;
                        if cf.len() != vc * 4 {
                            return Err(CodecError::invalid_data("primitives.COLOR_0", "COLOR_0 count mismatch"));
                        }
                        if geom.colors.len() < base {
                            geom.colors.resize(base, [1.0, 1.0, 1.0, 1.0]);
                        }
                        for c in cf.as_chunks::<4>().0 {
                            geom.colors.push(*c);
                        }
                    } else if !geom.colors.is_empty() {
                        geom.colors.resize(new_total_v, [1.0, 1.0, 1.0, 1.0]);
                    }
                    if let (Some(j0a), Some(w0a)) = (attr_key.joints0, attr_key.weights0) {
                        let j0 = read_accessor_u32(&root, &buffers, j0a, 4, vc)?;
                        let w0 = read_accessor_f32(&root, &buffers, w0a, 4, vc)?;
                        if j0.len() != vc * 4 || w0.len() != vc * 4 {
                            return Err(CodecError::invalid_data(
                                "primitives.skin",
                                "JOINTS_0/WEIGHTS_0 count does not match POSITION count",
                            ));
                        }
                        let to_u16 = |raw: u32| -> Result<u16, CodecError> {
                            u16::try_from(raw).map_err(|_| {
                                CodecError::invalid_data(
                                    "primitives.skin",
                                    format!("joint index {raw} exceeds u16 limit"),
                                )
                            })
                        };
                        if let (Some(j1a), Some(w1a)) = (attr_key.joints1, attr_key.weights1) {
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
                                    to_u16(j0[v * 4])?,
                                    to_u16(j0[v * 4 + 1])?,
                                    to_u16(j0[v * 4 + 2])?,
                                    to_u16(j0[v * 4 + 3])?,
                                    to_u16(j1[v * 4])?,
                                    to_u16(j1[v * 4 + 1])?,
                                    to_u16(j1[v * 4 + 2])?,
                                    to_u16(j1[v * 4 + 3])?,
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
                                    to_u16(j0[v * 4])?,
                                    to_u16(j0[v * 4 + 1])?,
                                    to_u16(j0[v * 4 + 2])?,
                                    to_u16(j0[v * 4 + 3])?,
                                ]);
                                w4.push([w0[v * 4], w0[v * 4 + 1], w0[v * 4 + 2], w0[v * 4 + 3]]);
                            }
                            extend_skin_four(&mut geom.skin, base, j4, w4);
                        }
                    } else if let Some(skin) = &mut geom.skin {
                        match skin {
                            SkinWeightsIR::Four { joints, weights } => {
                                joints.resize(new_total_v, [0; 4]);
                                weights.resize(new_total_v, [1.0, 0.0, 0.0, 0.0]);
                            }
                            SkinWeightsIR::Eight { joints, weights } => {
                                joints.resize(new_total_v, [0; 8]);
                                weights.resize(new_total_v, [1.0, 0.0, 0.0, 0.0, 0.0, 0.0, 0.0, 0.0]);
                            }
                        }
                    }
                    let base_u32 = u32::try_from(base).map_err(|_| {
                        CodecError::limit_exceeded("geometry.positions", "vertex count exceeds u32")
                    })?;
                    for &(ti, tpos_opt, tnrm_opt) in &prim_targets {
                        let dpos_f = match tpos_opt {
                            Some(pa) => {
                                let pf = read_accessor_f32(&root, &buffers, pa, 3, vc)?;
                                if pf.len() != vc * 3 {
                                    return Err(CodecError::invalid_data(
                                        format!("meshes[0].primitives[{pi}].targets[{ti}].POSITION"),
                                        "morph target POSITION count mismatch",
                                    ));
                                }
                                Some(pf)
                            }
                            None => None,
                        };
                        let dnrm_f = match tnrm_opt {
                            Some(na) => {
                                let nf = read_accessor_f32(&root, &buffers, na, 3, vc)?;
                                if nf.len() != vc * 3 {
                                    return Err(CodecError::invalid_data(
                                        format!("meshes[0].primitives[{pi}].targets[{ti}].NORMAL"),
                                        "morph target NORMAL count mismatch",
                                    ));
                                }
                                Some(nf)
                            }
                            None => None,
                        };
                        let tname = mesh_target_names
                            .get(ti)
                            .or_else(|| prim_target_names.get(ti))
                            .cloned()
                            .unwrap_or_else(|| format!("target_{ti}"));
                        let default_weight = mesh_weights.get(ti).copied().unwrap_or(0.0);
                        let slot = if let Some(idx) = morph_targets.iter().position(|m| m.name == tname) {
                            idx
                        } else {
                            let idx = morph_targets.len();
                            morph_targets.push(MorphTargetIR { name: tname, deltas: Vec::new(), default_weight });
                            idx
                        };
                        let deltas = &mut morph_targets[slot].deltas;
                        for v in 0..vc {
                            let dpos = dpos_f.as_ref().map_or([0.0; 3], |f| [f[v * 3], f[v * 3 + 1], f[v * 3 + 2]]);
                            let dnrm = dnrm_f.as_ref().map_or([0.0; 3], |f| [f[v * 3], f[v * 3 + 1], f[v * 3 + 2]]);
                            if dpos != [0.0; 3] || dnrm != [0.0; 3] {
                                deltas.push(MorphDeltaIR { vert: base_u32 + v as u32, dpos, dnrm });
                            }
                        }
                    }
                    attr_key_base.insert(attr_key, (base_u32, vc));
                    (base_u32, vc)
                };

                let first_index = u32::try_from(geom.indices.len()).map_err(|_| {
                    CodecError::limit_exceeded("geometry.indices", "index count exceeds u32")
                })?;
                let max_indices = options.limits.max_triangles.saturating_mul(3).saturating_sub(geom.indices.len());
                let prim_indices = if let Some(ia) = prim.get("indices").and_then(Json::as_u64) {
                    read_accessor_u32(&root, &buffers, ia as usize, 1, max_indices)?
                } else {
                    if prim_vcount > max_indices {
                        return Err(CodecError::limit_exceeded("geometry.indices", "triangle limit exceeded"));
                    }
                    (0..prim_vcount as u32).collect()
                };
                for idx in prim_indices {
                    if (idx as usize) >= prim_vcount {
                        return Err(CodecError::invalid_data(
                            format!("primitives[{pi}].indices"),
                            format!("primitive vertex index {idx} out of range ({prim_vcount})"),
                        ));
                    }
                    let global_idx = base_v.checked_add(idx).ok_or_else(|| {
                        CodecError::invalid_data(
                            format!("primitives[{pi}].indices"),
                            "vertex index base + offset overflow",
                        )
                    })?;
                    geom.indices.push(global_idx);
                }
                let index_count = u32::try_from(geom.indices.len())
                    .map_err(|_| CodecError::limit_exceeded("geometry.indices", "index count exceeds u32"))?
                    - first_index;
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
                let ji_u16 = u16::try_from(ji).map_err(|_| {
                    CodecError::limit_exceeded("skeleton.joints", "joint index exceeds u16 limit")
                })?;
                if let Some(ni) = jv.as_u64().map(|v| v as usize) {
                    joint_node_set.insert(ni);
                    joint_idx_by_node.insert(ni, ji_u16);
                }
            }
            for (ji, jv) in jnodes.iter().enumerate() {
                let ni = jv
                    .as_u64()
                    .ok_or_else(|| CodecError::invalid_data("skins", format!("joint {ji} missing node index")))?
                    as usize;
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
                let tail_hint = match n
                    .get("extras")
                    .and_then(|e| e.get("specula_joint"))
                    .and_then(|e| e.get("tail_hint"))
                {
                    Some(t) => Some(json_v3_checked(Some(t), [0.0; 3], "skins.joint.tail_hint")?),
                    None => None,
                };
                joints.push(JointIR {
                    name: n.get("name").and_then(Json::as_str).unwrap_or("joint").to_owned(),
                    parent,
                    bind_translation: json_v3_checked(
                        n.get("translation"),
                        [0.0; 3],
                        "skins.joint.translation",
                    )?,
                    bind_rotation: json_v4_checked(
                        n.get("rotation"),
                        [0.0, 0.0, 0.0, 1.0],
                        "skins.joint.rotation",
                    )?,
                    bind_scale: json_v3_checked(
                        n.get("scale"),
                        [1.0, 1.0, 1.0],
                        "skins.joint.scale",
                    )?,
                    inverse_bind_matrix: mat,
                    tail_hint,
                });
            }
            let skel = SkeletonIR { joints };
            skel.validate().map_err(|e| CodecError::validation_failed("skeleton", e))?;
            skeleton = Some(skel);
        }
    }

    // Verify all vertex skinning joint indices are in bounds of the skeleton.
    if let (Some(skin), Some(skel)) = (&geom.skin, &skeleton) {
        let jlen = skel.joints.len();
        match skin {
            SkinWeightsIR::Four { joints, .. } => {
                for (v, js) in joints.iter().enumerate() {
                    for &j in js {
                        if usize::from(j) >= jlen {
                            return Err(CodecError::validation_failed(
                                format!("geometry.skin[{v}]"),
                                format!("joint index {j} out of bounds for skeleton with {jlen} joints"),
                            ));
                        }
                    }
                }
            }
            SkinWeightsIR::Eight { joints, .. } => {
                for (v, js) in joints.iter().enumerate() {
                    for &j in js {
                        if usize::from(j) >= jlen {
                            return Err(CodecError::validation_failed(
                                format!("geometry.skin[{v}]"),
                                format!("joint index {j} out of bounds for skeleton with {jlen} joints"),
                            ));
                        }
                    }
                }
            }
        }
    }

    let mut sockets = Vec::new();
    for (ni, n) in nodes_arr.iter().enumerate() {
        if joint_node_set.contains(&ni) || n.get("mesh").is_some() {
            continue;
        }
        let sock_ex = n.get("extras").and_then(|e| {
            e.get("specula_socket")
                .or_else(|| e.get("specula").and_then(|s| s.get("socket")))
        });
        let name = n.get("name").and_then(Json::as_str).unwrap_or("");
        if sock_ex.is_none() && !name.starts_with("AP_") && !name.starts_with("Bone_") {
            continue;
        }
        if sockets.len() >= options.limits.max_sockets {
            return Err(CodecError::limit_exceeded(
                "sockets",
                format!("socket count exceeds limit {}", options.limits.max_sockets),
            ));
        }
        let parent_joint = node_parent
            .get(ni)
            .copied()
            .flatten()
            .and_then(|pn| joint_idx_by_node.get(&pn).copied())
            .and_then(|ji| skeleton.as_ref().and_then(|s| s.joints.get(ji as usize)))
            .map(|j| j.name.clone());
        let radius_m = json_f32_checked(
            sock_ex.and_then(|e| e.get("radius_m")),
            0.0,
            "sockets.radius_m",
        )?;
        let sweep_envelope = match sock_ex.and_then(|e| e.get("sweep_envelope")) {
            Some(se) => Some(SweepEnvelope {
                pitch_deg: json_v2_checked(se.get("pitch_deg"), [0.0, 0.0], "sockets.sweep.pitch_deg")?,
                yaw_deg: json_v2_checked(se.get("yaw_deg"), [0.0, 0.0], "sockets.sweep.yaw_deg")?,
                fold_deg: json_v2_checked(se.get("fold_deg"), [0.0, 0.0], "sockets.sweep.fold_deg")?,
                swept_radius_m: json_f32_checked(
                    se.get("swept_radius_m"),
                    0.0,
                    "sockets.sweep.swept_radius_m",
                )?,
            }),
            None => None,
        };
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
            position: json_v3_checked(n.get("translation"), [0.0; 3], "sockets.translation")?,
            rotation: json_v4_checked(n.get("rotation"), [0.0, 0.0, 0.0, 1.0], "sockets.rotation")?,
            scale: json_v3_checked(n.get("scale"), [1.0, 1.0, 1.0], "sockets.scale")?,
            radius_m,
            sweep_envelope,
            tags,
        });
    }

    let mut colliders = Vec::new();
    if let Some(arr) = root_ir_extra.and_then(|e| e.get("colliders")).and_then(Json::as_array) {
        for c in arr {
            if let Some(parsed) = parse_collider(c)? {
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
        morph_targets,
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
    options.limits.validate_ir(&asset)?;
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
