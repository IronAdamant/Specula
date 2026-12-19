//! Deterministic `#usda 1.0` serializer converting [`AssetIR`] into clean OpenUSD ASCII.

use std::collections::{BTreeMap, BTreeSet};
use std::fmt::Write as _;

use specula_asset_ir::codec::{CodecError, CodecWarning, ExportOptions};
use specula_asset_ir::ir::{
    AlphaModeIR, AssetIR, ColliderIR, CoordinateSystem, GeometryIR, MaterialSlotIR, MetaValue,
    SkeletonIR, SkinWeightsIR, SocketIR, TextureColorSpace,
};

use crate::usda::{
    affine_to_mat16, escape_usd_str, fmt_f32, fmt_f64, sanitize_usd_asset_path, sanitize_usd_ident,
    texture_semantic_str,
};

/// Serializes `asset` to deterministic `#usda 1.0` text along with any non-fatal export warnings.
pub(crate) fn write_usda(
    asset: &AssetIR,
    options: &ExportOptions,
) -> Result<(String, Vec<CodecWarning>), CodecError> {
    let mut warnings = Vec::new();
    let mut out = String::with_capacity(4096);

    let root_name = sanitize_usd_ident(&asset.id, "Asset");
    let up_axis = match asset.coordinate_system {
        CoordinateSystem::RightHandedYUpMeters => "Y",
        CoordinateSystem::RightHandedZUpMeters => "Z",
    };

    // Header + stage metadata.
    out.push_str("#usda 1.0\n(\n");
    let _ = writeln!(out, "    defaultPrim = {}", escape_usd_str(&root_name));
    out.push_str("    metersPerUnit = 1\n");
    let _ = writeln!(out, "    upAxis = {}", escape_usd_str(up_axis));

    let mut layer_data: BTreeMap<String, MetaValue> = BTreeMap::new();
    layer_data.insert("specula_asset_id".to_owned(), MetaValue::Str(asset.id.clone()));
    layer_data
        .insert("specula_asset_ir_version".to_owned(), MetaValue::Int(i64::from(asset.version)));
    if !asset.lod_ratios.is_empty() {
        let arr = asset.lod_ratios.iter().map(|&r| MetaValue::Float(f64::from(r))).collect();
        layer_data.insert("specula_lod_ratios".to_owned(), MetaValue::Array(arr));
    }
    if !asset.metadata.is_empty() {
        layer_data.insert("specula_metadata".to_owned(), MetaValue::Map(asset.metadata.clone()));
    }
    write_dict_entry(&mut out, 1, "customLayerData", &layer_data);
    out.push_str(")\n\n");

    // Precompute deterministic unique USD identifiers for materials.
    let mat_idents = unique_idents(asset.materials.iter().map(|m| m.name.as_str()), "Material");

    // Detect modular variant sets (`tier` from metadata, `faction` from material_swaps).
    let tier_info = extract_tier_variants(asset);
    let faction_keys = collect_faction_keys(asset);
    let active_faction = asset
        .metadata
        .get("faction")
        .and_then(|v| match v {
            MetaValue::Str(s) if !s.is_empty() => Some(s.clone()),
            _ => None,
        })
        .unwrap_or_else(|| "default".to_owned());

    let mut variant_sets: Vec<&str> = Vec::new();
    let mut active_variants: Vec<(&str, String)> = Vec::new();
    if let Some((ref active_tier, _)) = tier_info {
        variant_sets.push("tier");
        active_variants.push(("tier", active_tier.clone()));
    }
    if !faction_keys.is_empty() {
        variant_sets.push("faction");
        active_variants.push(("faction", active_faction.clone()));
    }

    // Root Xform prim.
    let _ = writeln!(out, "def Xform {} (", escape_usd_str(&root_name));
    out.push_str("    kind = \"component\"\n");
    if !active_variants.is_empty() {
        out.push_str("    variants = {\n");
        for (set_name, val) in &active_variants {
            let _ = writeln!(out, "        string {set_name} = {}", escape_usd_str(val));
        }
        out.push_str("    }\n");
    }
    if !variant_sets.is_empty() {
        let joined: Vec<String> = variant_sets.iter().map(|s| escape_usd_str(s)).collect();
        let _ = writeln!(out, "    prepend variantSets = [{}]", joined.join(", "));
    }
    out.push_str(")\n{\n");

    // Geometry + optional SkelRoot / Skeleton.
    let has_skeleton = asset.skeleton.as_ref().is_some_and(|s| !s.is_empty());
    if has_skeleton {
        let skel = asset.skeleton.as_ref().expect("checked non-empty");
        out.push_str("    def SkelRoot \"SkelRoot\"\n    {\n");
        write_skeleton(&mut out, 2, skel);
        let skel_path = format!("/{root_name}/SkelRoot/Skeleton");
        write_mesh(
            &mut out,
            2,
            "Mesh",
            &asset.geometry,
            &root_name,
            &mat_idents,
            Some(&skel_path),
        )?;
        out.push_str("    }\n");
    } else if !asset.geometry.positions.is_empty() || !asset.geometry.indices.is_empty() {
        write_mesh(&mut out, 1, "Mesh", &asset.geometry, &root_name, &mat_idents, None)?;
    }

    // Optional LOD meshes.
    if !asset.lods.is_empty() {
        out.push_str("\n    def Scope \"LODs\"\n    {\n");
        for (li, lod) in asset.lods.iter().enumerate() {
            let lod_name = format!("LOD{}", li + 1);
            write_mesh(&mut out, 2, &lod_name, lod, &root_name, &mat_idents, None)?;
        }
        out.push_str("    }\n");
    }

    // Named sockets (`def Xform "AP_*"`).
    if options.include_sockets && !asset.sockets.is_empty() {
        out.push_str("\n    def Scope \"Sockets\"\n    {\n");
        let sock_idents = unique_idents(asset.sockets.iter().map(|s| s.name.as_str()), "Socket");
        for (sock, ident) in asset.sockets.iter().zip(&sock_idents) {
            write_socket(&mut out, 2, ident, sock);
        }
        out.push_str("    }\n");
    }

    // PBR Materials (`UsdPreviewSurface`).
    if !asset.materials.is_empty() {
        let any_embedded_without_uri =
            asset.textures.iter().any(|t| !t.rgba8.is_empty() && t.uri.is_none());
        if any_embedded_without_uri {
            warnings.push(CodecWarning::new(
                "usda.embedded_textures_metadata_only",
                "textures",
                "ASCII .usda does not inline raw RGBA8 pixel buffers; texture metadata and slot wiring are preserved",
            ));
        }
        out.push_str("\n    def Scope \"Materials\"\n    {\n");
        for (mat, ident) in asset.materials.iter().zip(&mat_idents) {
            write_material(&mut out, 2, &root_name, ident, mat, asset);
        }
        out.push_str("    }\n");
    }

    // Collision volumes (`ColliderIR`).
    if options.include_colliders && !asset.colliders.is_empty() {
        out.push_str("\n    def Scope \"Colliders\"\n    {\n");
        for (ci, col) in asset.colliders.iter().enumerate() {
            write_collider(&mut out, 2, ci, col)?;
        }
        out.push_str("    }\n");
    }

    // Modular variantSet "tier".
    if let Some((_, ref tiers)) = tier_info {
        out.push_str("\n    variantSet \"tier\" = {\n");
        for tier in tiers {
            let _ = writeln!(out, "        {} {{", escape_usd_str(tier));
            let _ = writeln!(out, "            custom string specula:tier = {}", escape_usd_str(tier));
            out.push_str("        }\n");
        }
        out.push_str("    }\n");
    }

    // Modular variantSet "faction" generated from `MaterialSlotIR::material_swaps`.
    if !faction_keys.is_empty() {
        out.push_str("\n    variantSet \"faction\" = {\n");
        out.push_str("        \"default\" {\n");
        out.push_str("        }\n");
        for key in &faction_keys {
            let _ = writeln!(out, "        {} {{", escape_usd_str(key));
            out.push_str("            over \"Materials\"\n            {\n");
            for (mat, ident) in asset.materials.iter().zip(&mat_idents) {
                if let Some(swap) = mat.material_swaps.get(key) {
                    let _ = writeln!(out, "                over {} (", escape_usd_str(ident));
                    out.push_str("                    customData = {\n");
                    let _ = writeln!(
                        out,
                        "                        string specula:swapTarget = {}",
                        escape_usd_str(&swap.target_material)
                    );
                    if let Some(label) = &swap.label {
                        let _ = writeln!(
                            out,
                            "                        string specula:swapLabel = {}",
                            escape_usd_str(label)
                        );
                    }
                    if !swap.tags.is_empty() {
                        out.push_str("                        dictionary specula:swapTags = {\n");
                        for (tk, tv) in &swap.tags {
                            let _ = writeln!(
                                out,
                                "                            string {} = {}",
                                escape_usd_str(tk),
                                escape_usd_str(tv)
                            );
                        }
                        out.push_str("                        }\n");
                    }
                    out.push_str("                    }\n");
                    out.push_str("                )\n                {\n                }\n");
                }
            }
            out.push_str("            }\n");
            out.push_str("        }\n");
        }
        out.push_str("    }\n");
    }

    out.push_str("}\n");
    Ok((out, warnings))
}

