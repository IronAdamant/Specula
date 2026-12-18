//! Deterministic converter from parsed [`UsdStage`] AST into canonical [`AssetIR`].

use std::collections::{BTreeMap, BTreeSet};

use specula_asset_ir::codec::{CodecError, CodecWarning, ImportOptions};
use specula_asset_ir::ir::{
    AlphaModeIR, AssetIR, ColliderIR, CoordinateSystem, GeometryIR, JointIR, MaterialSlotIR,
    MaterialSwapRef, MetaValue, SkeletonIR, SkinWeightsIR, SocketIR, SubmeshIR, SweepEnvelope,
    TextureColorSpace, TextureIR, ASSET_IR_VERSION,
};

use crate::usda::{
    decompose_mat16, invert_mat16, parse_texture_semantic, sanitize_usd_ident,
};
use crate::usda_parse::{parse_stage, UsdPrim, UsdStage, UsdVal};

/// Parses `.usda` text into `(AssetIR, warnings)` enforcing `options.limits`.
pub(crate) fn parse_usda(
    text: &str,
    options: &ImportOptions,
) -> Result<(AssetIR, Vec<CodecWarning>), CodecError> {
    let stage = parse_stage(text, options)?;
    build_asset(&stage, options)
}

fn build_asset(
    stage: &UsdStage,
    options: &ImportOptions,
) -> Result<(AssetIR, Vec<CodecWarning>), CodecError> {
    let warnings = Vec::new();
    let limits = &options.limits;

    let default_prim_name = stage.meta.get("defaultPrim").and_then(UsdVal::as_str);
    let root = default_prim_name
        .and_then(|n| stage.prims.iter().find(|p| p.name == n))
        .or_else(|| stage.prims.iter().find(|p| p.specifier == "def"))
        .ok_or_else(|| CodecError::invalid_data("usda", "stage contains no root 'def' prim"))?;

    let mut asset = AssetIR::new(root.name.clone());
    asset.version = ASSET_IR_VERSION;

    // Coordinate system from `upAxis`.
    if let Some(axis) = stage.meta.get("upAxis").and_then(UsdVal::as_str) {
        asset.coordinate_system = match axis {
            "Z" | "z" => CoordinateSystem::RightHandedZUpMeters,
            _ => CoordinateSystem::RightHandedYUpMeters,
        };
    }

    // Stage customLayerData.
    if let Some(layer) = stage.meta.get("customLayerData").and_then(UsdVal::as_dict) {
        if let Some(id) = layer.get("specula_asset_id").and_then(UsdVal::as_str) {
            asset.id = id.to_owned();
        }
        if let Some(ver) = layer.get("specula_asset_ir_version").and_then(UsdVal::as_i64) {
            if let Ok(v) = u32::try_from(ver) {
                asset.version = v;
            }
        }
        if let Some(ratios) = layer.get("specula_lod_ratios").and_then(UsdVal::as_array) {
            for r in ratios {
                if let Some(f) = r.as_f32() {
                    if f.is_finite() {
                        asset.lod_ratios.push(f);
                    }
                }
            }
        }
        if let Some(meta) = layer.get("specula_metadata").and_then(UsdVal::as_dict) {
            for (k, v) in meta {
                asset.metadata.insert(k.clone(), usd_to_meta(v));
            }
        }
    }

    // Active variant selections from root prim metadata.
    if let Some(variants) = root.meta.get("variants").and_then(UsdVal::as_dict) {
        for (set_name, val) in variants {
            if let Some(s) = val.as_str() {
                asset.metadata.entry(set_name.clone()).or_insert_with(|| MetaValue::Str(s.to_owned()));
            }
        }
    }

    // Parse Materials & Textures first so Mesh GeomSubsets can resolve material indices.
    let mut mat_ident_to_idx: BTreeMap<String, usize> = BTreeMap::new();
    let mut mat_name_to_idx: BTreeMap<String, usize> = BTreeMap::new();
    let mut tex_by_idx: BTreeMap<usize, TextureIR> = BTreeMap::new();
    let mut mat_prims: Vec<&UsdPrim> = Vec::new();
    collect_prims_by_type(root, "Material", &mut mat_prims);
    for mp in mat_prims {
        let idx = asset.materials.len();
        let mat = parse_material(mp, &mut tex_by_idx, limits.max_textures)?;
        mat_ident_to_idx.insert(mp.name.clone(), idx);
        mat_name_to_idx.insert(mat.name.clone(), idx);
        asset.materials.push(mat);
    }
    if !tex_by_idx.is_empty() {
        let max_idx = *tex_by_idx.keys().next_back().unwrap_or(&0);
        if max_idx >= limits.max_textures {
            return Err(CodecError::limit_exceeded(
                "textures",
                format!("texture index {max_idx} exceeds limit {}", limits.max_textures),
            ));
        }
        let mut tex_vec = Vec::with_capacity(max_idx + 1);
        for ti in 0..=max_idx {
            if let Some(t) = tex_by_idx.remove(&ti) {
                tex_vec.push(t);
            } else {
                tex_vec.push(TextureIR {
                    name: format!("tex_{ti}"),
                    width: 0,
                    height: 0,
                    color_space: TextureColorSpace::Srgb,
                    semantic: specula_asset_ir::ir::TextureSemantic::Custom,
                    rgba8: Vec::new(),
                    uri: None,
                });
            }
        }
        asset.textures = tex_vec;
    }

    // Parse variantSet "tier" & "faction".
    if let Some(tier_set) = root.variant_sets.get("tier") {
        if !tier_set.is_empty() && !asset.metadata.contains_key("tiers") {
            let list: Vec<MetaValue> =
                tier_set.keys().map(|k| MetaValue::Str(k.clone())).collect();
            asset.metadata.insert("tiers".to_owned(), MetaValue::Array(list));
        }
    }
    if let Some(faction_set) = root.variant_sets.get("faction") {
        for (faction_key, vprim) in faction_set {
            if faction_key == "default" {
                continue;
            }
            apply_faction_variant(vprim, faction_key, &mat_ident_to_idx, &mut asset.materials);
        }
    }

    // Parse Skeleton (if present).
    let mut skel_prims: Vec<&UsdPrim> = Vec::new();
    collect_prims_by_type(root, "Skeleton", &mut skel_prims);
    if let Some(sp) = skel_prims.first() {
        let skel = parse_skeleton(sp, limits.max_joints)?;
        if !skel.is_empty() {
            asset.skeleton = Some(skel);
        }
    }

    // Parse Primary Mesh & optional LODs (excluding Collider meshes inside `Colliders` scope).
    let lods_scope = root.children.iter().find(|c| c.name == "LODs" && c.type_name == "Scope");
    let colliders_scope =
        root.children.iter().find(|c| c.name == "Colliders" && c.type_name == "Scope");
    let mut primary_mesh: Option<&UsdPrim> = None;
    find_primary_mesh(root, &mut primary_mesh);
    if let Some(mp) = primary_mesh {
        asset.geometry =
            parse_mesh(mp, &mat_ident_to_idx, &mat_name_to_idx, limits, &asset.materials)?;
    }
    if let Some(lscope) = lods_scope {
        for child in &lscope.children {
            if child.type_name == "Mesh" {
                let lod =
                    parse_mesh(child, &mat_ident_to_idx, &mat_name_to_idx, limits, &asset.materials)?;
                asset.lods.push(lod);
            }
        }
    }

    // Parse Sockets (`Sockets` scope + any standalone `def Xform "AP_*"`).
    let mut seen_sockets: BTreeSet<String> = BTreeSet::new();
    if let Some(sscope) = root.children.iter().find(|c| c.name == "Sockets" && c.type_name == "Scope")
    {
        for child in &sscope.children {
            if child.type_name == "Xform" {
                if asset.sockets.len() >= limits.max_sockets {
                    return Err(CodecError::limit_exceeded(
                        "sockets",
                        format!("socket count exceeds limit {}", limits.max_sockets),
                    ));
                }
                let sock = parse_socket(child)?;
                seen_sockets.insert(sock.name.clone());
                asset.sockets.push(sock);
            }
        }
    }
    collect_loose_sockets(root, &mut seen_sockets, &mut asset.sockets, limits.max_sockets)?;

    // Parse Colliders.
    if let Some(cscope) = colliders_scope {
        for child in &cscope.children {
            if let Some(col) = parse_collider(child, limits)? {
                asset.colliders.push(col);
            }
        }
    }

    Ok((asset, warnings))
}

