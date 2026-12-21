//! Direct `AssetIR` → glTF 2.0 (`.glb` / `.gltf`) exporter.

use std::collections::{BTreeMap, BTreeSet};

use specula_asset_ir::codec::{CodecError, CodecWarning, ExportArtifact, ExportOptions};
use specula_asset_ir::ir::{
    AlphaModeIR, AssetIR, ColliderIR, SkinWeightsIR, TextureColorSpace, TextureSemantic,
};
use specula_core::deflate::Level;
use specula_core::{png, Json};

use crate::doc::{CHUNK_BIN, CHUNK_JSON, GLB_MAGIC};

const ARRAY_BUFFER: u32 = 34962;
const ELEMENT_ARRAY_BUFFER: u32 = 34963;
const MAX_UV_CHANNELS: usize = 4;

#[derive(Default)]
struct BinOut {
    bin: Vec<u8>,
    views: Vec<Json>,
    accessors: Vec<Json>,
}

impl BinOut {
    fn view(&mut self, bytes: &[u8], target: Option<u32>) -> usize {
        while !self.bin.len().is_multiple_of(4) {
            self.bin.push(0);
        }
        let mut pairs = vec![
            ("buffer", Json::from(0u32)),
            ("byteOffset", Json::from(self.bin.len())),
            ("byteLength", Json::from(bytes.len())),
        ];
        if let Some(t) = target {
            pairs.push(("target", Json::from(t)));
        }
        self.bin.extend_from_slice(bytes);
        self.views.push(Json::obj(pairs));
        self.views.len() - 1
    }

    fn accessor(
        &mut self,
        view: usize,
        ctype: u32,
        count: usize,
        ty: &str,
        minmax: Option<(Vec<f32>, Vec<f32>)>,
    ) -> usize {
        let mut pairs = vec![
            ("bufferView", Json::from(view)),
            ("componentType", Json::from(ctype)),
            ("count", Json::from(count)),
            ("type", Json::Str(ty.to_owned())),
        ];
        if let Some((lo, hi)) = minmax {
            pairs.push(("min", Json::arr(lo.into_iter().map(Json::from))));
            pairs.push(("max", Json::arr(hi.into_iter().map(Json::from))));
        }
        self.accessors.push(Json::obj(pairs));
        self.accessors.len() - 1
    }

    fn floats(&mut self, data: &[f32], dims: usize, ty: &str, target: Option<u32>, minmax: bool) -> usize {
        let mut bytes = Vec::with_capacity(data.len() * 4);
        for &v in data {
            bytes.extend_from_slice(&v.to_le_bytes());
        }
        let view = self.view(&bytes, target);
        let mm = minmax.then(|| {
            let mut lo = vec![f32::MAX; dims];
            let mut hi = vec![f32::MIN; dims];
            for e in data.chunks_exact(dims) {
                for k in 0..dims {
                    lo[k] = lo[k].min(e[k]);
                    hi[k] = hi[k].max(e[k]);
                }
            }
            (lo, hi)
        });
        self.accessor(view, 5126, data.len() / dims, ty, mm)
    }

    fn u16_vec4(&mut self, data: &[[u16; 4]]) -> usize {
        let mut bytes = Vec::with_capacity(data.len() * 8);
        for v in data {
            for &c in v {
                bytes.extend_from_slice(&c.to_le_bytes());
            }
        }
        let view = self.view(&bytes, Some(ARRAY_BUFFER));
        self.accessor(view, 5123, data.len(), "VEC4", None)
    }

    fn indices_u32(&mut self, data: &[u32]) -> usize {
        let mut bytes = Vec::with_capacity(data.len() * 4);
        for &i in data {
            bytes.extend_from_slice(&i.to_le_bytes());
        }
        let view = self.view(&bytes, Some(ELEMENT_ARRAY_BUFFER));
        self.accessor(view, 5125, data.len(), "SCALAR", None)
    }
}