fn unique_idents<'a>(names: impl Iterator<Item = &'a str>, fallback: &str) -> Vec<String> {
    let mut used: BTreeSet<String> = BTreeSet::new();
    let mut out = Vec::new();
    for raw in names {
        let base = sanitize_usd_ident(raw, fallback);
        if used.insert(base.clone()) {
            out.push(base);
        } else {
            let mut k = 1usize;
            loop {
                let candidate = format!("{base}_{k}");
                if used.insert(candidate.clone()) {
                    out.push(candidate);
                    break;
                }
                k += 1;
            }
        }
    }
    out
}

fn extract_tier_variants(asset: &AssetIR) -> Option<(String, Vec<String>)> {
    let mut set: BTreeSet<String> = BTreeSet::new();
    let mut active: Option<String> = None;
    if let Some(MetaValue::Str(s)) = asset.metadata.get("tier") {
        if !s.is_empty() {
            active = Some(s.clone());
            set.insert(s.clone());
        }
    }
    for key in ["tiers", "variant_tiers", "tier_variants"] {
        if let Some(MetaValue::Array(items)) = asset.metadata.get(key) {
            for item in items {
                if let MetaValue::Str(s) = item {
                    if !s.is_empty() {
                        set.insert(s.clone());
                    }
                }
            }
        }
    }
    if set.is_empty() {
        return None;
    }
    let list: Vec<String> = set.into_iter().collect();
    let chosen = active.unwrap_or_else(|| list[0].clone());
    Some((chosen, list))
}