fn collect_prims_by_type<'a>(prim: &'a UsdPrim, ty: &str, out: &mut Vec<&'a UsdPrim>) {
    if prim.type_name == ty {
        out.push(prim);
    }
    for ch in &prim.children {
        collect_prims_by_type(ch, ty, out);
    }
}

fn find_primary_mesh<'a>(prim: &'a UsdPrim, out: &mut Option<&'a UsdPrim>) {
    if out.is_some() {
        return;
    }
    if prim.type_name == "Scope" && (prim.name == "LODs" || prim.name == "Colliders") {
        return;
    }
    if prim.type_name == "Mesh" {
        *out = Some(prim);
        return;
    }
    for ch in &prim.children {
        find_primary_mesh(ch, out);
    }
}

fn collect_loose_sockets(
    prim: &UsdPrim,
    seen: &mut BTreeSet<String>,
    out: &mut Vec<SocketIR>,
    max_sockets: usize,
) -> Result<(), CodecError> {
    if prim.type_name == "Scope" && prim.name == "Sockets" {
        return Ok(());
    }
    if prim.type_name == "Xform" && prim.name.starts_with("AP_") {
        let sock = parse_socket(prim)?;
        if seen.insert(sock.name.clone()) {
            if out.len() >= max_sockets {
                return Err(CodecError::limit_exceeded(
                    "sockets",
                    format!("socket count exceeds limit {max_sockets}"),
                ));
            }
            out.push(sock);
        }
    }
    for ch in &prim.children {
        collect_loose_sockets(ch, seen, out, max_sockets)?;
    }
    Ok(())
}

