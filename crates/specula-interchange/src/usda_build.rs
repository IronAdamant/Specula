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

    // Stage unit scale (`metersPerUnit`, default 1.0).
    let meters_per_unit = match stage.meta.get("metersPerUnit") {
        Some(val) => {
            let mpu = val.as_f64().ok_or_else(|| {
                CodecError::invalid_data("usda.metersPerUnit", "metersPerUnit must be numeric")
            })?;
            if !mpu.is_finite() || mpu <= 0.0 {
                return Err(CodecError::invalid_data(
                    "usda.metersPerUnit",
                    format!("metersPerUnit must be finite and positive, got {mpu}"),
                ));
            }
            mpu
        }
        None => 1.0,
    };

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
                asset.lod_ratios.push(read_f32(r, "customLayerData.specula_lod_ratios")?);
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

    if (meters_per_unit - 1.0).abs() > 1e-12 {
        apply_meters_per_unit(&mut asset, meters_per_unit)?;
    }

    Ok((asset, warnings))
}

fn scale_f32_mpu(v: f32, mpu: f64, path: &str) -> Result<f32, CodecError> {
    let scaled = (f64::from(v) * mpu) as f32;
    if !scaled.is_finite() {
        return Err(CodecError::invalid_data(path, "metersPerUnit scaling overflowed f32"));
    }
    Ok(scaled)
}

fn scale_v3_mpu(v: [f32; 3], mpu: f64, path: &str) -> Result<[f32; 3], CodecError> {
    Ok([
        scale_f32_mpu(v[0], mpu, path)?,
        scale_f32_mpu(v[1], mpu, path)?,
        scale_f32_mpu(v[2], mpu, path)?,
    ])
}