fn collect_faction_keys(asset: &AssetIR) -> Vec<String> {
    let mut keys: BTreeSet<String> = BTreeSet::new();
    for m in &asset.materials {
        for k in m.material_swaps.keys() {
            keys.insert(k.clone());
        }
    }
    keys.into_iter().collect()
}

fn indent(out: &mut String, depth: usize) {
    for _ in 0..depth {
        out.push_str("    ");
    }
}

fn write_skeleton(out: &mut String, depth: usize, skel: &SkeletonIR) {
    indent(out, depth);
    out.push_str("def Skeleton \"Skeleton\"\n");
    indent(out, depth);
    out.push_str("{\n");

    // Build hierarchical joint paths matching OpenUSD Skel conventions.
    let mut paths: Vec<String> = Vec::with_capacity(skel.joints.len());
    for (i, j) in skel.joints.iter().enumerate() {
        let seg = sanitize_usd_ident(&j.name, "joint");
        let path = match j.parent {
            Some(p) if (p as usize) < i => format!("{}/{seg}", paths[p as usize]),
            _ => seg,
        };
        paths.push(path);
    }

    // Joints token array.
    indent(out, depth + 1);
    let toks: Vec<String> = paths.iter().map(|p| escape_usd_str(p)).collect();
    let _ = writeln!(out, "uniform token[] joints = [{}]", toks.join(", "));

    // World-space bindTransforms (derived from inverse(inverse_bind_matrix) when invertible).
    let worlds = skel.world_transforms();
    let bind_mats: Vec<[f32; 16]> = skel
        .joints
        .iter()
        .enumerate()
        .map(|(i, j)| {
            let inv = specula_anim::math::inverse(&crate::usda::mat16_to_affine(&j.inverse_bind_matrix));
            match inv {
                Some(w) => affine_to_mat16(&w),
                None => affine_to_mat16(&worlds[i]),
            }
        })
        .collect();
    let rest_mats: Vec<[f32; 16]> =
        skel.joints.iter().map(|j| affine_to_mat16(&j.bind_transform().to_affine())).collect();

    write_mat4d_array(out, depth + 1, "uniform matrix4d[] bindTransforms", &bind_mats);
    write_mat4d_array(out, depth + 1, "uniform matrix4d[] restTransforms", &rest_mats);

    // Lossless joint metadata (exact names, inverse_bind_matrix, tail_hint).
    let mut jmeta: BTreeMap<String, MetaValue> = BTreeMap::new();
    for (i, j) in skel.joints.iter().enumerate() {
        let mut entry = BTreeMap::new();
        entry.insert("name".to_owned(), MetaValue::Str(j.name.clone()));
        entry.insert(
            "parent".to_owned(),
            match j.parent {
                Some(p) => MetaValue::Int(i64::from(p)),
                None => MetaValue::Int(-1),
            },
        );
        entry.insert(
            "inverse_bind_matrix".to_owned(),
            MetaValue::Array(j.inverse_bind_matrix.iter().map(|&v| MetaValue::Float(f64::from(v))).collect()),
        );
        entry.insert(
            "bind_rotation".to_owned(),
            MetaValue::Array(j.bind_rotation.iter().map(|&v| MetaValue::Float(f64::from(v))).collect()),
        );
        entry.insert(
            "bind_translation".to_owned(),
            MetaValue::Array(j.bind_translation.iter().map(|&v| MetaValue::Float(f64::from(v))).collect()),
        );
        entry.insert(
            "bind_scale".to_owned(),
            MetaValue::Array(j.bind_scale.iter().map(|&v| MetaValue::Float(f64::from(v))).collect()),
        );
        if let Some(tail) = j.tail_hint {
            entry.insert(
                "tail_hint".to_owned(),
                MetaValue::Array(tail.iter().map(|&v| MetaValue::Float(f64::from(v))).collect()),
            );
        }
        jmeta.insert(format!("{i:04}"), MetaValue::Map(entry));
    }
    write_dict_entry(out, depth + 1, "custom dictionary specula:jointMeta", &jmeta);

    indent(out, depth);
    out.push_str("}\n");
}