fn parse_skeleton(prim: &UsdPrim, max_joints: usize) -> Result<SkeletonIR, CodecError> {
    let joint_paths = match prim.props.get("joints").and_then(|p| p.as_ref()).and_then(UsdVal::as_array) {
        Some(arr) => arr,
        None => return Ok(SkeletonIR::default()),
    };
    if joint_paths.len() > max_joints {
        return Err(CodecError::limit_exceeded(
            "skeleton.joints",
            format!("joint count {} exceeds limit {max_joints}", joint_paths.len()),
        ));
    }
    let bind_mats = prim
        .props
        .get("bindTransforms")
        .and_then(|p| p.as_ref())
        .and_then(UsdVal::as_array)
        .map(parse_mat16_array)
        .transpose()?
        .unwrap_or_default();
    let rest_mats = prim
        .props
        .get("restTransforms")
        .and_then(|p| p.as_ref())
        .and_then(UsdVal::as_array)
        .map(parse_mat16_array)
        .transpose()?
        .unwrap_or_default();
    let jmeta = prim
        .props
        .get("specula:jointMeta")
        .and_then(|p| p.as_ref())
        .and_then(UsdVal::as_dict);

    let mut path_to_idx: BTreeMap<String, u16> = BTreeMap::new();
    let mut joints = Vec::with_capacity(joint_paths.len());
    for (i, jval) in joint_paths.iter().enumerate() {
        let path = jval
            .as_str()
            .ok_or_else(|| CodecError::invalid_data("skeleton.joints", "joint entry must be a token/string"))?;
        let leaf = path.rsplit('/').next().unwrap_or(path);
        let parent_from_path = path.rsplit_once('/').and_then(|(p, _)| path_to_idx.get(p).copied());
        path_to_idx.insert(path.to_owned(), i as u16);

        let rest_m = rest_mats.get(i).copied().unwrap_or(IDENTITY_MAT16);
        let (mut bt, mut br, mut bs) = decompose_mat16(&rest_m);
        let mut ibm = bind_mats.get(i).map(invert_mat16).unwrap_or(IDENTITY_MAT16);
        let mut name = leaf.to_owned();
        let mut parent = parent_from_path;
        let mut tail_hint = None;

        if let Some(entry) = jmeta
            .and_then(|m| m.get(&format!("{i:04}")))
            .and_then(UsdVal::as_dict)
        {
            if let Some(n) = entry.get("name").and_then(UsdVal::as_str) {
                name = n.to_owned();
            }
            if let Some(p) = entry.get("parent").and_then(UsdVal::as_i64) {
                parent = if p >= 0 && (p as usize) < i { Some(p as u16) } else { None };
            }
            if let Some(arr) = entry.get("inverse_bind_matrix").and_then(UsdVal::as_array) {
                if arr.len() == 16 {
                    for (k, v) in arr.iter().enumerate() {
                        if let Some(f) = v.as_f32() {
                            ibm[k] = f;
                        }
                    }
                }
            }
            if let Some(v) = entry.get("bind_translation").and_then(parse_vec3_opt) {
                bt = v;
            }
            if let Some(v) = entry.get("bind_rotation").and_then(parse_vec4_opt) {
                br = v;
            }
            if let Some(v) = entry.get("bind_scale").and_then(parse_vec3_opt) {
                bs = v;
            }
            tail_hint = entry.get("tail_hint").and_then(parse_vec3_opt);
        }

        joints.push(JointIR {
            name,
            parent,
            bind_translation: bt,
            bind_rotation: br,
            bind_scale: bs,
            inverse_bind_matrix: ibm,
            tail_hint,
        });
    }

    let skel = SkeletonIR { joints };
    skel.validate().map_err(|e| CodecError::validation_failed("skeleton", e))?;
    Ok(skel)
}