fn is_windows_reserved_stem(stem: &str) -> bool {
    matches!(
        stem.to_ascii_lowercase().as_str(),
        "con"
            | "prn"
            | "aux"
            | "nul"
            | "com1"
            | "com2"
            | "com3"
            | "com4"
            | "com5"
            | "com6"
            | "com7"
            | "com8"
            | "com9"
            | "lpt1"
            | "lpt2"
            | "lpt3"
            | "lpt4"
            | "lpt5"
            | "lpt6"
            | "lpt7"
            | "lpt8"
            | "lpt9"
    )
}

fn safe_stem(id: &str) -> String {
    let clean: String = id
        .chars()
        .map(|c| if c.is_ascii_alphanumeric() || c == '_' || c == '-' { c } else { '_' })
        .collect();
    if clean.is_empty() {
        "asset".to_owned()
    } else if is_windows_reserved_stem(&clean) {
        format!("_{clean}")
    } else {
        clean
    }
}

fn collider_to_json(c: &ColliderIR) -> Json {
    let v3 = |p: [f32; 3]| Json::arr([Json::from(p[0]), Json::from(p[1]), Json::from(p[2])]);
    match c {
        ColliderIR::Aabb { min, max } => {
            Json::obj([("kind", Json::from("aabb")), ("min", v3(*min)), ("max", v3(*max))])
        }
        ColliderIR::Capsule { a, b, radius } => Json::obj([
            ("kind", Json::from("capsule")),
            ("a", v3(*a)),
            ("b", v3(*b)),
            ("radius", Json::from(*radius)),
        ]),
        ColliderIR::ConvexHull { points, indices } => Json::obj([
            ("kind", Json::from("convex_hull")),
            ("points", Json::arr(points.iter().copied().map(v3))),
            ("indices", Json::arr(indices.iter().copied().map(Json::from))),
        ]),
        ColliderIR::TriangleMesh { positions, indices } => Json::obj([
            ("kind", Json::from("triangle_mesh")),
            ("positions", Json::arr(positions.iter().copied().map(v3))),
            ("indices", Json::arr(indices.iter().copied().map(Json::from))),
        ]),
    }
}