fn write_mesh(
    out: &mut String,
    depth: usize,
    name: &str,
    geom: &GeometryIR,
    root_name: &str,
    mat_idents: &[String],
    skel_path: Option<&str>,
) -> Result<(), CodecError> {
    let mut schemas = Vec::new();
    if geom.skin.is_some() && skel_path.is_some() {
        schemas.push("\"SkelBindingAPI\"");
    }
    if !geom.submeshes.is_empty() && !mat_idents.is_empty() {
        schemas.push("\"MaterialBindingAPI\"");
    }

    indent(out, depth);
    if schemas.is_empty() {
        let _ = writeln!(out, "def Mesh {}", escape_usd_str(name));
    } else {
        let _ = writeln!(out, "def Mesh {} (", escape_usd_str(name));
        indent(out, depth + 1);
        let _ = writeln!(out, "prepend apiSchemas = [{}]", schemas.join(", "));
        indent(out, depth);
        out.push_str(")\n");
    }
    indent(out, depth);
    out.push_str("{\n");

    let tri_count = geom.indices.len() / 3;
    let face_counts: Vec<i64> = vec![3; tri_count];
    let face_indices: Vec<i64> = geom.indices[..tri_count * 3].iter().map(|&i| i64::from(i)).collect();

    write_vec3_array(out, depth + 1, "point3f[] points", &geom.positions);
    write_int_array(out, depth + 1, "int[] faceVertexCounts", &face_counts);
    write_int_array(out, depth + 1, "int[] faceVertexIndices", &face_indices);

    if !geom.normals.is_empty() {
        write_vec3_array(out, depth + 1, "normal3f[] normals", &geom.normals);
        indent(out, depth + 1);
        out.push_str("uniform token normals:interpolation = \"vertex\"\n");
    }

    for (ci, ch) in geom.uv_channels.iter().enumerate() {
        let attr = if ci == 0 {
            "texCoord2f[] primvars:st".to_owned()
        } else {
            format!("texCoord2f[] primvars:st{ci}")
        };
        let interp = if ci == 0 {
            "primvars:st:interpolation".to_owned()
        } else {
            format!("primvars:st{ci}:interpolation")
        };
        write_vec2_array(out, depth + 1, &attr, ch);
        indent(out, depth + 1);
        let _ = writeln!(out, "uniform token {interp} = \"vertex\"");
    }

    if !geom.tangents.is_empty() {
        write_vec4_array(out, depth + 1, "float4[] primvars:tangents", &geom.tangents);
        indent(out, depth + 1);
        out.push_str("uniform token primvars:tangents:interpolation = \"vertex\"\n");
    }

    if !geom.colors.is_empty() {
        let rgb: Vec<[f32; 3]> = geom.colors.iter().map(|c| [c[0], c[1], c[2]]).collect();
        write_vec3_array(out, depth + 1, "color3f[] primvars:displayColor", &rgb);
        indent(out, depth + 1);
        out.push_str("uniform token primvars:displayColor:interpolation = \"vertex\"\n");
        let has_alpha = geom.colors.iter().any(|c| (c[3] - 1.0).abs() > 1e-6);
        if has_alpha {
            let alphas: Vec<f32> = geom.colors.iter().map(|c| c[3]).collect();
            write_float_array(out, depth + 1, "float[] primvars:displayOpacity", &alphas);
            indent(out, depth + 1);
            out.push_str("uniform token primvars:displayOpacity:interpolation = \"vertex\"\n");
        }
    }

    if let Some(skin) = &geom.skin {
        let (elem_size, j_ints, w_floats) = match skin {
            SkinWeightsIR::Four { joints, weights } => (
                4,
                joints.iter().flatten().map(|&j| i64::from(j)).collect::<Vec<_>>(),
                weights.iter().flatten().copied().collect::<Vec<_>>(),
            ),
            SkinWeightsIR::Eight { joints, weights } => (
                8,
                joints.iter().flatten().map(|&j| i64::from(j)).collect::<Vec<_>>(),
                weights.iter().flatten().copied().collect::<Vec<_>>(),
            ),
        };
        write_int_array(out, depth + 1, "int[] primvars:skel:jointIndices", &j_ints);
        indent(out, depth + 1);
        let _ = writeln!(out, "int primvars:skel:jointIndices:elementSize = {elem_size}");
        indent(out, depth + 1);
        out.push_str("uniform token primvars:skel:jointIndices:interpolation = \"vertex\"\n");
        write_float_array(out, depth + 1, "float[] primvars:skel:jointWeights", &w_floats);
        indent(out, depth + 1);
        let _ = writeln!(out, "int primvars:skel:jointWeights:elementSize = {elem_size}");
        indent(out, depth + 1);
        out.push_str("uniform token primvars:skel:jointWeights:interpolation = \"vertex\"\n");
        if let Some(sp) = skel_path {
            indent(out, depth + 1);
            let _ = writeln!(out, "rel skel:skeleton = <{sp}>");
        }
    }

    // GeomSubsets per submesh material slot.
    let sub_idents = unique_idents(geom.submeshes.iter().map(|s| s.name.as_str()), "Subset");
    for (sub, ident) in geom.submeshes.iter().zip(&sub_idents) {
        let first_tri = (sub.first_index as usize) / 3;
        let end_tri = ((sub.first_index as usize).saturating_add(sub.index_count as usize) / 3)
            .min(tri_count);
        let face_list: Vec<i64> = (first_tri..end_tri).map(|t| t as i64).collect();
        indent(out, depth + 1);
        let _ = writeln!(out, "def GeomSubset {}", escape_usd_str(ident));
        indent(out, depth + 1);
        out.push_str("{\n");
        indent(out, depth + 2);
        out.push_str("uniform token elementType = \"face\"\n");
        indent(out, depth + 2);
        out.push_str("uniform token familyName = \"materialBind\"\n");
        indent(out, depth + 2);
        let _ = writeln!(out, "custom string specula:name = {}", escape_usd_str(&sub.name));
        indent(out, depth + 2);
        let _ = writeln!(out, "custom int specula:materialIndex = {}", sub.material_index);
        if let Some(z) = sub.zone_bit {
            indent(out, depth + 2);
            let _ = writeln!(out, "custom int specula:zoneBit = {z}");
        }
        write_int_array(out, depth + 2, "int[] indices", &face_list);
        if let Some(mat_ident) = mat_idents.get(sub.material_index) {
            indent(out, depth + 2);
            let _ = writeln!(out, "rel material:binding = </{root_name}/Materials/{mat_ident}>");
        }
        indent(out, depth + 1);
        out.push_str("}\n");
    }

    indent(out, depth);
    out.push_str("}\n");
    Ok(())
}