fn parse_mesh(
    prim: &UsdPrim,
    mat_ident_to_idx: &BTreeMap<String, usize>,
    mat_name_to_idx: &BTreeMap<String, usize>,
    limits: &specula_asset_ir::codec::CodecLimits,
    _materials: &[MaterialSlotIR],
) -> Result<GeometryIR, CodecError> {
    let pts_arr = prim
        .props
        .get("points")
        .and_then(|p| p.as_ref())
        .and_then(UsdVal::as_array)
        .ok_or_else(|| CodecError::invalid_data("mesh.points", "Mesh missing 'points' array"))?;
    if pts_arr.len() > limits.max_vertices {
        return Err(CodecError::limit_exceeded(
            "mesh.points",
            format!("vertex count {} exceeds limit {}", pts_arr.len(), limits.max_vertices),
        ));
    }
    let positions = parse_vec3_array(pts_arr, "mesh.points")?;
    let vcount = positions.len();

    let fvc_arr = prim
        .props
        .get("faceVertexCounts")
        .and_then(|p| p.as_ref())
        .and_then(UsdVal::as_array)
        .ok_or_else(|| {
            CodecError::invalid_data("mesh.faceVertexCounts", "Mesh missing 'faceVertexCounts'")
        })?;
    let fvi_arr = prim
        .props
        .get("faceVertexIndices")
        .and_then(|p| p.as_ref())
        .and_then(UsdVal::as_array)
        .ok_or_else(|| {
            CodecError::invalid_data("mesh.faceVertexIndices", "Mesh missing 'faceVertexIndices'")
        })?;

    // Triangulate faces (triangles pass through verbatim; quads/n-gons fan-triangulate).
    let mut face_tri_ranges: Vec<(u32, u32)> = Vec::with_capacity(fvc_arr.len());
    let mut indices: Vec<u32> = Vec::with_capacity(fvi_arr.len());
    let mut cursor = 0usize;
    for (fi, cval) in fvc_arr.iter().enumerate() {
        let count_i = cval.as_i64().ok_or_else(|| {
            CodecError::invalid_data("mesh.faceVertexCounts", format!("face {fi} count not integer"))
        })?;
        if count_i < 3 {
            return Err(CodecError::invalid_data(
                "mesh.faceVertexCounts",
                format!("face {fi} has invalid vertex count {count_i} (minimum 3)"),
            ));
        }
        let count = count_i as usize;
        if cursor.saturating_add(count) > fvi_arr.len() {
            return Err(CodecError::invalid_data(
                "mesh.faceVertexIndices",
                format!("face {fi} overruns faceVertexIndices ({} > {})", cursor + count, fvi_arr.len()),
            ));
        }
        let start_idx = indices.len() as u32;
        let read_idx = |pos: usize| -> Result<u32, CodecError> {
            let raw = fvi_arr[pos].as_i64().ok_or_else(|| {
                CodecError::invalid_data("mesh.faceVertexIndices", "face vertex index not integer")
            })?;
            if raw < 0 || raw as usize >= vcount {
                return Err(CodecError::invalid_data(
                    "mesh.faceVertexIndices",
                    format!("face vertex index {raw} out of bounds for {vcount} vertices"),
                ));
            }
            Ok(raw as u32)
        };
        let i0 = read_idx(cursor)?;
        for k in 1..count - 1 {
            if indices.len() / 3 >= limits.max_triangles {
                return Err(CodecError::limit_exceeded(
                    "mesh.faceVertexIndices",
                    format!("triangle count exceeds limit {}", limits.max_triangles),
                ));
            }
            indices.push(i0);
            indices.push(read_idx(cursor + k)?);
            indices.push(read_idx(cursor + k + 1)?);
        }
        let end_idx = indices.len() as u32;
        face_tri_ranges.push((start_idx, end_idx));
        cursor += count;
    }

    let normals = match prim.props.get("normals").and_then(|p| p.as_ref()).and_then(UsdVal::as_array) {
        Some(arr) if arr.len() == vcount => parse_vec3_array(arr, "mesh.normals")?,
        _ => Vec::new(),
    };

    let tangents = match prim
        .props
        .get("primvars:tangents")
        .and_then(|p| p.as_ref())
        .and_then(UsdVal::as_array)
    {
        Some(arr) if arr.len() == vcount => parse_vec4_array(arr, "mesh.primvars:tangents")?,
        _ => Vec::new(),
    };

    // Multi-channel UVs: primvars:st, primvars:st1, primvars:st2, ...
    let mut uv_channels = Vec::new();
    for ci in 0..16usize {
        let key = if ci == 0 { "primvars:st".to_owned() } else { format!("primvars:st{ci}") };
        if let Some(arr) = prim.props.get(&key).and_then(|p| p.as_ref()).and_then(UsdVal::as_array) {
            if arr.len() == vcount {
                uv_channels.push(parse_vec2_array(arr, &key)?);
            }
        } else {
            break;
        }
    }

    // Vertex colors (+ optional opacity).
    let colors = match prim
        .props
        .get("primvars:displayColor")
        .and_then(|p| p.as_ref())
        .and_then(UsdVal::as_array)
    {
        Some(arr) if arr.len() == vcount => {
            let rgb = parse_vec3_array(arr, "mesh.primvars:displayColor")?;
            let opacities = prim
                .props
                .get("primvars:displayOpacity")
                .and_then(|p| p.as_ref())
                .and_then(UsdVal::as_array);
            rgb.into_iter()
                .enumerate()
                .map(|(i, c)| {
                    let a = opacities
                        .and_then(|op| op.get(i))
                        .and_then(UsdVal::as_f32)
                        .unwrap_or(1.0);
                    [c[0], c[1], c[2], a]
                })
                .collect()
        }
        _ => Vec::new(),
    };

    // Skinning primvars (`elementSize` 4 or 8).
    let skin = parse_skin_weights(prim, vcount)?;

    // GeomSubsets -> SubmeshIR list.
    let mut submeshes = Vec::new();
    for child in &prim.children {
        if child.type_name != "GeomSubset" {
            continue;
        }
        if submeshes.len() >= limits.max_submeshes {
            return Err(CodecError::limit_exceeded(
                "mesh.submeshes",
                format!("submesh count exceeds limit {}", limits.max_submeshes),
            ));
        }
        let name = child
            .props
            .get("specula:name")
            .and_then(|p| p.as_ref())
            .and_then(UsdVal::as_str)
            .unwrap_or(&child.name)
            .to_owned();
        let mat_idx = child
            .props
            .get("specula:materialIndex")
            .and_then(|p| p.as_ref())
            .and_then(UsdVal::as_i64)
            .and_then(|i| usize::try_from(i).ok())
            .or_else(|| {
                child
                    .props
                    .get("material:binding")
                    .and_then(|p| p.as_ref())
                    .and_then(UsdVal::as_str)
                    .and_then(|path| {
                        let leaf = path.rsplit('/').next().unwrap_or(path);
                        mat_ident_to_idx.get(leaf).or_else(|| mat_name_to_idx.get(leaf)).copied()
                    })
            })
            .unwrap_or(0);
        let zone_bit = child
            .props
            .get("specula:zoneBit")
            .and_then(|p| p.as_ref())
            .and_then(UsdVal::as_i64)
            .and_then(|i| u8::try_from(i).ok());

        if let Some(farr) = child.props.get("indices").and_then(|p| p.as_ref()).and_then(UsdVal::as_array) {
            if let (Some(first_f), Some(last_f)) = (
                farr.first().and_then(UsdVal::as_i64),
                farr.last().and_then(UsdVal::as_i64),
            ) {
                if first_f >= 0 && last_f >= first_f && (last_f as usize) < face_tri_ranges.len() {
                    let first_index = face_tri_ranges[first_f as usize].0;
                    let end_index = face_tri_ranges[last_f as usize].1;
                    submeshes.push(SubmeshIR {
                        name,
                        material_index: mat_idx,
                        first_index,
                        index_count: end_index.saturating_sub(first_index),
                        zone_bit,
                    });
                }
            }
        }
    }

    if submeshes.is_empty() && !indices.is_empty() {
        submeshes.push(SubmeshIR {
            name: prim.name.clone(),
            material_index: 0,
            first_index: 0,
            index_count: indices.len() as u32,
            zone_bit: None,
        });
    }

    Ok(GeometryIR {
        positions,
        normals,
        tangents,
        bitangents: Vec::new(),
        uv_channels,
        colors,
        skin,
        indices,
        submeshes,
    })
}