pub(crate) fn export_asset(
    asset: &AssetIR,
    options: &ExportOptions,
    is_glb: bool,
) -> Result<ExportArtifact, CodecError> {
    options.limits.validate_ir(asset)?;
    let geom = &asset.geometry;
    let vcount = geom.positions.len();
    if vcount == 0 || geom.indices.is_empty() {
        return Err(CodecError::invalid_data("geometry", "glTF export requires non-empty positions and indices"));
    }

    let mut out = BinOut::default();
    let mut warnings = Vec::new();
    let mut extensions_used = BTreeSet::<String>::new();

    // 1. Vertex attributes.
    let mut attrs: Vec<(String, Json)> = Vec::new();
    let pos_flat: Vec<f32> = geom.positions.iter().flat_map(|p| *p).collect();
    attrs.push(("POSITION".to_owned(), Json::from(out.floats(&pos_flat, 3, "VEC3", Some(ARRAY_BUFFER), true))));

    if geom.normals.len() == vcount {
        let n_flat: Vec<f32> = geom.normals.iter().flat_map(|n| *n).collect();
        attrs.push(("NORMAL".to_owned(), Json::from(out.floats(&n_flat, 3, "VEC3", Some(ARRAY_BUFFER), false))));
    }
    if geom.tangents.len() == vcount {
        let t_flat: Vec<f32> = geom.tangents.iter().flat_map(|t| *t).collect();
        attrs.push(("TANGENT".to_owned(), Json::from(out.floats(&t_flat, 4, "VEC4", Some(ARRAY_BUFFER), false))));
    }
    if geom.uv_channels.len() > MAX_UV_CHANNELS {
        warnings.push(CodecWarning::new(
            "uv_channels_clamped",
            "geometry.uv_channels",
            format!("clamping {} UV channels to glTF limit {MAX_UV_CHANNELS}", geom.uv_channels.len()),
        ));
    }
    for (ci, ch) in geom.uv_channels.iter().take(MAX_UV_CHANNELS).enumerate() {
        if ch.len() == vcount {
            let flat: Vec<f32> = ch.iter().flat_map(|uv| *uv).collect();
            attrs.push((
                format!("TEXCOORD_{ci}"),
                Json::from(out.floats(&flat, 2, "VEC2", Some(ARRAY_BUFFER), false)),
            ));
        }
    }
    if geom.colors.len() == vcount {
        let c_flat: Vec<f32> = geom.colors.iter().flat_map(|c| *c).collect();
        attrs.push(("COLOR_0".to_owned(), Json::from(out.floats(&c_flat, 4, "VEC4", Some(ARRAY_BUFFER), false))));
    }
    if let Some(skin) = &geom.skin {
        match skin {
            SkinWeightsIR::Four { joints, weights } if joints.len() == vcount && weights.len() == vcount => {
                attrs.push(("JOINTS_0".to_owned(), Json::from(out.u16_vec4(joints))));
                let w_flat: Vec<f32> = weights.iter().flat_map(|w| *w).collect();
                attrs.push(("WEIGHTS_0".to_owned(), Json::from(out.floats(&w_flat, 4, "VEC4", Some(ARRAY_BUFFER), false))));
            }
            SkinWeightsIR::Eight { joints, weights } if joints.len() == vcount && weights.len() == vcount => {
                let j0: Vec<[u16; 4]> = joints.iter().map(|j| [j[0], j[1], j[2], j[3]]).collect();
                let j1: Vec<[u16; 4]> = joints.iter().map(|j| [j[4], j[5], j[6], j[7]]).collect();
                let w0: Vec<f32> = weights.iter().flat_map(|w| [w[0], w[1], w[2], w[3]]).collect();
                let w1: Vec<f32> = weights.iter().flat_map(|w| [w[4], w[5], w[6], w[7]]).collect();
                attrs.push(("JOINTS_0".to_owned(), Json::from(out.u16_vec4(&j0))));
                attrs.push(("JOINTS_1".to_owned(), Json::from(out.u16_vec4(&j1))));
                attrs.push(("WEIGHTS_0".to_owned(), Json::from(out.floats(&w0, 4, "VEC4", Some(ARRAY_BUFFER), false))));
                attrs.push(("WEIGHTS_1".to_owned(), Json::from(out.floats(&w1, 4, "VEC4", Some(ARRAY_BUFFER), false))));
            }
            _ => {}
        }
    }
    let attr_json = Json::obj(attrs);

    // 1b. Morph targets (glTF 2.0 primitive `targets` with POSITION min/max + NORMAL, mesh `weights` & `extras.targetNames`).
    let mut morph_targets_json: Vec<Json> = Vec::new();
    let mut morph_weights: Vec<f32> = Vec::new();
    let mut morph_target_names: Vec<String> = Vec::new();
    if !asset.morph_targets.is_empty() {
        for mt in &asset.morph_targets {
            let mut dpos = vec![0.0f32; vcount * 3];
            let mut dnrm = vec![0.0f32; vcount * 3];
            let mut any_nrm = false;
            for d in &mt.deltas {
                let vi = d.vert as usize;
                if vi >= vcount {
                    return Err(CodecError::invalid_data(
                        "morph_targets",
                        format!("morph target '{}' vertex {} out of bounds ({vcount})", mt.name, d.vert),
                    ));
                }
                for k in 0..3 {
                    dpos[vi * 3 + k] += d.dpos[k];
                    dnrm[vi * 3 + k] += d.dnrm[k];
                    if d.dnrm[k] != 0.0 {
                        any_nrm = true;
                    }
                }
            }
            let pos_acc = out.floats(&dpos, 3, "VEC3", Some(ARRAY_BUFFER), true);
            let mut tgt = vec![("POSITION", Json::from(pos_acc))];
            if geom.normals.len() == vcount || any_nrm {
                let nrm_acc = out.floats(&dnrm, 3, "VEC3", Some(ARRAY_BUFFER), false);
                tgt.push(("NORMAL", Json::from(nrm_acc)));
            }
            morph_targets_json.push(Json::obj(tgt));
            morph_weights.push(mt.default_weight);
            morph_target_names.push(mt.name.clone());
        }
    }

    // 2. Textures & images.
    let mut images_json = Vec::new();
    let mut textures_json = Vec::new();
    let mut tex_idx_map: Vec<Option<usize>> = Vec::with_capacity(asset.textures.len());
    for tex in &asset.textures {
        let mut img_pairs = vec![("name", Json::Str(tex.name.clone()))];
        let mut has_data = false;
        if options.embed_textures
            && tex.width > 0
            && tex.height > 0
            && tex.rgba8.len() == (tex.width as usize) * (tex.height as usize) * 4
        {
            let png_bytes = png::encode_rgba8_threads(tex.width, tex.height, &tex.rgba8, Level::Fastest, 1);
            let bv = out.view(&png_bytes, None);
            img_pairs.push(("bufferView", Json::from(bv)));
            img_pairs.push(("mimeType", Json::Str("image/png".to_owned())));
            has_data = true;
        } else if let Some(uri) = &tex.uri {
            img_pairs.push(("uri", Json::Str(uri.clone())));
            has_data = true;
        }
        if has_data {
            let cs = match tex.color_space {
                TextureColorSpace::Srgb => "srgb",
                TextureColorSpace::Linear => "linear",
            };
            let sem = match tex.semantic {
                TextureSemantic::BaseColor => "base_color",
                TextureSemantic::Normal => "normal",
                TextureSemantic::MetallicRoughness => "metallic_roughness",
                TextureSemantic::Occlusion => "occlusion",
                TextureSemantic::Emissive => "emissive",
                TextureSemantic::Custom => "custom",
            };
            img_pairs.push((
                "extras",
                Json::obj([(
                    "specula_texture",
                    Json::obj([
                        ("color_space", Json::from(cs)),
                        ("semantic", Json::from(sem)),
                        ("uri", tex.uri.as_deref().map_or(Json::Null, Json::from)),
                    ]),
                )]),
            ));
            let img_i = images_json.len();
            images_json.push(Json::obj(img_pairs));
            let tex_i = textures_json.len();
            textures_json.push(Json::obj([("source", Json::from(img_i))]));
            tex_idx_map.push(Some(tex_i));
        } else {
            tex_idx_map.push(None);
        }
    }

    // 3. Materials & KHR_materials_variants.
    let mut variant_names = BTreeSet::<String>::new();
    for m in &asset.materials {
        for k in m.material_swaps.keys() {
            variant_names.insert(k.clone());
        }
    }
    let variant_list: Vec<String> = variant_names.into_iter().collect();
    let variant_index: BTreeMap<&str, usize> =
        variant_list.iter().enumerate().map(|(i, s)| (s.as_str(), i)).collect();

    let mut materials_json = Vec::new();
    let mut swap_mat_indices: BTreeMap<(usize, usize), usize> = BTreeMap::new();

    for m in &asset.materials {
        let mut pbr = vec![
            ("baseColorFactor", Json::arr(m.base_color_factor.map(Json::from))),
            ("metallicFactor", Json::from(m.metallic_factor)),
            ("roughnessFactor", Json::from(m.roughness_factor)),
        ];
        if let Some(ti) = m.base_color_texture.and_then(|i| tex_idx_map.get(i).copied().flatten()) {
            pbr.push(("baseColorTexture", Json::obj([("index", Json::from(ti))])));
        }
        if let Some(ti) = m.metallic_roughness_texture.and_then(|i| tex_idx_map.get(i).copied().flatten()) {
            pbr.push(("metallicRoughnessTexture", Json::obj([("index", Json::from(ti))])));
        }
        let mut mp = vec![("name", Json::Str(m.name.clone())), ("pbrMetallicRoughness", Json::obj(pbr))];
        if let Some(ti) = m.normal_texture.and_then(|i| tex_idx_map.get(i).copied().flatten()) {
            mp.push(("normalTexture", Json::obj([("index", Json::from(ti))])));
        }
        if let Some(ti) = m.occlusion_texture.and_then(|i| tex_idx_map.get(i).copied().flatten()) {
            mp.push(("occlusionTexture", Json::obj([("index", Json::from(ti))])));
        }
        if let Some(ti) = m.emissive_texture.and_then(|i| tex_idx_map.get(i).copied().flatten()) {
            mp.push(("emissiveTexture", Json::obj([("index", Json::from(ti))])));
        }
        if m.emissive_factor != [0.0, 0.0, 0.0] {
            mp.push(("emissiveFactor", Json::arr(m.emissive_factor.map(Json::from))));
        }
        if m.emissive_strength > 1.0 {
            extensions_used.insert("KHR_materials_emissive_strength".to_owned());
            mp.push((
                "extensions",
                Json::obj([(
                    "KHR_materials_emissive_strength",
                    Json::obj([("emissiveStrength", Json::from(m.emissive_strength))]),
                )]),
            ));
        }
        match m.alpha_mode {
            AlphaModeIR::Opaque => {}
            AlphaModeIR::Mask { cutoff } => {
                mp.push(("alphaMode", Json::from("MASK")));
                mp.push(("alphaCutoff", Json::from(cutoff)));
            }
            AlphaModeIR::Blend => mp.push(("alphaMode", Json::from("BLEND"))),
        }
        if m.double_sided {
            mp.push(("doubleSided", Json::Bool(true)));
        }

        let swaps_json = Json::obj(m.material_swaps.iter().map(|(k, sw)| {
            (
                k.as_str(),
                Json::obj([
                    ("target_material", Json::from(sw.target_material.as_str())),
                    ("label", sw.label.as_deref().map_or(Json::Null, Json::from)),
                    ("tags", Json::obj(sw.tags.iter().map(|(tk, tv)| (tk.as_str(), Json::from(tv.as_str()))))),
                ]),
            )
        }));
        mp.push((
            "extras",
            Json::obj([(
                "specula_asset_ir",
                Json::obj([
                    ("emissive_strength", Json::from(m.emissive_strength)),
                    ("specular_factor", Json::from(m.specular_factor)),
                    ("material_swaps", swaps_json),
                    ("extra", Json::obj(m.extra.iter().map(|(k, v)| (k.as_str(), v.to_json())))),
                ]),
            )]),
        ));
        materials_json.push(Json::obj(mp));
    }

    // Add KHR_materials_variants stub materials referenced by primitive mappings.
    if !variant_list.is_empty() {
        extensions_used.insert("KHR_materials_variants".to_owned());
        for (mi, m) in asset.materials.iter().enumerate() {
            for (vk, sw) in &m.material_swaps {
                let vi = variant_index[vk.as_str()];
                let stub_idx = materials_json.len();
                materials_json.push(Json::obj([
                    ("name", Json::from(sw.target_material.as_str())),
                    ("extras", Json::obj([("specula_variant_stub", Json::Bool(true))])),
                ]));
                swap_mat_indices.insert((mi, vi), stub_idx);
            }
        }
    }

    // 4. Mesh primitives.
    let mut primitives = Vec::new();
    let submeshes_slice = if geom.submeshes.is_empty() {
        vec![specula_asset_ir::ir::SubmeshIR {
            name: asset.id.clone(),
            material_index: 0,
            first_index: 0,
            index_count: geom.indices.len() as u32,
            zone_bit: None,
        }]
    } else {
        geom.submeshes.clone()
    };
    for sub in &submeshes_slice {
        let start = sub.first_index as usize;
        let end = start.checked_add(sub.index_count as usize).ok_or_else(|| {
            CodecError::invalid_data("geometry.submeshes", "submesh index range overflow")
        })?;
        if start > end || end > geom.indices.len() {
            return Err(CodecError::invalid_data(
                "geometry.submeshes",
                format!(
                    "submesh '{}' range {start}..{end} out of bounds ({})",
                    sub.name,
                    geom.indices.len()
                ),
            ));
        }
        for &idx in &geom.indices[start..end] {
            if idx as usize >= vcount {
                return Err(CodecError::invalid_data(
                    "geometry.indices",
                    format!("submesh '{}' index {idx} out of bounds ({vcount})", sub.name),
                ));
            }
        }
        let idx_acc = out.indices_u32(&geom.indices[start..end]);
        let mut prim = vec![
            ("attributes", attr_json.clone()),
            ("indices", Json::from(idx_acc)),
            ("mode", Json::from(4u32)),
        ];
        if !morph_targets_json.is_empty() {
            prim.push(("targets", Json::Arr(morph_targets_json.clone())));
        }
        if sub.material_index < asset.materials.len() {
            prim.push(("material", Json::from(sub.material_index)));
        }
        prim.push((
            "extras",
            Json::obj([(
                "specula_submesh",
                Json::obj([
                    ("name", Json::from(sub.name.as_str())),
                    ("zone_bit", sub.zone_bit.map_or(Json::Null, |z| Json::from(u32::from(z)))),
                ]),
            )]),
        ));
        if let Some(m) = asset.materials.get(sub.material_index) {
            if !m.material_swaps.is_empty() {
                let mut mappings = Vec::new();
                for vk in m.material_swaps.keys() {
                    let vi = variant_index[vk.as_str()];
                    if let Some(&stub_mat) = swap_mat_indices.get(&(sub.material_index, vi)) {
                        mappings.push(Json::obj([
                            ("material", Json::from(stub_mat)),
                            ("variants", Json::arr([Json::from(vi)])),
                        ]));
                    }
                }
                if !mappings.is_empty() {
                    prim.push((
                        "extensions",
                        Json::obj([(
                            "KHR_materials_variants",
                            Json::obj([("mappings", Json::Arr(mappings))]),
                        )]),
                    ));
                }
            }
        }
        primitives.push(Json::obj(prim));
    }

    // 5. Nodes: node 0 = mesh, nodes 1..=J = joints, nodes 1+J.. = sockets.
    let joint_count = asset.skeleton.as_ref().map_or(0, |s| s.len());
    let mut node_children: Vec<Vec<usize>> = vec![Vec::new(); 1 + joint_count];
    let mut scene_nodes: Vec<usize> = vec![0];
    let mut joint_node_by_name: BTreeMap<&str, usize> = BTreeMap::new();

    if let Some(skel) = &asset.skeleton {
        for (i, j) in skel.joints.iter().enumerate() {
            let ni = 1 + i;
            joint_node_by_name.insert(j.name.as_str(), ni);
            match j.parent {
                Some(p) if (p as usize) < i => node_children[1 + p as usize].push(ni),
                _ => scene_nodes.push(ni),
            }
        }
    }

    let mut socket_nodes_json: Vec<Json> = Vec::new();
    if options.include_sockets {
        for s in &asset.sockets {
            let ni = 1 + joint_count + socket_nodes_json.len();
            if let Some(pj) = &s.parent_joint {
                if let Some(&j_node) = joint_node_by_name.get(pj.as_str()) {
                    node_children[j_node].push(ni);
                } else {
                    scene_nodes.push(ni);
                }
            } else {
                scene_nodes.push(ni);
            }
            let tags_json = Json::obj(s.tags.iter().map(|(k, v)| (k.as_str(), Json::from(v.as_str()))));
            let mut sock_meta = vec![("radius_m", Json::from(s.radius_m)), ("tags", tags_json)];
            if let Some(env) = &s.sweep_envelope {
                sock_meta.push((
                    "sweep_envelope",
                    Json::obj([
                        ("pitch_deg", Json::arr(env.pitch_deg.map(Json::from))),
                        ("yaw_deg", Json::arr(env.yaw_deg.map(Json::from))),
                        ("fold_deg", Json::arr(env.fold_deg.map(Json::from))),
                        ("swept_radius_m", Json::from(env.swept_radius_m)),
                    ]),
                ));
            }
            socket_nodes_json.push(Json::obj([
                ("name", Json::from(s.name.as_str())),
                ("translation", Json::arr(s.position.map(Json::from))),
                ("rotation", Json::arr(s.rotation.map(Json::from))),
                ("scale", Json::arr(s.scale.map(Json::from))),
                ("extras", Json::obj([("specula_socket", Json::obj(sock_meta))])),
            ]));
        }
    }

    let mut nodes_json = Vec::with_capacity(1 + joint_count + socket_nodes_json.len());
    let mut mesh_node = vec![("name", Json::from(asset.id.as_str())), ("mesh", Json::from(0u32))];
    if joint_count > 0 {
        mesh_node.push(("skin", Json::from(0u32)));
    }
    nodes_json.push(Json::obj(mesh_node));

    let mut skins_json = Vec::new();
    if let Some(skel) = &asset.skeleton {
        let mut ibm_flat = Vec::with_capacity(skel.len() * 16);
        let mut joint_node_ids = Vec::with_capacity(skel.len());
        for (i, j) in skel.joints.iter().enumerate() {
            let ni = 1 + i;
            joint_node_ids.push(Json::from(ni));
            ibm_flat.extend_from_slice(&j.inverse_bind_matrix);
            let mut np = vec![
                ("name", Json::from(j.name.as_str())),
                ("translation", Json::arr(j.bind_translation.map(Json::from))),
                ("rotation", Json::arr(j.bind_rotation.map(Json::from))),
                ("scale", Json::arr(j.bind_scale.map(Json::from))),
            ];
            if !node_children[ni].is_empty() {
                np.push(("children", Json::arr(node_children[ni].iter().copied().map(Json::from))));
            }
            if let Some(tail) = j.tail_hint {
                np.push((
                    "extras",
                    Json::obj([("specula_joint", Json::obj([("tail_hint", Json::arr(tail.map(Json::from)))]))]),
                ));
            }
            nodes_json.push(Json::obj(np));
        }
        let ibm_acc = out.floats(&ibm_flat, 16, "MAT4", None, false);
        skins_json.push(Json::obj([
            ("inverseBindMatrices", Json::from(ibm_acc)),
            ("joints", Json::Arr(joint_node_ids)),
        ]));
    }
    nodes_json.extend(socket_nodes_json);

    // 6. Top-level document assembly.
    while !out.bin.len().is_multiple_of(4) {
        out.bin.push(0);
    }
    let bin_name = format!("{}.bin", safe_stem(&asset.id));
    let buffer_obj = if is_glb {
        Json::obj([("byteLength", Json::from(out.bin.len()))])
    } else {
        Json::obj([("byteLength", Json::from(out.bin.len())), ("uri", Json::from(bin_name.as_str()))])
    };

    let mut mesh0_fields = vec![
        ("name", Json::from(asset.id.as_str())),
        ("primitives", Json::Arr(primitives)),
    ];
    if !morph_weights.is_empty() {
        mesh0_fields.push(("weights", Json::arr(morph_weights.into_iter().map(Json::from))));
        mesh0_fields.push((
            "extras",
            Json::obj([("targetNames", Json::arr(morph_target_names.into_iter().map(Json::Str)))]),
        ));
    }
    let mut doc = vec![
        (
            "asset",
            Json::obj([
                ("version", Json::from("2.0")),
                ("generator", Json::from(format!("specula-gltf/{}", env!("CARGO_PKG_VERSION")))),
            ]),
        ),
        ("scene", Json::from(0u32)),
        ("scenes", Json::arr([Json::obj([("nodes", Json::arr(scene_nodes.into_iter().map(Json::from)))])])),
        ("nodes", Json::Arr(nodes_json)),
        ("meshes", Json::arr([Json::obj(mesh0_fields)])),
        ("buffers", Json::arr([buffer_obj])),
        ("bufferViews", Json::Arr(out.views)),
        ("accessors", Json::Arr(out.accessors)),
    ];
    if !materials_json.is_empty() {
        doc.push(("materials", Json::Arr(materials_json)));
    }
    if !textures_json.is_empty() {
        doc.push(("textures", Json::Arr(textures_json)));
        doc.push(("images", Json::Arr(images_json)));
    }
    if !skins_json.is_empty() {
        doc.push(("skins", Json::Arr(skins_json)));
    }
    if !extensions_used.is_empty() {
        doc.push(("extensionsUsed", Json::arr(extensions_used.into_iter().map(Json::Str))));
    }
    if !variant_list.is_empty() {
        doc.push((
            "extensions",
            Json::obj([(
                "KHR_materials_variants",
                Json::obj([(
                    "variants",
                    Json::arr(variant_list.iter().map(|v| Json::obj([("name", Json::from(v.as_str()))]))),
                )]),
            )]),
        ));
    }

    let colliders_json = if options.include_colliders {
        Json::arr(asset.colliders.iter().map(collider_to_json))
    } else {
        Json::Arr(Vec::new())
    };
    let meta_json = Json::obj(asset.metadata.iter().map(|(k, v)| (k.as_str(), v.to_json())));
    doc.push((
        "extras",
        Json::obj([(
            "specula_asset_ir",
            Json::obj([
                ("version", Json::from(asset.version)),
                ("id", Json::from(asset.id.as_str())),
                ("coordinate_system", Json::from(asset.coordinate_system.as_str())),
                ("colliders", colliders_json),
                ("metadata", meta_json),
            ]),
        )]),
    ));

    let root = Json::obj(doc);
    if is_glb {
        let mut text = root.to_string().into_bytes();
        while !text.len().is_multiple_of(4) {
            text.push(b' ');
        }
        let total = 12 + 8 + text.len() + if out.bin.is_empty() { 0 } else { 8 + out.bin.len() };
        let total32 = u32::try_from(total)
            .map_err(|_| CodecError::limit_exceeded("glb", format!("{total} bytes exceeds GLB u32 limit")))?;
        let mut glb = Vec::with_capacity(total);
        glb.extend_from_slice(&GLB_MAGIC.to_le_bytes());
        glb.extend_from_slice(&2u32.to_le_bytes());
        glb.extend_from_slice(&total32.to_le_bytes());
        glb.extend_from_slice(&(text.len() as u32).to_le_bytes());
        glb.extend_from_slice(&CHUNK_JSON.to_le_bytes());
        glb.extend_from_slice(&text);
        if !out.bin.is_empty() {
            glb.extend_from_slice(&(out.bin.len() as u32).to_le_bytes());
            glb.extend_from_slice(&CHUNK_BIN.to_le_bytes());
            glb.extend_from_slice(&out.bin);
        }
        Ok(ExportArtifact {
            format_id: "glb".to_owned(),
            primary_extension: "glb".to_owned(),
            primary_bytes: glb,
            sidecars: BTreeMap::new(),
            warnings,
        })
    } else {
        let mut sidecars = BTreeMap::new();
        sidecars.insert(bin_name, out.bin);
        Ok(ExportArtifact {
            format_id: "gltf".to_owned(),
            primary_extension: "gltf".to_owned(),
            primary_bytes: root.to_pretty().into_bytes(),
            sidecars,
            warnings,
        })
    }
}