fn write_socket(out: &mut String, depth: usize, ident: &str, sock: &SocketIR) {
    indent(out, depth);
    let _ = writeln!(out, "def Xform {} (", escape_usd_str(ident));
    indent(out, depth + 1);
    out.push_str("customData = {\n");
    indent(out, depth + 2);
    let _ = writeln!(out, "string specula:name = {}", escape_usd_str(&sock.name));
    if let Some(pj) = &sock.parent_joint {
        indent(out, depth + 2);
        let _ = writeln!(out, "string specula:parentJoint = {}", escape_usd_str(pj));
    }
    indent(out, depth + 2);
    let _ = writeln!(out, "double radius_m = {}", fmt_f64(f64::from(sock.radius_m)));
    if let Some(env) = &sock.sweep_envelope {
        indent(out, depth + 2);
        out.push_str("dictionary sweep_envelope = {\n");
        indent(out, depth + 3);
        let _ = writeln!(
            out,
            "double2 pitch_deg = ({}, {})",
            fmt_f64(f64::from(env.pitch_deg[0])),
            fmt_f64(f64::from(env.pitch_deg[1]))
        );
        indent(out, depth + 3);
        let _ = writeln!(
            out,
            "double2 yaw_deg = ({}, {})",
            fmt_f64(f64::from(env.yaw_deg[0])),
            fmt_f64(f64::from(env.yaw_deg[1]))
        );
        indent(out, depth + 3);
        let _ = writeln!(
            out,
            "double2 fold_deg = ({}, {})",
            fmt_f64(f64::from(env.fold_deg[0])),
            fmt_f64(f64::from(env.fold_deg[1]))
        );
        indent(out, depth + 3);
        let _ = writeln!(out, "double swept_radius_m = {}", fmt_f64(f64::from(env.swept_radius_m)));
        indent(out, depth + 2);
        out.push_str("}\n");
    }
    if !sock.tags.is_empty() {
        indent(out, depth + 2);
        out.push_str("dictionary tags = {\n");
        for (k, v) in &sock.tags {
            indent(out, depth + 3);
            let _ = writeln!(out, "string {} = {}", escape_usd_str(k), escape_usd_str(v));
        }
        indent(out, depth + 2);
        out.push_str("}\n");
    }
    indent(out, depth + 1);
    out.push_str("}\n");
    indent(out, depth);
    out.push_str(")\n");
    indent(out, depth);
    out.push_str("{\n");

    indent(out, depth + 1);
    let _ = writeln!(
        out,
        "double3 xformOp:translate = ({}, {}, {})",
        fmt_f64(f64::from(sock.position[0])),
        fmt_f64(f64::from(sock.position[1])),
        fmt_f64(f64::from(sock.position[2]))
    );
    // OpenUSD quatf stores (real, i, j, k) = (w, x, y, z).
    indent(out, depth + 1);
    let _ = writeln!(
        out,
        "quatf xformOp:orient = ({}, {}, {}, {})",
        fmt_f32(sock.rotation[3]),
        fmt_f32(sock.rotation[0]),
        fmt_f32(sock.rotation[1]),
        fmt_f32(sock.rotation[2])
    );
    indent(out, depth + 1);
    let _ = writeln!(
        out,
        "float3 xformOp:scale = ({}, {}, {})",
        fmt_f32(sock.scale[0]),
        fmt_f32(sock.scale[1]),
        fmt_f32(sock.scale[2])
    );
    indent(out, depth + 1);
    out.push_str("uniform token[] xformOpOrder = [\"xformOp:translate\", \"xformOp:orient\", \"xformOp:scale\"]\n");
    indent(out, depth);
    out.push_str("}\n");
}