fn parse_skin_weights(prim: &UsdPrim, vcount: usize) -> Result<Option<SkinWeightsIR>, CodecError> {
    let j_arr = match prim
        .props
        .get("primvars:skel:jointIndices")
        .and_then(|p| p.as_ref())
        .and_then(UsdVal::as_array)
    {
        Some(a) => a,
        None => return Ok(None),
    };
    let w_arr = match prim
        .props
        .get("primvars:skel:jointWeights")
        .and_then(|p| p.as_ref())
        .and_then(UsdVal::as_array)
    {
        Some(a) => a,
        None => return Ok(None),
    };
    let elem_size = prim
        .props
        .get("primvars:skel:jointIndices:elementSize")
        .and_then(|p| p.as_ref())
        .and_then(UsdVal::as_i64)
        .unwrap_or(4);
    let es = usize::try_from(elem_size).unwrap_or(4);
    let expected = vcount.saturating_mul(es);
    if j_arr.len() != expected || w_arr.len() != expected {
        return Err(CodecError::invalid_data(
            "mesh.skin",
            format!("skin primvar length mismatch (expected {expected}, got j={} w={})", j_arr.len(), w_arr.len()),
        ));
    }
    match es {
        4 => {
            let mut joints = Vec::with_capacity(vcount);
            let mut weights = Vec::with_capacity(vcount);
            for v in 0..vcount {
                let b = v * 4;
                joints.push([
                    read_u16(&j_arr[b])?,
                    read_u16(&j_arr[b + 1])?,
                    read_u16(&j_arr[b + 2])?,
                    read_u16(&j_arr[b + 3])?,
                ]);
                weights.push([
                    read_f32(&w_arr[b], "skin.weights")?,
                    read_f32(&w_arr[b + 1], "skin.weights")?,
                    read_f32(&w_arr[b + 2], "skin.weights")?,
                    read_f32(&w_arr[b + 3], "skin.weights")?,
                ]);
            }
            Ok(Some(SkinWeightsIR::Four { joints, weights }))
        }
        8 => {
            let mut joints = Vec::with_capacity(vcount);
            let mut weights = Vec::with_capacity(vcount);
            for v in 0..vcount {
                let b = v * 8;
                let mut js = [0u16; 8];
                let mut ws = [0.0f32; 8];
                for k in 0..8 {
                    js[k] = read_u16(&j_arr[b + k])?;
                    ws[k] = read_f32(&w_arr[b + k], "skin.weights")?;
                }
                joints.push(js);
                weights.push(ws);
            }
            Ok(Some(SkinWeightsIR::Eight { joints, weights }))
        }
        _ => Err(CodecError::invalid_data(
            "mesh.skin",
            format!("unsupported skin elementSize {es} (expected 4 or 8)"),
        )),
    }
}