fn apply_meters_per_unit(asset: &mut AssetIR, mpu: f64) -> Result<(), CodecError> {
    for p in &mut asset.geometry.positions {
        *p = scale_v3_mpu(*p, mpu, "geometry.positions")?;
    }
    for (li, lod) in asset.lods.iter_mut().enumerate() {
        let path = format!("lods[{li}].positions");
        for p in &mut lod.positions {
            *p = scale_v3_mpu(*p, mpu, &path)?;
        }
    }
    if let Some(skel) = &mut asset.skeleton {
        for j in &mut skel.joints {
            j.bind_translation = scale_v3_mpu(j.bind_translation, mpu, "skeleton.bind_translation")?;
            if let Some(tail) = &mut j.tail_hint {
                *tail = scale_v3_mpu(*tail, mpu, "skeleton.tail_hint")?;
            }
            j.inverse_bind_matrix[12] =
                scale_f32_mpu(j.inverse_bind_matrix[12], mpu, "skeleton.inverse_bind_matrix")?;
            j.inverse_bind_matrix[13] =
                scale_f32_mpu(j.inverse_bind_matrix[13], mpu, "skeleton.inverse_bind_matrix")?;
            j.inverse_bind_matrix[14] =
                scale_f32_mpu(j.inverse_bind_matrix[14], mpu, "skeleton.inverse_bind_matrix")?;
        }
    }
    for s in &mut asset.sockets {
        s.position = scale_v3_mpu(s.position, mpu, "sockets.position")?;
        s.radius_m = scale_f32_mpu(s.radius_m, mpu, "sockets.radius_m")?;
        if let Some(env) = &mut s.sweep_envelope {
            env.swept_radius_m = scale_f32_mpu(env.swept_radius_m, mpu, "sockets.sweep_envelope")?;
        }
    }
    for c in &mut asset.colliders {
        match c {
            ColliderIR::Aabb { min, max } => {
                *min = scale_v3_mpu(*min, mpu, "colliders.aabb.min")?;
                *max = scale_v3_mpu(*max, mpu, "colliders.aabb.max")?;
            }
            ColliderIR::Capsule { a, b, radius } => {
                *a = scale_v3_mpu(*a, mpu, "colliders.capsule.a")?;
                *b = scale_v3_mpu(*b, mpu, "colliders.capsule.b")?;
                *radius = scale_f32_mpu(*radius, mpu, "colliders.capsule.radius")?;
            }
            ColliderIR::ConvexHull { points, .. } => {
                for p in points {
                    *p = scale_v3_mpu(*p, mpu, "colliders.convex_hull.points")?;
                }
            }
            ColliderIR::TriangleMesh { positions, .. } => {
                for p in positions {
                    *p = scale_v3_mpu(*p, mpu, "colliders.triangle_mesh.positions")?;
                }
            }
        }
    }
    Ok(())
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
        let joint_u16 = u16::try_from(i).map_err(|_| {
            CodecError::limit_exceeded("skeleton.joints", format!("joint index {i} exceeds u16 limit"))
        })?;
        let path = jval
            .as_str()
            .ok_or_else(|| CodecError::invalid_data("skeleton.joints", "joint entry must be a token/string"))?;
        let leaf = path.rsplit('/').next().unwrap_or(path);
        let parent_from_path = path.rsplit_once('/').and_then(|(p, _)| path_to_idx.get(p).copied());
        path_to_idx.insert(path.to_owned(), joint_u16);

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
                parent = match u16::try_from(p) {
                    Ok(pu) if usize::from(pu) < i => Some(pu),
                    _ => None,
                };
            }
            if let Some(arr) = entry.get("inverse_bind_matrix").and_then(UsdVal::as_array) {
                if arr.len() != 16 {
                    return Err(CodecError::invalid_data(
                        "skeleton.inverse_bind_matrix",
                        format!("expected 16 floats, got {}", arr.len()),
                    ));
                }
                for (k, v) in arr.iter().enumerate() {
                    ibm[k] = read_f32(v, "skeleton.inverse_bind_matrix")?;
                }
            }
            if let Some(v) = entry.get("bind_translation") {
                bt = parse_vec3_req(v, "skeleton.bind_translation")?;
            }
            if let Some(v) = entry.get("bind_rotation") {
                br = parse_vec4_req(v, "skeleton.bind_rotation")?;
            }
            if let Some(v) = entry.get("bind_scale") {
                bs = parse_vec3_req(v, "skeleton.bind_scale")?;
            }
            if let Some(v) = entry.get("tail_hint") {
                tail_hint = Some(parse_vec3_req(v, "skeleton.tail_hint")?);
            }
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
        let count = usize::try_from(count_i).map_err(|_| {
            CodecError::invalid_data("mesh.faceVertexCounts", format!("face {fi} count overflow"))
        })?;
        let next_cursor = cursor.checked_add(count).ok_or_else(|| {
            CodecError::invalid_data("mesh.faceVertexIndices", format!("face {fi} index cursor overflow"))
        })?;
        if next_cursor > fvi_arr.len() {
            return Err(CodecError::invalid_data(
                "mesh.faceVertexIndices",
                format!("face {fi} overruns faceVertexIndices ({next_cursor} > {})", fvi_arr.len()),
            ));
        }
        let start_idx = u32::try_from(indices.len()).map_err(|_| {
            CodecError::limit_exceeded("mesh.faceVertexIndices", "index buffer exceeds u32")
        })?;
        let read_idx = |pos: usize| -> Result<u32, CodecError> {
            let raw = fvi_arr[pos].as_i64().ok_or_else(|| {
                CodecError::invalid_data("mesh.faceVertexIndices", "face vertex index not integer")
            })?;
            let idx_usize = usize::try_from(raw).map_err(|_| {
                CodecError::invalid_data(
                    "mesh.faceVertexIndices",
                    format!("face vertex index {raw} negative or out of range"),
                )
            })?;
            if idx_usize >= vcount {
                return Err(CodecError::invalid_data(
                    "mesh.faceVertexIndices",
                    format!("face vertex index {raw} out of bounds for {vcount} vertices"),
                ));
            }
            u32::try_from(idx_usize).map_err(|_| {
                CodecError::invalid_data("mesh.faceVertexIndices", "vertex index exceeds u32")
            })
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
        let end_idx = u32::try_from(indices.len()).map_err(|_| {
            CodecError::limit_exceeded("mesh.faceVertexIndices", "index buffer exceeds u32")
        })?;
        face_tri_ranges.push((start_idx, end_idx));
        cursor = next_cursor;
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
            let mut out_colors = Vec::with_capacity(rgb.len());
            for (i, c) in rgb.into_iter().enumerate() {
                let a = match opacities.and_then(|op| op.get(i)) {
                    Some(v) => read_f32(v, "mesh.primvars:displayOpacity")?,
                    None => 1.0,
                };
                out_colors.push([c[0], c[1], c[2], a]);
            }
            out_colors
        }
        _ => Vec::new(),
    };

    // Skinning primvars (`elementSize` 4 or 8).
    let skin = parse_skin_weights(prim, vcount)?;

    // GeomSubsets -> SubmeshIR list (reordering faces contiguously when subsets are non-contiguous/unsorted).
    struct RawSubset {
        name: String,
        mat_idx: usize,
        zone_bit: Option<u8>,
        faces: Vec<usize>,
    }
    let mut raw_subsets: Vec<RawSubset> = Vec::new();
    for child in &prim.children {
        if child.type_name != "GeomSubset" {
            continue;
        }
        if raw_subsets.len() >= limits.max_submeshes {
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
            let mut faces = Vec::with_capacity(farr.len());
            for fv in farr {
                let raw = fv.as_i64().ok_or_else(|| {
                    CodecError::invalid_data("mesh.GeomSubset.indices", "GeomSubset face index not integer")
                })?;
                let fi = usize::try_from(raw).map_err(|_| {
                    CodecError::invalid_data(
                        "mesh.GeomSubset.indices",
                        format!("GeomSubset face index {raw} negative"),
                    )
                })?;
                if fi >= face_tri_ranges.len() {
                    return Err(CodecError::invalid_data(
                        "mesh.GeomSubset.indices",
                        format!(
                            "GeomSubset face index {fi} out of bounds ({})",
                            face_tri_ranges.len()
                        ),
                    ));
                }
                faces.push(fi);
            }
            if !faces.is_empty() {
                raw_subsets.push(RawSubset { name, mat_idx, zone_bit, faces });
            }
        }
    }

    let mut submeshes = Vec::new();
    if !raw_subsets.is_empty() {
        // Fast path: check if subsets are already strictly contiguous ascending disjoint slices.
        let mut already_contiguous = true;
        let mut expected_next = 0usize;
        for rs in &raw_subsets {
            if rs.faces[0] != expected_next {
                already_contiguous = false;
                break;
            }
            for (k, &fi) in rs.faces.iter().enumerate() {
                if fi != expected_next + k {
                    already_contiguous = false;
                    break;
                }
            }
            if !already_contiguous {
                break;
            }
            expected_next += rs.faces.len();
        }
        if already_contiguous && expected_next == face_tri_ranges.len() {
            for rs in raw_subsets {
                let first_index = face_tri_ranges[*rs.faces.first().unwrap()].0;
                let end_index = face_tri_ranges[*rs.faces.last().unwrap()].1;
                submeshes.push(SubmeshIR {
                    name: rs.name,
                    material_index: rs.mat_idx,
                    first_index,
                    index_count: end_index.saturating_sub(first_index),
                    zone_bit: rs.zone_bit,
                });
            }
        } else {
            // General path: group each GeomSubset's faces contiguously into a rebuilt index buffer.
            let mut new_indices: Vec<u32> = Vec::with_capacity(indices.len());
            let mut assigned = vec![false; face_tri_ranges.len()];
            for rs in raw_subsets {
                let first_index = u32::try_from(new_indices.len()).map_err(|_| {
                    CodecError::limit_exceeded("mesh.faceVertexIndices", "index buffer exceeds u32")
                })?;
                for fi in rs.faces {
                    if assigned[fi] {
                        continue;
                    }
                    assigned[fi] = true;
                    let (s, e) = face_tri_ranges[fi];
                    new_indices.extend_from_slice(&indices[s as usize..e as usize]);
                }
                let end_index = u32::try_from(new_indices.len()).map_err(|_| {
                    CodecError::limit_exceeded("mesh.faceVertexIndices", "index buffer exceeds u32")
                })?;
                if end_index > first_index {
                    submeshes.push(SubmeshIR {
                        name: rs.name,
                        material_index: rs.mat_idx,
                        first_index,
                        index_count: end_index - first_index,
                        zone_bit: rs.zone_bit,
                    });
                }
            }
            // Append any faces not covered by any GeomSubset so no geometry is lost.
            let rem_start = u32::try_from(new_indices.len()).map_err(|_| {
                CodecError::limit_exceeded("mesh.faceVertexIndices", "index buffer exceeds u32")
            })?;
            for (fi, &is_assigned) in assigned.iter().enumerate() {
                if !is_assigned {
                    let (s, e) = face_tri_ranges[fi];
                    new_indices.extend_from_slice(&indices[s as usize..e as usize]);
                }
            }
            let rem_end = u32::try_from(new_indices.len()).map_err(|_| {
                CodecError::limit_exceeded("mesh.faceVertexIndices", "index buffer exceeds u32")
            })?;
            if rem_end > rem_start {
                if submeshes.len() >= limits.max_submeshes {
                    return Err(CodecError::limit_exceeded(
                        "mesh.submeshes",
                        format!("submesh count exceeds limit {}", limits.max_submeshes),
                    ));
                }
                submeshes.push(SubmeshIR {
                    name: prim.name.clone(),
                    material_index: 0,
                    first_index: rem_start,
                    index_count: rem_end - rem_start,
                    zone_bit: None,
                });
            }
            indices = new_indices;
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
    let position = match prim.props.get("xformOp:translate").and_then(|p| p.as_ref()) {
        Some(v) => parse_vec3_req(v, "socket.xformOp:translate")?,
        None => [0.0, 0.0, 0.0],
    };
    // OpenUSD quatf stores (real, i, j, k) = (w, x, y, z) -> convert to Specula [x, y, z, w].
    let rotation = match prim.props.get("xformOp:orient").and_then(|p| p.as_ref()) {
        Some(v) => {
            let q = parse_vec4_req(v, "socket.xformOp:orient")?;
            [q[1], q[2], q[3], q[0]]
        }
        None => [0.0, 0.0, 0.0, 1.0],
    };
    let scale = match prim.props.get("xformOp:scale").and_then(|p| p.as_ref()) {
        Some(v) => parse_vec3_req(v, "socket.xformOp:scale")?,
        None => [1.0, 1.0, 1.0],
    };
    let radius_m = match cd.and_then(|d| d.get("radius_m")) {
        Some(v) => read_f32(v, "socket.radius_m")?,
        None => 0.0,
    };

    let sweep_envelope = match cd.and_then(|d| d.get("sweep_envelope")).and_then(UsdVal::as_dict) {
        Some(env) => {
            let pitch = match env.get("pitch_deg") {
                Some(v) => parse_vec2_req(v, "socket.sweep_envelope.pitch_deg")?,
                None => return Err(CodecError::invalid_data("socket.sweep_envelope", "missing pitch_deg")),
            };
            let yaw = match env.get("yaw_deg") {
                Some(v) => parse_vec2_req(v, "socket.sweep_envelope.yaw_deg")?,
                None => return Err(CodecError::invalid_data("socket.sweep_envelope", "missing yaw_deg")),
            };
            let fold = match env.get("fold_deg") {
                Some(v) => parse_vec2_req(v, "socket.sweep_envelope.fold_deg")?,
                None => return Err(CodecError::invalid_data("socket.sweep_envelope", "missing fold_deg")),
            };
            let sr = match env.get("swept_radius_m") {
                Some(v) => read_f32(v, "socket.sweep_envelope.swept_radius_m")?,
                None => return Err(CodecError::invalid_data("socket.sweep_envelope", "missing swept_radius_m")),
            };
            Some(SweepEnvelope { pitch_deg: pitch, yaw_deg: yaw, fold_deg: fold, swept_radius_m: sr })
        }
        None => None,
    };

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
        if let Some(v) = d.get("emissive_strength") {
            mat.emissive_strength = read_f32(v, "material.emissive_strength")?;
        }
        if let Some(v) = d.get("specular_factor") {
            mat.specular_factor = read_f32(v, "material.specular_factor")?;
        }
        if let Some(am) = d.get("alpha_mode").and_then(UsdVal::as_str) {
            mat.alpha_mode = match am {
                "mask" => AlphaModeIR::Mask {
                    cutoff: match d.get("alpha_cutoff") {
                        Some(v) => read_f32(v, "material.alpha_cutoff")?,
                        None => 0.5,
                    },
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
            if let Some(v) = sh.props.get("inputs:diffuseColor").and_then(|p| p.as_ref()) {
                let c = parse_vec3_req(v, "material.inputs:diffuseColor")?;
                mat.base_color_factor[0] = c[0];
                mat.base_color_factor[1] = c[1];
                mat.base_color_factor[2] = c[2];
            }
            if let Some(v) = sh.props.get("inputs:opacity").and_then(|p| p.as_ref()) {
                mat.base_color_factor[3] = read_f32(v, "material.inputs:opacity")?;
            }
            if let Some(v) = sh.props.get("inputs:metallic").and_then(|p| p.as_ref()) {
                mat.metallic_factor = read_f32(v, "material.inputs:metallic")?;
            }
            if let Some(v) = sh.props.get("inputs:roughness").and_then(|p| p.as_ref()) {
                mat.roughness_factor = read_f32(v, "material.inputs:roughness")?;
            }
            if let Some(v) = sh.props.get("inputs:emissiveColor").and_then(|p| p.as_ref()) {
                mat.emissive_factor = parse_vec3_req(v, "material.inputs:emissiveColor")?;
            }
            if let Some(v) = sh.props.get("inputs:opacityThreshold").and_then(|p| p.as_ref()) {
                let th = read_f32(v, "material.inputs:opacityThreshold")?;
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
            let min = match prim.props.get("specula:min").and_then(|p| p.as_ref()) {
                Some(v) => parse_vec3_req(v, "collider.aabb.min")?,
                None => [0.0; 3],
            };
            let max = match prim.props.get("specula:max").and_then(|p| p.as_ref()) {
                Some(v) => parse_vec3_req(v, "collider.aabb.max")?,
                None => [0.0; 3],
            };
            Ok(Some(ColliderIR::Aabb { min, max }))
        }
        "capsule" => {
            let a = match prim.props.get("specula:a").and_then(|p| p.as_ref()) {
                Some(v) => parse_vec3_req(v, "collider.capsule.a")?,
                None => [0.0; 3],
            };
            let b = match prim.props.get("specula:b").and_then(|p| p.as_ref()) {
                Some(v) => parse_vec3_req(v, "collider.capsule.b")?,
                None => [0.0; 3],
            };
            let radius = match prim
                .props
                .get("specula:radius")
                .or_else(|| prim.props.get("radius"))
                .and_then(|p| p.as_ref())
            {
                Some(v) => read_f32(v, "collider.capsule.radius")?,
                None => 0.0,
            };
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
    let out = [t[0].as_f32()?, t[1].as_f32()?];
    out.iter().all(|v| v.is_finite()).then_some(out)
}

fn parse_vec3_opt(val: &UsdVal) -> Option<[f32; 3]> {
    let t = val.as_tuple().or_else(|| val.as_array())?;
    if t.len() != 3 {
        return None;
    }
    let out = [t[0].as_f32()?, t[1].as_f32()?, t[2].as_f32()?];
    out.iter().all(|v| v.is_finite()).then_some(out)
}

fn parse_vec4_opt(val: &UsdVal) -> Option<[f32; 4]> {
    let t = val.as_tuple().or_else(|| val.as_array())?;
    if t.len() != 4 {
        return None;
    }
    let out = [t[0].as_f32()?, t[1].as_f32()?, t[2].as_f32()?, t[3].as_f32()?];
    out.iter().all(|v| v.is_finite()).then_some(out)
}

fn parse_vec2_req(val: &UsdVal, path: &str) -> Result<[f32; 2], CodecError> {
    parse_vec2_opt(val).ok_or_else(|| CodecError::invalid_data(path, "expected finite 2-float tuple"))
}

fn parse_vec3_req(val: &UsdVal, path: &str) -> Result<[f32; 3], CodecError> {
    parse_vec3_opt(val).ok_or_else(|| CodecError::invalid_data(path, "expected finite 3-float tuple"))
}

fn parse_vec4_req(val: &UsdVal, path: &str) -> Result<[f32; 4], CodecError> {
    parse_vec4_opt(val).ok_or_else(|| CodecError::invalid_data(path, "expected finite 4-float tuple"))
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