fn write_material(
    out: &mut String,
    depth: usize,
    root_name: &str,
    ident: &str,
    mat: &MaterialSlotIR,
    asset: &AssetIR,
) {
    indent(out, depth);
    let _ = writeln!(out, "def Material {} (", escape_usd_str(ident));
    indent(out, depth + 1);
    out.push_str("customData = {\n");
    indent(out, depth + 2);
    let _ = writeln!(out, "string specula:name = {}", escape_usd_str(&mat.name));
    indent(out, depth + 2);
    let _ = writeln!(out, "bool double_sided = {}", mat.double_sided);
    indent(out, depth + 2);
    let _ = writeln!(out, "double emissive_strength = {}", fmt_f64(f64::from(mat.emissive_strength)));
    indent(out, depth + 2);
    let _ = writeln!(out, "double specular_factor = {}", fmt_f64(f64::from(mat.specular_factor)));
    let alpha_tag = match mat.alpha_mode {
        AlphaModeIR::Opaque => "opaque",
        AlphaModeIR::Mask { .. } => "mask",
        AlphaModeIR::Blend => "blend",
    };
    indent(out, depth + 2);
    let _ = writeln!(out, "string alpha_mode = {}", escape_usd_str(alpha_tag));
    if let AlphaModeIR::Mask { cutoff } = mat.alpha_mode {
        indent(out, depth + 2);
        let _ = writeln!(out, "double alpha_cutoff = {}", fmt_f64(f64::from(cutoff)));
    }
    if !mat.extra.is_empty() {
        write_dict_entry(out, depth + 2, "dictionary extra", &mat.extra);
    }
    indent(out, depth + 1);
    out.push_str("}\n");
    indent(out, depth);
    out.push_str(")\n");
    indent(out, depth);
    out.push_str("{\n");

    let base_path = format!("/{root_name}/Materials/{ident}");
    indent(out, depth + 1);
    let _ = writeln!(
        out,
        "token outputs:surface.connect = <{base_path}/PreviewSurface.outputs:surface>"
    );

    indent(out, depth + 1);
    out.push_str("def Shader \"PreviewSurface\"\n");
    indent(out, depth + 1);
    out.push_str("{\n");
    indent(out, depth + 2);
    out.push_str("uniform token info:id = \"UsdPreviewSurface\"\n");
    if mat.base_color_texture.is_some() {
        indent(out, depth + 2);
        let _ = writeln!(
            out,
            "color3f inputs:diffuseColor.connect = <{base_path}/Tex_BaseColor.outputs:rgb>"
        );
    }
    indent(out, depth + 2);
    let _ = writeln!(
        out,
        "color3f inputs:diffuseColor = ({}, {}, {})",
        fmt_f32(mat.base_color_factor[0]),
        fmt_f32(mat.base_color_factor[1]),
        fmt_f32(mat.base_color_factor[2])
    );
    indent(out, depth + 2);
    let _ = writeln!(out, "float inputs:opacity = {}", fmt_f32(mat.base_color_factor[3]));
    indent(out, depth + 2);
    let _ = writeln!(out, "float inputs:metallic = {}", fmt_f32(mat.metallic_factor));
    indent(out, depth + 2);
    let _ = writeln!(out, "float inputs:roughness = {}", fmt_f32(mat.roughness_factor));
    indent(out, depth + 2);
    let _ = writeln!(
        out,
        "color3f inputs:emissiveColor = ({}, {}, {})",
        fmt_f32(mat.emissive_factor[0]),
        fmt_f32(mat.emissive_factor[1]),
        fmt_f32(mat.emissive_factor[2])
    );
    if let AlphaModeIR::Mask { cutoff } = mat.alpha_mode {
        indent(out, depth + 2);
        let _ = writeln!(out, "float inputs:opacityThreshold = {}", fmt_f32(cutoff));
    }
    if mat.normal_texture.is_some() {
        indent(out, depth + 2);
        let _ = writeln!(
            out,
            "normal3f inputs:normal.connect = <{base_path}/Tex_Normal.outputs:rgb>"
        );
    }
    if mat.metallic_roughness_texture.is_some() {
        indent(out, depth + 2);
        let _ = writeln!(
            out,
            "float inputs:roughness.connect = <{base_path}/Tex_MetallicRoughness.outputs:g>"
        );
    }
    if mat.occlusion_texture.is_some() {
        indent(out, depth + 2);
        let _ = writeln!(
            out,
            "float inputs:occlusion.connect = <{base_path}/Tex_Occlusion.outputs:r>"
        );
    }
    if mat.emissive_texture.is_some() {
        indent(out, depth + 2);
        let _ = writeln!(
            out,
            "color3f inputs:emissiveColor.connect = <{base_path}/Tex_Emissive.outputs:rgb>"
        );
    }
    indent(out, depth + 2);
    out.push_str("token outputs:surface\n");
    indent(out, depth + 1);
    out.push_str("}\n");

    let slots = [
        ("Tex_BaseColor", mat.base_color_texture),
        ("Tex_Normal", mat.normal_texture),
        ("Tex_MetallicRoughness", mat.metallic_roughness_texture),
        ("Tex_Occlusion", mat.occlusion_texture),
        ("Tex_Emissive", mat.emissive_texture),
    ];
    for (shader_name, tex_idx) in slots {
        if let Some(ti) = tex_idx {
            let tex = asset.textures.get(ti);
            indent(out, depth + 1);
            let _ = writeln!(out, "def Shader {}", escape_usd_str(shader_name));
            indent(out, depth + 1);
            out.push_str("{\n");
            indent(out, depth + 2);
            out.push_str("uniform token info:id = \"UsdUVTexture\"\n");
            indent(out, depth + 2);
            let _ = writeln!(out, "custom int specula:textureIndex = {ti}");
            if let Some(t) = tex {
                let path_str = t.uri.as_deref().unwrap_or("");
                if !path_str.is_empty() {
                    let safe_path = sanitize_usd_asset_path(path_str);
                    indent(out, depth + 2);
                    let _ = writeln!(out, "asset inputs:file = @{safe_path}@");
                }
                let cs = match t.color_space {
                    TextureColorSpace::Srgb => "sRGB",
                    TextureColorSpace::Linear => "raw",
                };
                indent(out, depth + 2);
                let _ = writeln!(out, "token inputs:sourceColorSpace = \"{cs}\"");
                indent(out, depth + 2);
                let _ = writeln!(out, "custom string specula:name = {}", escape_usd_str(&t.name));
                indent(out, depth + 2);
                let _ = writeln!(out, "custom int specula:width = {}", t.width);
                indent(out, depth + 2);
                let _ = writeln!(out, "custom int specula:height = {}", t.height);
                indent(out, depth + 2);
                let _ = writeln!(
                    out,
                    "custom string specula:semantic = {}",
                    escape_usd_str(texture_semantic_str(t.semantic))
                );
            }
            indent(out, depth + 2);
            out.push_str("float3 outputs:rgb\n");
            indent(out, depth + 2);
            out.push_str("float outputs:r\n");
            indent(out, depth + 2);
            out.push_str("float outputs:g\n");
            indent(out, depth + 1);
            out.push_str("}\n");
        }
    }

    indent(out, depth);
    out.push_str("}\n");
}