fn parse_socket(prim: &UsdPrim) -> Result<SocketIR, CodecError> {
    let cd = prim.meta.get("customData").and_then(UsdVal::as_dict);
    let name = cd
        .and_then(|d| d.get("specula:name"))
        .and_then(UsdVal::as_str)
        .unwrap_or(&prim.name)
        .to_owned();
    let parent_joint = cd
        .and_then(|d| d.get("specula:parentJoint"))
        .and_then(UsdVal::as_str)
        .map(str::to_owned);
    let position = prim
        .props
        .get("xformOp:translate")
        .and_then(|p| p.as_ref())
        .and_then(parse_vec3_opt)
        .unwrap_or([0.0, 0.0, 0.0]);
    // OpenUSD quatf stores (real, i, j, k) = (w, x, y, z) -> convert to Specula [x, y, z, w].
    let rotation = prim
        .props
        .get("xformOp:orient")
        .and_then(|p| p.as_ref())
        .and_then(parse_vec4_opt)
        .map(|q| [q[1], q[2], q[3], q[0]])
        .unwrap_or([0.0, 0.0, 0.0, 1.0]);
    let scale = prim
        .props
        .get("xformOp:scale")
        .and_then(|p| p.as_ref())
        .and_then(parse_vec3_opt)
        .unwrap_or([1.0, 1.0, 1.0]);
    let radius_m = cd.and_then(|d| d.get("radius_m")).and_then(UsdVal::as_f32).unwrap_or(0.0);

    let sweep_envelope = cd
        .and_then(|d| d.get("sweep_envelope"))
        .and_then(UsdVal::as_dict)
        .and_then(|env| {
            let pitch = env.get("pitch_deg").and_then(parse_vec2_opt)?;
            let yaw = env.get("yaw_deg").and_then(parse_vec2_opt)?;
            let fold = env.get("fold_deg").and_then(parse_vec2_opt)?;
            let sr = env.get("swept_radius_m").and_then(UsdVal::as_f32)?;
            Some(SweepEnvelope { pitch_deg: pitch, yaw_deg: yaw, fold_deg: fold, swept_radius_m: sr })
        });

    let mut tags = BTreeMap::new();
    if let Some(tdict) = cd.and_then(|d| d.get("tags")).and_then(UsdVal::as_dict) {
        for (k, v) in tdict {
            if let Some(s) = v.as_str() {
                tags.insert(k.clone(), s.to_owned());
            }
        }
    }

    Ok(SocketIR { name, parent_joint, position, rotation, scale, radius_m, sweep_envelope, tags })
}

fn parse_material(
    prim: &UsdPrim,
    tex_by_idx: &mut BTreeMap<usize, TextureIR>,
    max_textures: usize,
) -> Result<MaterialSlotIR, CodecError> {
    let cd = prim.meta.get("customData").and_then(UsdVal::as_dict);
    let mut mat = MaterialSlotIR {
        name: cd
            .and_then(|d| d.get("specula:name"))
            .and_then(UsdVal::as_str)
            .unwrap_or(&prim.name)
            .to_owned(),
        ..MaterialSlotIR::default()
    };
    if let Some(d) = cd {
        if let Some(ds) = d.get("double_sided").and_then(UsdVal::as_bool) {
            mat.double_sided = ds;
        }
        if let Some(es) = d.get("emissive_strength").and_then(UsdVal::as_f32) {
            mat.emissive_strength = es;
        }
        if let Some(sf) = d.get("specular_factor").and_then(UsdVal::as_f32) {
            mat.specular_factor = sf;
        }
        if let Some(am) = d.get("alpha_mode").and_then(UsdVal::as_str) {
            mat.alpha_mode = match am {
                "mask" => AlphaModeIR::Mask {
                    cutoff: d.get("alpha_cutoff").and_then(UsdVal::as_f32).unwrap_or(0.5),
                },
                "blend" => AlphaModeIR::Blend,
                _ => AlphaModeIR::Opaque,
            };
        }
        if let Some(ex) = d.get("extra").and_then(UsdVal::as_dict) {
            for (k, v) in ex {
                mat.extra.insert(k.clone(), usd_to_meta(v));
            }
        }
    }

    for sh in &prim.children {
        if sh.type_name != "Shader" {
            continue;
        }
        let info_id =
            sh.props.get("info:id").and_then(|p| p.as_ref()).and_then(UsdVal::as_str).unwrap_or("");
        if info_id == "UsdPreviewSurface" {
            if let Some(c) =
                sh.props.get("inputs:diffuseColor").and_then(|p| p.as_ref()).and_then(parse_vec3_opt)
            {
                mat.base_color_factor[0] = c[0];
                mat.base_color_factor[1] = c[1];
                mat.base_color_factor[2] = c[2];
            }
            if let Some(o) =
                sh.props.get("inputs:opacity").and_then(|p| p.as_ref()).and_then(UsdVal::as_f32)
            {
                mat.base_color_factor[3] = o;
            }
            if let Some(m) =
                sh.props.get("inputs:metallic").and_then(|p| p.as_ref()).and_then(UsdVal::as_f32)
            {
                mat.metallic_factor = m;
            }
            if let Some(r) =
                sh.props.get("inputs:roughness").and_then(|p| p.as_ref()).and_then(UsdVal::as_f32)
            {
                mat.roughness_factor = r;
            }
            if let Some(e) =
                sh.props.get("inputs:emissiveColor").and_then(|p| p.as_ref()).and_then(parse_vec3_opt)
            {
                mat.emissive_factor = e;
            }
            if let Some(th) = sh
                .props
                .get("inputs:opacityThreshold")
                .and_then(|p| p.as_ref())
                .and_then(UsdVal::as_f32)
            {
                mat.alpha_mode = AlphaModeIR::Mask { cutoff: th };
            }
        } else if info_id == "UsdUVTexture" {
            let tidx = sh
                .props
                .get("specula:textureIndex")
                .and_then(|p| p.as_ref())
                .and_then(UsdVal::as_i64)
                .and_then(|i| usize::try_from(i).ok())
                .unwrap_or(tex_by_idx.len());
            if tidx >= max_textures {
                return Err(CodecError::limit_exceeded(
                    "textures",
                    format!("texture index {tidx} exceeds limit {max_textures}"),
                ));
            }
            let cs = match sh
                .props
                .get("inputs:sourceColorSpace")
                .and_then(|p| p.as_ref())
                .and_then(UsdVal::as_str)
            {
                Some("raw") => TextureColorSpace::Linear,
                _ => TextureColorSpace::Srgb,
            };
            let tex = TextureIR {
                name: sh
                    .props
                    .get("specula:name")
                    .and_then(|p| p.as_ref())
                    .and_then(UsdVal::as_str)
                    .unwrap_or(&sh.name)
                    .to_owned(),
                width: sh
                    .props
                    .get("specula:width")
                    .and_then(|p| p.as_ref())
                    .and_then(UsdVal::as_i64)
                    .and_then(|i| u32::try_from(i).ok())
                    .unwrap_or(0),
                height: sh
                    .props
                    .get("specula:height")
                    .and_then(|p| p.as_ref())
                    .and_then(UsdVal::as_i64)
                    .and_then(|i| u32::try_from(i).ok())
                    .unwrap_or(0),
                color_space: cs,
                semantic: parse_texture_semantic(
                    sh.props
                        .get("specula:semantic")
                        .and_then(|p| p.as_ref())
                        .and_then(UsdVal::as_str)
                        .unwrap_or("custom"),
                ),
                rgba8: Vec::new(),
                uri: sh
                    .props
                    .get("inputs:file")
                    .and_then(|p| p.as_ref())
                    .and_then(UsdVal::as_str)
                    .map(str::to_owned),
            };
            tex_by_idx.entry(tidx).or_insert(tex);
            match sh.name.as_str() {
                "Tex_BaseColor" => mat.base_color_texture = Some(tidx),
                "Tex_Normal" => mat.normal_texture = Some(tidx),
                "Tex_MetallicRoughness" => mat.metallic_roughness_texture = Some(tidx),
                "Tex_Occlusion" => mat.occlusion_texture = Some(tidx),
                "Tex_Emissive" => mat.emissive_texture = Some(tidx),
                _ => {}
            }
        }
    }

    Ok(mat)
}

fn apply_faction_variant(
    prim: &UsdPrim,
    faction_key: &str,
    mat_ident_to_idx: &BTreeMap<String, usize>,
    materials: &mut [MaterialSlotIR],
) {
    if let Some(cd) = prim.meta.get("customData").and_then(UsdVal::as_dict) {
        if let Some(target) = cd.get("specula:swapTarget").and_then(UsdVal::as_str) {
            let mat_idx = mat_ident_to_idx
                .get(&prim.name)
                .or_else(|| mat_ident_to_idx.get(&sanitize_usd_ident(&prim.name, "Material")))
                .copied();
            if let Some(idx) = mat_idx {
                let label = cd
                    .get("specula:swapLabel")
                    .and_then(UsdVal::as_str)
                    .map(str::to_owned);
                let mut tags = BTreeMap::new();
                if let Some(tdict) = cd.get("specula:swapTags").and_then(UsdVal::as_dict) {
                    for (k, v) in tdict {
                        if let Some(s) = v.as_str() {
                            tags.insert(k.clone(), s.to_owned());
                        }
                    }
                }
                materials[idx].material_swaps.insert(
                    faction_key.to_owned(),
                    MaterialSwapRef {
                        target_material: target.to_owned(),
                        label,
                        tags,
                    },
                );
            }
        }
    }
    for ch in &prim.children {
        apply_faction_variant(ch, faction_key, mat_ident_to_idx, materials);
    }
}

fn parse_collider(
    prim: &UsdPrim,
    limits: &specula_asset_ir::codec::CodecLimits,
) -> Result<Option<ColliderIR>, CodecError> {
    let kind = prim
        .props
        .get("specula:colliderKind")
        .and_then(|p| p.as_ref())
        .and_then(UsdVal::as_str)
        .unwrap_or("");
    match kind {
        "aabb" => {
            let min = prim
                .props
                .get("specula:min")
                .and_then(|p| p.as_ref())
                .and_then(parse_vec3_opt)
                .unwrap_or([0.0; 3]);
            let max = prim
                .props
                .get("specula:max")
                .and_then(|p| p.as_ref())
                .and_then(parse_vec3_opt)
                .unwrap_or([0.0; 3]);
            Ok(Some(ColliderIR::Aabb { min, max }))
        }
        "capsule" => {
            let a = prim
                .props
                .get("specula:a")
                .and_then(|p| p.as_ref())
                .and_then(parse_vec3_opt)
                .unwrap_or([0.0; 3]);
            let b = prim
                .props
                .get("specula:b")
                .and_then(|p| p.as_ref())
                .and_then(parse_vec3_opt)
                .unwrap_or([0.0; 3]);
            let radius = prim
                .props
                .get("specula:radius")
                .or_else(|| prim.props.get("radius"))
                .and_then(|p| p.as_ref())
                .and_then(UsdVal::as_f32)
                .unwrap_or(0.0);
            Ok(Some(ColliderIR::Capsule { a, b, radius }))
        }
        "convex_hull" | "triangle_mesh" => {
            let dummy = BTreeMap::new();
            let geom = parse_mesh(prim, &dummy, &dummy, limits, &[])?;
            if kind == "convex_hull" {
                Ok(Some(ColliderIR::ConvexHull {
                    points: geom.positions,
                    indices: geom.indices,
                }))
            } else {
                Ok(Some(ColliderIR::TriangleMesh {
                    positions: geom.positions,
                    indices: geom.indices,
                }))
            }
        }
        _ => Ok(None),
    }
}