fn write_collider(
    out: &mut String,
    depth: usize,
    index: usize,
    col: &ColliderIR,
) -> Result<(), CodecError> {
    let name = format!("Collider_{index}");
    match col {
        ColliderIR::Aabb { min, max } => {
            indent(out, depth);
            let _ = writeln!(out, "def Cube {}", escape_usd_str(&name));
            indent(out, depth);
            out.push_str("{\n");
            indent(out, depth + 1);
            out.push_str("custom string specula:colliderKind = \"aabb\"\n");
            indent(out, depth + 1);
            out.push_str("double size = 1\n");
            let center = [
                0.5 * (f64::from(min[0]) + f64::from(max[0])),
                0.5 * (f64::from(min[1]) + f64::from(max[1])),
                0.5 * (f64::from(min[2]) + f64::from(max[2])),
            ];
            let extents = [
                (f64::from(max[0]) - f64::from(min[0])).abs(),
                (f64::from(max[1]) - f64::from(min[1])).abs(),
                (f64::from(max[2]) - f64::from(min[2])).abs(),
            ];
            indent(out, depth + 1);
            let _ = writeln!(
                out,
                "double3 xformOp:translate = ({}, {}, {})",
                fmt_f64(center[0]),
                fmt_f64(center[1]),
                fmt_f64(center[2])
            );
            indent(out, depth + 1);
            let _ = writeln!(
                out,
                "float3 xformOp:scale = ({}, {}, {})",
                fmt_f64(extents[0]),
                fmt_f64(extents[1]),
                fmt_f64(extents[2])
            );
            indent(out, depth + 1);
            out.push_str("uniform token[] xformOpOrder = [\"xformOp:translate\", \"xformOp:scale\"]\n");
            indent(out, depth + 1);
            let _ = writeln!(
                out,
                "custom float3 specula:min = ({}, {}, {})",
                fmt_f32(min[0]),
                fmt_f32(min[1]),
                fmt_f32(min[2])
            );
            indent(out, depth + 1);
            let _ = writeln!(
                out,
                "custom float3 specula:max = ({}, {}, {})",
                fmt_f32(max[0]),
                fmt_f32(max[1]),
                fmt_f32(max[2])
            );
            indent(out, depth);
            out.push_str("}\n");
        }
        ColliderIR::Capsule { a, b, radius } => {
            indent(out, depth);
            let _ = writeln!(out, "def Capsule {}", escape_usd_str(&name));
            indent(out, depth);
            out.push_str("{\n");
            indent(out, depth + 1);
            out.push_str("custom string specula:colliderKind = \"capsule\"\n");
            indent(out, depth + 1);
            let _ = writeln!(out, "double radius = {}", fmt_f64(f64::from(*radius)));
            indent(out, depth + 1);
            let _ = writeln!(
                out,
                "custom float3 specula:a = ({}, {}, {})",
                fmt_f32(a[0]),
                fmt_f32(a[1]),
                fmt_f32(a[2])
            );
            indent(out, depth + 1);
            let _ = writeln!(
                out,
                "custom float3 specula:b = ({}, {}, {})",
                fmt_f32(b[0]),
                fmt_f32(b[1]),
                fmt_f32(b[2])
            );
            indent(out, depth + 1);
            let _ = writeln!(out, "custom float specula:radius = {}", fmt_f32(*radius));
            indent(out, depth);
            out.push_str("}\n");
        }
        ColliderIR::ConvexHull { .. } | ColliderIR::TriangleMesh { .. } => {
            let (kind, pts, idxs) = match col {
                ColliderIR::ConvexHull { points, indices } => ("convex_hull", points, indices),
                ColliderIR::TriangleMesh { positions, indices } => ("triangle_mesh", positions, indices),
                _ => unreachable!(),
            };
            let tri_count = idxs.len() / 3;
            let fvc: Vec<i64> = vec![3; tri_count];
            let fvi: Vec<i64> = idxs[..tri_count * 3].iter().map(|&i| i64::from(i)).collect();
            indent(out, depth);
            let _ = writeln!(out, "def Mesh {}", escape_usd_str(&name));
            indent(out, depth);
            out.push_str("{\n");
            indent(out, depth + 1);
            let _ = writeln!(out, "custom string specula:colliderKind = \"{kind}\"");
            write_vec3_array(out, depth + 1, "point3f[] points", pts);
            write_int_array(out, depth + 1, "int[] faceVertexCounts", &fvc);
            write_int_array(out, depth + 1, "int[] faceVertexIndices", &fvi);
            indent(out, depth);
            out.push_str("}\n");
        }
    }
    Ok(())
}

fn write_dict_entry(out: &mut String, depth: usize, label: &str, map: &BTreeMap<String, MetaValue>) {
    indent(out, depth);
    let _ = writeln!(out, "{label} = {{");
    for (k, v) in map {
        write_meta_kv(out, depth + 1, k, v);
    }
    indent(out, depth);
    out.push_str("}\n");
}