const IDENTITY_MAT16: [f32; 16] = [
    1.0, 0.0, 0.0, 0.0, 0.0, 1.0, 0.0, 0.0, 0.0, 0.0, 1.0, 0.0, 0.0, 0.0, 0.0, 1.0,
];

fn usd_to_meta(val: &UsdVal) -> MetaValue {
    match val {
        UsdVal::Bool(b) => MetaValue::Bool(*b),
        UsdVal::Int(i) => MetaValue::Int(*i),
        UsdVal::Float(f) => MetaValue::Float(*f),
        UsdVal::Str(s) | UsdVal::Asset(s) | UsdVal::Ident(s) | UsdVal::Ref(s) => {
            MetaValue::Str(s.clone())
        }
        UsdVal::Array(a) | UsdVal::Tuple(a) => {
            MetaValue::Array(a.iter().map(usd_to_meta).collect())
        }
        UsdVal::Dict(m) => MetaValue::Map(m.iter().map(|(k, v)| (k.clone(), usd_to_meta(v))).collect()),
    }
}

fn read_u16(val: &UsdVal) -> Result<u16, CodecError> {
    let i = val
        .as_i64()
        .ok_or_else(|| CodecError::invalid_data("skin.joints", "joint index must be an integer"))?;
    u16::try_from(i).map_err(|_| {
        CodecError::invalid_data("skin.joints", format!("joint index {i} out of u16 range"))
    })
}

fn read_f32(val: &UsdVal, path: &str) -> Result<f32, CodecError> {
    let f = val.as_f32().ok_or_else(|| CodecError::invalid_data(path, "expected numeric value"))?;
    if !f.is_finite() {
        return Err(CodecError::invalid_data(path, "non-finite float value"));
    }
    Ok(f)
}

fn parse_vec2_opt(val: &UsdVal) -> Option<[f32; 2]> {
    let t = val.as_tuple().or_else(|| val.as_array())?;
    if t.len() != 2 {
        return None;
    }
    Some([t[0].as_f32()?, t[1].as_f32()?])
}

fn parse_vec3_opt(val: &UsdVal) -> Option<[f32; 3]> {
    let t = val.as_tuple().or_else(|| val.as_array())?;
    if t.len() != 3 {
        return None;
    }
    Some([t[0].as_f32()?, t[1].as_f32()?, t[2].as_f32()?])
}

fn parse_vec4_opt(val: &UsdVal) -> Option<[f32; 4]> {
    let t = val.as_tuple().or_else(|| val.as_array())?;
    if t.len() != 4 {
        return None;
    }
    Some([t[0].as_f32()?, t[1].as_f32()?, t[2].as_f32()?, t[3].as_f32()?])
}

fn parse_vec2_array(arr: &[UsdVal], path: &str) -> Result<Vec<[f32; 2]>, CodecError> {
    let mut out = Vec::with_capacity(arr.len());
    for v in arr {
        let pair = parse_vec2_opt(v)
            .ok_or_else(|| CodecError::invalid_data(path, "expected 2-float tuple"))?;
        out.push(pair);
    }
    Ok(out)
}

fn parse_vec3_array(arr: &[UsdVal], path: &str) -> Result<Vec<[f32; 3]>, CodecError> {
    let mut out = Vec::with_capacity(arr.len());
    for v in arr {
        let tri = parse_vec3_opt(v)
            .ok_or_else(|| CodecError::invalid_data(path, "expected 3-float tuple"))?;
        out.push(tri);
    }
    Ok(out)
}

fn parse_vec4_array(arr: &[UsdVal], path: &str) -> Result<Vec<[f32; 4]>, CodecError> {
    let mut out = Vec::with_capacity(arr.len());
    for v in arr {
        let quad = parse_vec4_opt(v)
            .ok_or_else(|| CodecError::invalid_data(path, "expected 4-float tuple"))?;
        out.push(quad);
    }
    Ok(out)
}

fn parse_mat16_array(arr: &[UsdVal]) -> Result<Vec<[f32; 16]>, CodecError> {
    let mut out = Vec::with_capacity(arr.len());
    for v in arr {
        let rows = v
            .as_tuple()
            .ok_or_else(|| CodecError::invalid_data("skeleton.matrix4d", "expected 4-row tuple"))?;
        if rows.len() != 4 {
            return Err(CodecError::invalid_data("skeleton.matrix4d", "matrix4d must have 4 rows"));
        }
        let mut m = [0.0f32; 16];
        for (r, rv) in rows.iter().enumerate() {
            let cols = rv.as_tuple().ok_or_else(|| {
                CodecError::invalid_data("skeleton.matrix4d", "matrix4d row must be a 4-tuple")
            })?;
            if cols.len() != 4 {
                return Err(CodecError::invalid_data(
                    "skeleton.matrix4d",
                    "matrix4d row must have 4 elements",
                ));
            }
            for (c, cv) in cols.iter().enumerate() {
                m[r * 4 + c] = read_f32(cv, "skeleton.matrix4d")?;
            }
        }
        out.push(m);
    }
    Ok(out)
}