fn write_meta_kv(out: &mut String, depth: usize, key: &str, val: &MetaValue) {
    let k = escape_usd_str(key);
    match val {
        MetaValue::Null => {}
        MetaValue::Bool(b) => {
            indent(out, depth);
            let _ = writeln!(out, "bool {k} = {b}");
        }
        MetaValue::Int(i) => {
            indent(out, depth);
            let _ = writeln!(out, "int64 {k} = {i}");
        }
        MetaValue::Float(f) => {
            indent(out, depth);
            let _ = writeln!(out, "double {k} = {}", fmt_f64(*f));
        }
        MetaValue::Str(s) => {
            indent(out, depth);
            let _ = writeln!(out, "string {k} = {}", escape_usd_str(s));
        }
        MetaValue::Array(items) => {
            indent(out, depth);
            if items.iter().all(|v| matches!(v, MetaValue::Str(_))) {
                let vals: Vec<String> = items
                    .iter()
                    .filter_map(|v| match v {
                        MetaValue::Str(s) => Some(escape_usd_str(s)),
                        _ => None,
                    })
                    .collect();
                let _ = writeln!(out, "string[] {k} = [{}]", vals.join(", "));
            } else if items.iter().all(|v| matches!(v, MetaValue::Int(_))) {
                let vals: Vec<String> = items
                    .iter()
                    .filter_map(|v| match v {
                        MetaValue::Int(i) => Some(i.to_string()),
                        _ => None,
                    })
                    .collect();
                let _ = writeln!(out, "int64[] {k} = [{}]", vals.join(", "));
            } else {
                let vals: Vec<String> = items
                    .iter()
                    .filter_map(|v| match v {
                        MetaValue::Float(f) => Some(fmt_f64(*f)),
                        MetaValue::Int(i) => Some(fmt_f64(*i as f64)),
                        _ => None,
                    })
                    .collect();
                let _ = writeln!(out, "double[] {k} = [{}]", vals.join(", "));
            }
        }
        MetaValue::Map(m) => {
            write_dict_entry(out, depth, &format!("dictionary {k}"), m);
        }
    }
}

fn write_int_array(out: &mut String, depth: usize, label: &str, vals: &[i64]) {
    indent(out, depth);
    let _ = write!(out, "{label} = [");
    for (i, v) in vals.iter().enumerate() {
        if i > 0 {
            out.push_str(", ");
        }
        let _ = write!(out, "{v}");
    }
    out.push_str("]\n");
}

fn write_float_array(out: &mut String, depth: usize, label: &str, vals: &[f32]) {
    indent(out, depth);
    let _ = write!(out, "{label} = [");
    for (i, &v) in vals.iter().enumerate() {
        if i > 0 {
            out.push_str(", ");
        }
        out.push_str(&fmt_f32(v));
    }
    out.push_str("]\n");
}

fn write_vec2_array(out: &mut String, depth: usize, label: &str, vals: &[[f32; 2]]) {
    indent(out, depth);
    let _ = write!(out, "{label} = [");
    for (i, v) in vals.iter().enumerate() {
        if i > 0 {
            out.push_str(", ");
        }
        let _ = write!(out, "({}, {})", fmt_f32(v[0]), fmt_f32(v[1]));
    }
    out.push_str("]\n");
}

fn write_vec3_array(out: &mut String, depth: usize, label: &str, vals: &[[f32; 3]]) {
    indent(out, depth);
    let _ = write!(out, "{label} = [");
    for (i, v) in vals.iter().enumerate() {
        if i > 0 {
            out.push_str(", ");
        }
        let _ = write!(out, "({}, {}, {})", fmt_f32(v[0]), fmt_f32(v[1]), fmt_f32(v[2]));
    }
    out.push_str("]\n");
}

fn write_vec4_array(out: &mut String, depth: usize, label: &str, vals: &[[f32; 4]]) {
    indent(out, depth);
    let _ = write!(out, "{label} = [");
    for (i, v) in vals.iter().enumerate() {
        if i > 0 {
            out.push_str(", ");
        }
        let _ = write!(
            out,
            "({}, {}, {}, {})",
            fmt_f32(v[0]),
            fmt_f32(v[1]),
            fmt_f32(v[2]),
            fmt_f32(v[3])
        );
    }
    out.push_str("]\n");
}

fn write_mat4d_array(out: &mut String, depth: usize, label: &str, mats: &[[f32; 16]]) {
    indent(out, depth);
    let _ = writeln!(out, "{label} = [");
    for (mi, m) in mats.iter().enumerate() {
        indent(out, depth + 1);
        let _ = write!(
            out,
            "( ({}, {}, {}, {}), ({}, {}, {}, {}), ({}, {}, {}, {}), ({}, {}, {}, {}) )",
            fmt_f64(f64::from(m[0])),
            fmt_f64(f64::from(m[1])),
            fmt_f64(f64::from(m[2])),
            fmt_f64(f64::from(m[3])),
            fmt_f64(f64::from(m[4])),
            fmt_f64(f64::from(m[5])),
            fmt_f64(f64::from(m[6])),
            fmt_f64(f64::from(m[7])),
            fmt_f64(f64::from(m[8])),
            fmt_f64(f64::from(m[9])),
            fmt_f64(f64::from(m[10])),
            fmt_f64(f64::from(m[11])),
            fmt_f64(f64::from(m[12])),
            fmt_f64(f64::from(m[13])),
            fmt_f64(f64::from(m[14])),
            fmt_f64(f64::from(m[15])),
        );
        if mi + 1 < mats.len() {
            out.push(',');
        }
        out.push('\n');
    }
    indent(out, depth);
    out.push_str("]\n");
}
