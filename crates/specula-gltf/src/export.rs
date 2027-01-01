//! Specula model (+ skeleton + clips) → glTF 2.0 (`.glb` or `.gltf` + `.bin` / data URI).
//!
//! Layout: one mesh with one primitive per material part, all sharing the vertex accessors
//! (POSITION, NORMAL, COLOR_0 as linear floats, TEXCOORD_0 when present, JOINTS_0/WEIGHTS_0 as
//! unsigned bytes); one node per bone carrying its rest TRS; one skin over every bone with the
//! skeleton's inverse binds; one animation per clip with absolute values (`rest ∘ clip value`).
//! Specula specifics travel in `extras.specula`: material presets, bone tails, clip loop modes,
//! durations, distances, events and curves.
//!
//! A part whose material has a baked texture set (`model.extras.textures`) gets that set as
//! PNG images in the file: base colour (its alpha is the cut-out's coverage: `alphaMode` MASK
//! with the set's cutoff), normal, metallic-roughness and, when the preset emits, emissive.
//! Such a part's vertices are written white: the engine draws textured parts from the texture
//! alone, and glTF multiplies `COLOR_0` into the base colour.
//!
//! A vertex colour's alpha is the wind's weight in Specula, never opacity. glTF reads
//! `COLOR_0`'s alpha as opacity, so it is written as 1, and the weights (when any is below 1)
//! go in the custom attribute `_WIND`, which other programs ignore and the importer reads back.

use specula_anim::math::{qdot, qfrom_cols, qmul, qneg, qnorm, QID};
use specula_anim::{Channel, Clip, Interp, Skeleton};
use specula_core::{base64, Json};
use specula_model::{MaterialKind, MaterialPreset, Model};

use crate::color::srgb8_to_linear;
use crate::doc::{CHUNK_BIN, CHUNK_JSON, GLB_MAGIC};
use crate::error::{gerr, GltfError, GltfErrorCode as C};

/// What to export.
#[derive(Clone, Copy, Debug)]
pub struct ExportInput<'a> {
    pub model: &'a Model,
    /// Which LOD to write.
    pub lod: usize,
    /// The skeleton of a rigged model; `None` derives it from `model.rig` (recipe rigs).
    pub skeleton: Option<&'a Skeleton>,
    pub clips: &'a [Clip],
}

impl<'a> ExportInput<'a> {
    pub fn new(model: &'a Model) -> ExportInput<'a> {
        ExportInput { model, lod: 0, skeleton: None, clips: &[] }
    }
}

const ARRAY_BUFFER: u32 = 34962;
const ELEMENT_ARRAY_BUFFER: u32 = 34963;
/// The vertex attribute that carries the wind's weights (0..1), when any is below 1.
pub const WIND_ATTRIBUTE: &str = "_WIND";

/// A material's textures in the file: texture indices.
#[derive(Clone, Copy)]
struct TextureSlots {
    base_color: usize,
    normal: Option<usize>,
    metallic_roughness: usize,
    emissive: Option<usize>,
    alpha_cutoff: f32,
}

#[derive(Default)]
struct Out {
    bin: Vec<u8>,
    views: Vec<Json>,
    accessors: Vec<Json>,
}

impl Out {
    fn view(&mut self, bytes: &[u8], target: Option<u32>) -> usize {
        while !self.bin.len().is_multiple_of(4) {
            self.bin.push(0);
        }
        let mut v = vec![("buffer", Json::from(0u32)), ("byteOffset", Json::from(self.bin.len())), ("byteLength", Json::from(bytes.len()))];
        if let Some(t) = target {
            v.push(("target", Json::from(t)));
        }
        self.bin.extend_from_slice(bytes);
        self.views.push(Json::obj(v));
        self.views.len() - 1
    }

    #[allow(clippy::too_many_arguments)]
    fn accessor(&mut self, view: usize, offset: usize, ctype: u32, count: usize, ty: &str, normalized: bool, minmax: Option<(Vec<f32>, Vec<f32>)>) -> usize {
        let mut a = vec![("bufferView", Json::from(view))];
        if offset > 0 {
            a.push(("byteOffset", Json::from(offset)));
        }
        a.push(("componentType", Json::from(ctype)));
        if normalized {
            a.push(("normalized", Json::Bool(true)));
        }
        a.push(("count", Json::from(count)));
        a.push(("type", Json::Str(ty.into())));
        if let Some((lo, hi)) = minmax {
            a.push(("min", Json::arr(lo.into_iter().map(Json::from))));
            a.push(("max", Json::arr(hi.into_iter().map(Json::from))));
        }
        self.accessors.push(Json::obj(a));
        self.accessors.len() - 1
    }

    /// A tightly packed f32 accessor of `dims`-vectors (with min/max when asked).
    fn floats(&mut self, data: &[f32], dims: usize, ty: &str, target: Option<u32>, minmax: bool) -> usize {
        let bytes: Vec<u8> = data.iter().flat_map(|v| v.to_le_bytes()).collect();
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
        self.accessor(view, 0, 5126, data.len() / dims, ty, false, mm)
    }
}

fn hex(c: [f32; 4]) -> String {
    let b = |x: f32| (x.clamp(0.0, 1.0) * 255.0 + 0.5) as u8;
    format!("#{:02x}{:02x}{:02x}{:02x}", b(c[0]), b(c[1]), b(c[2]), b(c[3]))
}

fn material_json(name: &str, p: &MaterialPreset, tex: Option<TextureSlots>, ext_strength: &mut bool) -> Json {
    let lin = |x: f32| srgb8_to_linear((x.clamp(0.0, 1.0) * 255.0 + 0.5) as u8);
    let glass = p.kind == MaterialKind::Glass;
    let slot = |index: usize| Json::obj([("index", Json::from(index))]);
    // Vertex colours carry the colour; the factor only carries glass opacity. With a baked
    // texture set the textures carry everything, as the engine draws it: factors of 1.
    let mut pbr = match tex {
        Some(t) => vec![("baseColorTexture", slot(t.base_color)), ("metallicFactor", Json::from(1.0f32)), ("roughnessFactor", Json::from(1.0f32)), ("metallicRoughnessTexture", slot(t.metallic_roughness))],
        None => vec![("metallicFactor", Json::from(p.metallic)), ("roughnessFactor", Json::from(p.roughness))],
    };
    if glass {
        pbr.insert(0, ("baseColorFactor", Json::arr([1.0f32, 1.0, 1.0, p.opacity].map(Json::from))));
    }
    let mut m = vec![("name", Json::Str(name.into())), ("pbrMetallicRoughness", Json::obj(pbr))];
    if let Some(t) = tex {
        if let Some(n) = t.normal {
            m.push(("normalTexture", slot(n)));
        }
        if let Some(e) = t.emissive.filter(|_| p.emissive > 0.0) {
            m.push(("emissiveTexture", slot(e)));
        }
        // A cut-out (foliage cards): the base colour's alpha is coverage.
        if t.alpha_cutoff > 0.0 && !glass {
            m.push(("alphaMode", Json::Str("MASK".into())));
            m.push(("alphaCutoff", Json::from(t.alpha_cutoff)));
        }
    }
    if p.emissive > 0.0 {
        let e = [lin(p.color[0]) * p.emissive, lin(p.color[1]) * p.emissive, lin(p.color[2]) * p.emissive];
        let peak = e[0].max(e[1]).max(e[2]);
        if peak > 1.0 {
            m.push(("emissiveFactor", Json::arr(e.map(|x| Json::from(x / peak)))));
            m.push(("extensions", Json::obj([("KHR_materials_emissive_strength", Json::obj([("emissiveStrength", Json::from(peak))]))])));
            *ext_strength = true;
        } else if peak > 0.0 {
            m.push(("emissiveFactor", Json::arr(e.map(Json::from))));
        }
    }
    if glass {
        m.push(("alphaMode", Json::Str("BLEND".into())));
    }
    let kind = if glass { "glass" } else { "standard" };
    m.push((
        "extras",
        Json::obj([(
            "specula",
            Json::obj([
                ("preset", Json::Str(name.into())),
                ("kind", Json::Str(kind.into())),
                ("color", Json::Str(hex(p.color))),
                ("roughness", Json::from(p.roughness)),
                ("metallic", Json::from(p.metallic)),
                ("emissive", Json::from(p.emissive)),
                ("specular", Json::from(p.specular)),
                ("opacity", Json::from(p.opacity)),
            ]),
        )]),
    ));
    Json::obj(m)
}

/// The glTF JSON and binary buffer (without the buffer's `uri`).
fn build(input: &ExportInput) -> Result<(Json, Vec<u8>), GltfError> {
    let model = input.model;
    let mesh = model.lods.get(input.lod).ok_or_else(|| gerr(C::BadReference, "lod", format!("LOD {} doesn't exist ({} LODs)", input.lod, model.lods.len())))?;
    mesh.validate().map_err(|e| gerr(C::InvalidData, "mesh", format!("the mesh is invalid: {e}")))?;
    if mesh.triangle_count() == 0 {
        // glTF needs at least one primitive per mesh and no empty buffer views.
        return Err(gerr(C::InvalidData, "mesh", "the mesh has no triangles; there is nothing to export"));
    }
    let derived;
    let skel = match (input.skeleton, &model.rig) {
        (Some(s), _) => Some(s),
        (None, Some(rig)) => {
            derived = Skeleton::from_rig(rig).map_err(|e| gerr(C::InvalidData, "rig", e.to_string()))?;
            Some(&derived)
        }
        (None, None) => None,
    };
    if mesh.is_skinned() && skel.is_none() {
        return Err(gerr(C::MissingField, "skeleton", "the mesh is skinned but the model has no rig and no skeleton was given"));
    }
    if let Some(s) = skel {
        if let Some(bad) = mesh.joints.iter().flatten().find(|&&j| j as usize >= s.len()) {
            return Err(gerr(C::InvalidData, "mesh.joints", format!("joint {bad} but the skeleton has {} bones", s.len())));
        }
    }
    let mut out = Out::default();
    let n = mesh.vertex_count();

    // Vertex attributes, shared by every primitive.
    let mut attrs = Vec::new();
    let pos: Vec<f32> = mesh.positions.iter().flatten().copied().collect();
    attrs.push(("POSITION", Json::from(out.floats(&pos, 3, "VEC3", Some(ARRAY_BUFFER), true))));
    let nrm: Vec<f32> = mesh.normals.iter().flatten().copied().collect();
    attrs.push(("NORMAL", Json::from(out.floats(&nrm, 3, "VEC3", Some(ARRAY_BUFFER), false))));
    if !mesh.uvs.is_empty() {
        let uv: Vec<f32> = mesh.uvs.iter().flatten().copied().collect();
        attrs.push(("TEXCOORD_0", Json::from(out.floats(&uv, 2, "VEC2", Some(ARRAY_BUFFER), false))));
    }
    // Tangents only when every vertex has one (glTF requires unit tangents throughout).
    if mesh.has_tangents() {
        let t: Vec<f32> = mesh.tangents.iter().flatten().copied().collect();
        attrs.push(("TANGENT", Json::from(out.floats(&t, 4, "VEC4", Some(ARRAY_BUFFER), false))));
    }
    // Vertices of parts drawn from a baked texture set are white (the texture is the colour).
    let set_of = |material: &str| model.extras.textures.iter().find(|(key, _)| key == material).map(|(_, set)| set);
    let mut textured = vec![false; n];
    for p in mesh.parts.iter().filter(|p| set_of(&p.material).is_some()) {
        for &i in &mesh.indices[p.first_index as usize..(p.first_index + p.index_count) as usize] {
            textured[i as usize] = true;
        }
    }
    // Alpha is the wind's weight, never opacity: 1 in COLOR_0, the weights in their own attribute.
    let col: Vec<f32> = mesh.colors.iter().zip(&textured).flat_map(|(c, white)| if *white { [1.0; 4] } else { [srgb8_to_linear(c[0]), srgb8_to_linear(c[1]), srgb8_to_linear(c[2]), 1.0] }).collect();
    attrs.push(("COLOR_0", Json::from(out.floats(&col, 4, "VEC4", Some(ARRAY_BUFFER), false))));
    if mesh.colors.iter().any(|c| c[3] != 255) {
        let wind: Vec<f32> = mesh.colors.iter().map(|c| c[3] as f32 / 255.0).collect();
        attrs.push((WIND_ATTRIBUTE, Json::from(out.floats(&wind, 1, "SCALAR", Some(ARRAY_BUFFER), false))));
    }
    if mesh.is_skinned() {
        let j: Vec<u8> = mesh.joints.iter().flatten().copied().collect();
        let v = out.view(&j, Some(ARRAY_BUFFER));
        attrs.push(("JOINTS_0", Json::from(out.accessor(v, 0, 5121, n, "VEC4", false, None))));
        let w: Vec<u8> = mesh.weights.iter().flatten().copied().collect();
        let v = out.view(&w, Some(ARRAY_BUFFER));
        attrs.push(("WEIGHTS_0", Json::from(out.accessor(v, 0, 5121, n, "VEC4", true, None))));
    }
    let attributes = Json::obj(attrs);

    // Both legacy and blendshape deltas index LOD 0 only.
    let mut morph_targets_json: Vec<Json> = Vec::new();
    let mut morph_weights: Vec<f32> = Vec::new();
    let mut morph_target_names: Vec<String> = Vec::new();
    if input.lod == 0 {
        for (name, deltas) in model.extras.active_morph_targets() {
            let mut dpos = vec![0.0f32; n * 3];
            let mut dnrm = vec![0.0f32; n * 3];
            for d in deltas {
                let vi = d.vert as usize;
                if vi >= n {
                    return Err(gerr(
                        C::InvalidData,
                        "morphs",
                        format!("morph target '{name}' vertex {} out of range ({n})", d.vert),
                    ));
                }
                if !d.dpos.iter().all(|v| v.is_finite()) || !d.dnrm.iter().all(|v| v.is_finite()) {
                    return Err(gerr(
                        C::InvalidData,
                        "morphs",
                        format!("morph target '{name}' vertex {} has non-finite delta", d.vert),
                    ));
                }
                for k in 0..3 {
                    dpos[vi * 3 + k] += d.dpos[k];
                    dnrm[vi * 3 + k] += d.dnrm[k];
                }
            }
            let pos_acc = out.floats(&dpos, 3, "VEC3", Some(ARRAY_BUFFER), true);
            let nrm_acc = out.floats(&dnrm, 3, "VEC3", Some(ARRAY_BUFFER), false);
            morph_targets_json.push(Json::obj([
                ("POSITION", Json::from(pos_acc)),
                ("NORMAL", Json::from(nrm_acc)),
            ]));
            morph_weights.push(0.0);
            morph_target_names.push(name.to_owned());
        }
    }

    // Indices: one view, one accessor per part.
    let wide = n >= 65535;
    let ibytes: Vec<u8> = if wide { mesh.indices.iter().flat_map(|i| i.to_le_bytes()).collect() } else { mesh.indices.iter().flat_map(|&i| (i as u16).to_le_bytes()).collect() };
    let iview = out.view(&ibytes, Some(ELEMENT_ARRAY_BUFFER));
    let isz = if wide { 4 } else { 2 };
    let mut materials: Vec<Json> = Vec::new();
    let mut mat_names: Vec<&str> = Vec::new();
    let mut ext_strength = false;
    let mut primitives = Vec::new();
    // Baked texture sets as PNG images, each set once (several materials may share one).
    let mut images: Vec<Json> = Vec::new();
    let mut textures: Vec<Json> = Vec::new();
    let mut sets: Vec<(u64, TextureSlots)> = Vec::new();
    // (A set's emissive image is written only when a preset that uses the set emits: the
    // engine draws no emission otherwise, and an image no material names is dead weight.)
    let emits = |set: &specula_model::texgraph::TextureSet| {
        mesh.parts.iter().any(|p| set_of(&p.material).is_some_and(|s| s.hash == set.hash) && model.materials.iter().any(|(name, preset)| name == &p.material && preset.emissive > 0.0))
    };
    let mut slots_of = |out: &mut Out, set: &specula_model::texgraph::TextureSet| -> TextureSlots {
        if let Some((_, slots)) = sets.iter().find(|(hash, _)| *hash == set.hash) {
            return *slots;
        }
        let mut image = |out: &mut Out, rgba: &[u8], what: &str| -> usize {
            let png = specula_core::png::encode_rgba8(set.size, set.size, rgba, specula_core::deflate::Level::Default);
            let view = out.view(&png, None);
            images.push(Json::obj([("name", Json::Str(format!("{}_{what}", set.name))), ("mimeType", Json::Str("image/png".into())), ("bufferView", Json::from(view))]));
            textures.push(Json::obj([("sampler", Json::from(0u32)), ("source", Json::from(images.len() - 1))]));
            textures.len() - 1
        };
        let slots = TextureSlots {
            base_color: image(out, &set.base_color, "base_color"),
            normal: set.normal.as_deref().map(|n| image(out, n, "normal")),
            metallic_roughness: image(out, &set.metallic_roughness, "metallic_roughness"),
            emissive: set.emissive.as_deref().filter(|_| emits(set)).map(|e| image(out, e, "emissive")),
            alpha_cutoff: set.alpha_cutoff,
        };
        sets.push((set.hash, slots));
        slots
    };
    for p in &mesh.parts {
        let mi = match mat_names.iter().position(|m| *m == p.material) {
            Some(i) => i,
            None => {
                let preset = model.materials.iter().find(|(name, _)| name == &p.material).map(|(_, p)| p).ok_or_else(|| gerr(C::MissingField, "materials", format!("no preset for part material '{}'", p.material)))?;
                let tex = set_of(&p.material).map(|set| slots_of(&mut out, set));
                materials.push(material_json(&p.material, preset, tex, &mut ext_strength));
                mat_names.push(&p.material);
                mat_names.len() - 1
            }
        };
        let acc = out.accessor(iview, p.first_index as usize * isz, if wide { 5125 } else { 5123 }, p.index_count as usize, "SCALAR", false, None);
        let mut prim = vec![("attributes", attributes.clone()), ("indices", Json::from(acc)), ("material", Json::from(mi)), ("mode", Json::from(4u32))];
        if !morph_targets_json.is_empty() {
            prim.push(("targets", Json::Arr(morph_targets_json.clone())));
        }
        if let Some(bit) = p.zone_bit.filter(|&b| b < 32) {
            prim.push(("extras", Json::obj([("specula", Json::obj([("zone_bit", Json::from(u32::from(bit)))]))])));
        }
        primitives.push(Json::obj(prim));
    }

    // Nodes: the mesh node, then one node per bone, then one node per landmark/socket.
    let mut mesh_node = vec![("name", Json::Str(model.name.clone())), ("mesh", Json::from(0u32))];
    let mut nodes = Vec::new();
    let mut scene_nodes = vec![Json::from(0u32)];
    let mut skins = Vec::new();
    let mut animations = Vec::new();
    let bone_count = skel.map_or(0, Skeleton::len);
    let socket_base = 1 + bone_count;
    let mut bone_socket_children: Vec<Vec<usize>> = vec![Vec::new(); bone_count];
    let mut root_socket_nodes: Vec<usize> = Vec::new();
    let mut socket_nodes: Vec<Json> = Vec::new();
    for (li, lm) in model.extras.landmarks.iter().enumerate() {
        let is_declared = model.extras.declared_sockets.contains(&li);
        if !is_declared && is_internal_anatomy_landmark(&lm.name) {
            continue;
        }
        let ni = socket_base + socket_nodes.len();
        let (pos, frame) = match (skel, lm.bone_idx) {
            (Some(s), Some(bi)) if (bi as usize) < s.len() => {
                let b = bi as usize;
                bone_socket_children[b].push(ni);
                let ibm = &s.inverse_bind[b];
                let lp = ibm.apply_point(lm.pos);
                let lf = [
                    ibm.apply_vector(lm.frame[0]),
                    ibm.apply_vector(lm.frame[1]),
                    ibm.apply_vector(lm.frame[2]),
                ];
                (lp, lf)
            }
            _ => {
                root_socket_nodes.push(ni);
                (lm.pos, lm.frame)
            }
        };
        let rot = basis_to_unit_quat(frame);
        let mut sn = vec![("name", Json::Str(lm.name.clone()))];
        if pos != [0.0; 3] {
            sn.push(("translation", Json::arr(pos.map(Json::from))));
        }
        if rot != QID {
            sn.push(("rotation", Json::arr(rot.map(Json::from))));
        }
        sn.push((
            "extras",
            Json::obj([(
                "specula",
                Json::obj([("socket", Json::obj([("radius_m", Json::from(lm.radius_m))]))]),
            )]),
        ));
        socket_nodes.push(Json::obj(sn));
    }
    if let Some(s) = skel {
        if mesh.is_skinned() {
            mesh_node.push(("skin", Json::from(0u32)));
        }
        nodes.push(Json::obj(mesh_node));
        for i in 0..s.len() {
            let r = &s.rest[i];
            let mut b = vec![("name", Json::Str(s.names[i].clone()))];
            let mut kids: Vec<Json> = (0..s.len()).filter(|&c| s.parents[c] == Some(i as u16)).map(|c| Json::from(c + 1)).collect();
            kids.extend(bone_socket_children[i].iter().map(|&ni| Json::from(ni)));
            if !kids.is_empty() {
                b.push(("children", Json::Arr(kids)));
            }
            if r.t != [0.0; 3] {
                b.push(("translation", Json::arr(r.t.map(Json::from))));
            }
            if r.r != QID {
                b.push(("rotation", Json::arr(r.r.map(Json::from))));
            }
            if r.s != [1.0; 3] {
                b.push(("scale", Json::arr(r.s.map(Json::from))));
            }
            b.push(("extras", Json::obj([("specula", Json::obj([("tail", Json::arr(s.tails[i].map(Json::from)))]))])));
            nodes.push(Json::obj(b));
        }
        scene_nodes.push(Json::from(1u32));
        let ibm: Vec<f32> = s.inverse_bind.iter().flat_map(|m| m.to_cols_array()).collect();
        let ibm_acc = out.floats(&ibm, 16, "MAT4", None, false);
        skins.push(Json::obj([("inverseBindMatrices", Json::from(ibm_acc)), ("skeleton", Json::from(1u32)), ("joints", Json::arr((0..s.len()).map(|i| Json::from(i + 1))))]));
        // A clip without tracks (a neutral additive-layer base) has no channels to write: glTF
        // animations need at least one.
        for (ci, clip) in input.clips.iter().enumerate().filter(|(_, c)| !c.tracks.is_empty()) {
            animations.push(animation_json(&mut out, s, clip, ci)?);
        }
    } else {
        nodes.push(Json::obj(mesh_node));
        if !input.clips.is_empty() {
            return Err(gerr(C::MissingField, "clips", "clips need a skeleton (the model has no rig)"));
        }
    }
    nodes.extend(socket_nodes);
    scene_nodes.extend(root_socket_nodes.into_iter().map(Json::from));

    let mut root = vec![("asset", Json::obj([("version", Json::Str("2.0".into())), ("generator", Json::Str("Specula specula-gltf".into()))]))];
    if ext_strength {
        root.push(("extensionsUsed", Json::arr([Json::Str("KHR_materials_emissive_strength".into())])));
    }
    root.push(("scene", Json::from(0u32)));
    root.push(("scenes", Json::arr([Json::obj([("name", Json::Str(model.name.clone())), ("nodes", Json::Arr(scene_nodes))])])));
    root.push(("nodes", Json::Arr(nodes)));
    let mut mesh_json = vec![("name", Json::Str(model.name.clone())), ("primitives", Json::Arr(primitives))];
    if !morph_weights.is_empty() {
        mesh_json.push(("weights", Json::arr(morph_weights.into_iter().map(Json::from))));
    }
    let mut mesh_extras = Vec::new();
    // The wind term (foliage): this engine's own, kept for the way back (other programs
    // ignore extras).
    if let Some(w) = model.wind {
        let wind = Json::obj([("amount", Json::from(w.amount)), ("height", Json::from(w.height)), ("painted", Json::Bool(w.painted))]);
        mesh_extras.push(("specula", Json::obj([("wind", wind)])));
    }
    if !morph_target_names.is_empty() {
        mesh_extras.push(("targetNames", Json::arr(morph_target_names.into_iter().map(Json::Str))));
    }
    if !mesh_extras.is_empty() {
        mesh_json.push(("extras", Json::obj(mesh_extras)));
    }
    root.push(("meshes", Json::arr([Json::obj(mesh_json)])));
    root.push(("materials", Json::Arr(materials)));
    if !images.is_empty() {
        // (Trilinear, repeating: how the engine samples a baked set.)
        root.push(("samplers", Json::arr([Json::obj([("magFilter", Json::from(9729u32)), ("minFilter", Json::from(9987u32)), ("wrapS", Json::from(10497u32)), ("wrapT", Json::from(10497u32))])])));
        root.push(("images", Json::Arr(images)));
        root.push(("textures", Json::Arr(textures)));
    }
    if !skins.is_empty() {
        root.push(("skins", Json::Arr(skins)));
    }
    if !animations.is_empty() {
        root.push(("animations", Json::Arr(animations)));
    }
    root.push(("accessors", Json::Arr(std::mem::take(&mut out.accessors))));
    root.push(("bufferViews", Json::Arr(std::mem::take(&mut out.views))));
    while out.bin.len() % 4 != 0 {
        out.bin.push(0);
    }
    Ok((Json::obj(root), out.bin))
}

/// Returns `true` for auto-derived interior anatomical/skeletal inspection landmarks emitted by
/// `homo_head`, `homo_body`, and `body_plan` (bone centroids, eyeball pupils, oral hinges, etc.),
/// which lie inside the mesh hull and are not external attachment sockets.
fn is_internal_anatomy_landmark(name: &str) -> bool {
    // Hand envelopes include bone-centre probes as well as skin samples. Their
    // radii measure tissue thickness, not clearance for an attached object.
    let mut parts = name.split('.');
    if matches!(parts.next(), Some("hand_l" | "hand_r"))
        && matches!(parts.next(), Some("mcp_pad" | "volar" | "dorsal" | "lateral"))
        && parts.next().is_some()
    {
        return true;
    }
    const PREFIXES: &[&str] = &[
        "bone.", "head.", "body.", "pelvis.", "foot.", "hand.", "thumb.", "index.", "middle.",
        "ring.", "pinky.", "branch.", "mouth.", "trunk.", "anchor.",
    ];
    PREFIXES.iter().any(|p| name.starts_with(p))
}

/// Orthonormalises a right-handed `[right, up, forward]` basis into a unit quaternion.
fn basis_to_unit_quat(frame: [[f32; 3]; 3]) -> [f32; 4] {
    let x = specula_model::math3::normalize(frame[0]);
    if specula_model::math3::length(x) < 0.5 {
        return QID;
    }
    let y_raw = specula_model::math3::sub(
        frame[1],
        specula_model::math3::scale(x, specula_model::math3::dot(frame[1], x)),
    );
    let y = specula_model::math3::normalize(y_raw);
    if specula_model::math3::length(y) < 0.5 {
        return QID;
    }
    let z = specula_model::math3::normalize(specula_model::math3::cross(x, y));
    if specula_model::math3::length(z) < 0.5 {
        return QID;
    }
    let q = qnorm(qfrom_cols([x, y, z]));
    if q.iter().all(|v| v.is_finite()) { q } else { QID }
}

/// Catmull–Rom tangent of key `k` (as `specula_anim::Keys::sample` computes it).
fn cr(times: &[f32], v: &[[f32; 4]], k: usize, wrap: Option<f32>) -> [f32; 4] {
    let n = times.len();
    let closed = wrap.filter(|d| n >= 3 && times[0] == 0.0 && times[n - 1] == *d);
    let (tp, vp) = if k >= 1 {
        (times[k - 1], v[k - 1])
    } else if let Some(d) = closed {
        (times[n - 2] - d, v[n - 2])
    } else {
        (times[k], v[k])
    };
    let (tn, vn) = if k + 1 < n {
        (times[k + 1], v[k + 1])
    } else if let Some(d) = closed {
        (times[1] + d, v[1])
    } else {
        (times[k], v[k])
    };
    let inv = 1.0 / (tn - tp);
    [(vn[0] - vp[0]) * inv, (vn[1] - vp[1]) * inv, (vn[2] - vp[2]) * inv, (vn[3] - vp[3]) * inv]
}

fn animation_json(out: &mut Out, s: &Skeleton, clip: &Clip, ci: usize) -> Result<Json, GltfError> {
    let mut channels = Vec::new();
    let mut samplers = Vec::new();
    let wrap = clip.wrap();
    for (ti, t) in clip.tracks.iter().enumerate() {
        let b = s.find(&t.bone).ok_or_else(|| gerr(C::BadReference, &format!("clips[{ci}].tracks[{ti}].bone"), format!("no bone '{}' in the skeleton", t.bone)))?;
        let rest = s.rest[b];
        let rotation = t.channel == Channel::Rotation;
        // Rest-relative → absolute; rotations made hemisphere-continuous (same rotations).
        let mut abs: Vec<[f32; 4]> = Vec::with_capacity(t.keys.values.len());
        for v in &t.keys.values {
            let a = match t.channel {
                Channel::Translation => [rest.t[0] + v[0], rest.t[1] + v[1], rest.t[2] + v[2], 0.0],
                Channel::Rotation => {
                    let q = if rest.r == QID { *v } else { qmul(rest.r, *v) };
                    // glTF validators want unit quaternions (Specula accepts |q|² within 1e-3).
                    let q = if (qdot(q, q) - 1.0).abs() > 1e-6 { qnorm(q) } else { q };
                    match abs.last() {
                        Some(p) if qdot(*p, q) < 0.0 => qneg(q),
                        _ => q,
                    }
                }
                Channel::Scale => [rest.s[0] * v[0], rest.s[1] * v[1], rest.s[2] * v[2], 0.0],
            };
            abs.push(a);
        }
        let dims = if rotation { 4 } else { 3 };
        let times = &t.keys.times;
        let cubic = t.keys.interp == Interp::Cubic && times.len() >= 2;
        let mut data: Vec<f32> = Vec::with_capacity(abs.len() * dims * if cubic { 3 } else { 1 });
        for (k, a) in abs.iter().enumerate() {
            if cubic {
                let m = cr(times, &abs, k, wrap);
                data.extend_from_slice(&m[..dims]);
                data.extend_from_slice(&a[..dims]);
                data.extend_from_slice(&m[..dims]);
            } else {
                data.extend_from_slice(&a[..dims]);
            }
        }
        let input = out.floats(times, 1, "SCALAR", None, true);
        let output = out.floats(&data, dims, if rotation { "VEC4" } else { "VEC3" }, None, false);
        let interp = match t.keys.interp {
            Interp::Step => "STEP",
            Interp::Cubic if cubic => "CUBICSPLINE",
            _ => "LINEAR",
        };
        samplers.push(Json::obj([("input", Json::from(input)), ("output", Json::from(output)), ("interpolation", Json::Str(interp.into()))]));
        channels.push(Json::obj([("sampler", Json::from(samplers.len() - 1)), ("target", Json::obj([("node", Json::from(b + 1)), ("path", Json::Str(t.channel.name().into()))]))]));
    }
    let full = clip.to_json();
    let mut extras = vec![("loop", Json::Str(clip.looping.name().into())), ("duration", Json::from(clip.duration)), ("distance", Json::from(clip.distance))];
    for k in ["events", "curves"] {
        if let Some(v) = full.get(k).filter(|v| v.as_array().is_some_and(|a| !a.is_empty())) {
            extras.push((k, v.clone()));
        }
    }
    Ok(Json::obj([
        ("name", Json::Str(clip.name.clone())),
        ("channels", Json::Arr(channels)),
        ("samplers", Json::Arr(samplers)),
        ("extras", Json::obj([("specula", Json::obj(extras))])),
    ]))
}

/// A binary glTF (`.glb`) of the model, its skeleton and clips.
pub fn export_glb(input: &ExportInput) -> Result<Vec<u8>, GltfError> {
    let (mut json, bin) = build(input)?;
    json.set("buffers", Json::arr([Json::obj([("byteLength", Json::from(bin.len()))])]));
    let mut text = json.to_string().into_bytes();
    while text.len() % 4 != 0 {
        text.push(b' ');
    }
    let total = 12 + 8 + text.len() + if bin.is_empty() { 0 } else { 8 + bin.len() };
    let total32 = u32::try_from(total).map_err(|_| gerr(C::Limit, "", format!("{total} bytes is too large for a GLB")))?;
    let mut out = Vec::with_capacity(total);
    out.extend_from_slice(&GLB_MAGIC.to_le_bytes());
    out.extend_from_slice(&2u32.to_le_bytes());
    out.extend_from_slice(&total32.to_le_bytes());
    out.extend_from_slice(&(text.len() as u32).to_le_bytes());
    out.extend_from_slice(&CHUNK_JSON.to_le_bytes());
    out.extend_from_slice(&text);
    if !bin.is_empty() {
        out.extend_from_slice(&(bin.len() as u32).to_le_bytes());
        out.extend_from_slice(&CHUNK_BIN.to_le_bytes());
        out.extend_from_slice(&bin);
    }
    Ok(out)
}

/// A `.gltf` JSON text and its binary buffer. With `bin_uri` the JSON refers to that file
/// (write the bytes next to it); without, the buffer is embedded as a base64 data URI and the
/// returned bytes are empty.
pub fn export_gltf(input: &ExportInput, bin_uri: Option<&str>) -> Result<(String, Vec<u8>), GltfError> {
    let (mut json, bin) = build(input)?;
    let uri = match bin_uri {
        Some(u) => u.to_string(),
        None => format!("data:application/octet-stream;base64,{}", base64::encode(&bin)),
    };
    json.set("buffers", Json::arr([Json::obj([("byteLength", Json::from(bin.len())), ("uri", Json::Str(uri))])]));
    Ok((json.to_pretty(), if bin_uri.is_some() { bin } else { Vec::new() }))
}

#[cfg(test)]
mod morph_roundtrip_tests {
    use super::*;
    use crate::{import_bytes, ImportOptions};
    use specula_model::morph::{MorphDelta, MorphTarget};
    use specula_model::{Collider, MeshData, ModelExtras, Part};

    fn morphed_two_part_model() -> Model {
        let mesh = MeshData {
            positions: vec![
                [0.0, 0.0, 0.0],
                [1.0, 0.0, 0.0],
                [1.0, 1.0, 0.0],
                [0.0, 1.0, 0.0],
                [0.5, 0.5, 0.25],
            ],
            normals: vec![[0.0, 0.0, 1.0]; 5],
            colors: vec![[210, 175, 150, 255]; 5],
            indices: vec![0, 1, 4, 1, 2, 4, 2, 3, 4, 3, 0, 4],
            parts: vec![
                Part { material: "skin".into(), first_index: 0, index_count: 6, zone_bit: None },
                Part { material: "lip".into(), first_index: 6, index_count: 6, zone_bit: None },
            ],
            ..MeshData::default()
        };
        let extras = ModelExtras {
            morphs: vec![
                MorphTarget {
                    name: "mouthSmileL".into(),
                    deltas: vec![
                        MorphDelta { vert: 1, dpos: [0.012, 0.018, -0.005], dnrm: [0.08, -0.04, 0.02] },
                        MorphDelta { vert: 4, dpos: [0.006, 0.010, 0.004], dnrm: [-0.03, 0.05, 0.01] },
                    ],
                },
                MorphTarget {
                    name: "jawOpen".into(),
                    deltas: vec![
                        MorphDelta { vert: 0, dpos: [0.0, -0.035, -0.008], dnrm: [0.0, -0.12, 0.04] },
                        MorphDelta { vert: 1, dpos: [0.0, -0.035, -0.008], dnrm: [0.0, -0.12, 0.04] },
                        MorphDelta { vert: 4, dpos: [0.0, -0.015, -0.002], dnrm: [0.0, -0.06, 0.02] },
                    ],
                },
            ],
            ..ModelExtras::default()
        };
        let preset = |c: [f32; 4]| MaterialPreset {
            kind: MaterialKind::Standard,
            color: c,
            roughness: 0.5,
            metallic: 0.0,
            emissive: 0.0,
            specular: 0.25,
            opacity: 1.0,
        };
        Model {
            name: "morphed_face".into(),
            bounds: mesh.bounds(),
            open_edges: mesh.open_edge_count(),
            lods: vec![mesh],
            lod_ratios: vec![1.0],
            collider: Collider::None,
            materials: vec![
                ("skin".into(), preset([0.82, 0.68, 0.58, 1.0])),
                ("lip".into(), preset([0.75, 0.42, 0.40, 1.0])),
            ],
            hash: 0,
            params: Vec::new(),
            seed: 7,
            budget: (None, None),
            notes: Vec::new(),
            rig: None,
            extras,
            wind: None,
        }
    }

    #[test]
    fn live_library_geometry_reaches_sight_and_gltf_instead_of_legacy_fallback() {
        use specula_model::morph::{BlendshapeLibrary, CorrectiveTarget};
        let mut model = morphed_two_part_model();
        let target = |name: &str, x| MorphTarget {
            name: name.into(),
            deltas: vec![MorphDelta { vert: 1, dpos: [x, 0.0, 0.0], dnrm: [0.0; 3] }],
        };
        let corrective = target("corr_smile", 0.006);
        model.extras.blendshapes = Some(BlendshapeLibrary {
            atomic: vec![target("mouthSmileL", 0.021)],
            correctives: vec![CorrectiveTarget {
                name: corrective.name, drivers: vec![], deltas: corrective.deltas,
            }],
        });
        let ir = specula_asset_ir::AssetIR::from_specula_model(&model, None).unwrap();
        let input = ExportInput::new(&model);
        let glb = export_glb(&input).unwrap();
        let (gltf, _) = export_gltf(&input, None).unwrap();
        for bytes in [glb.as_slice(), gltf.as_bytes()] {
            let imported = import_bytes(bytes, None, &ImportOptions::default()).unwrap();
            for targets in [&ir.morph_targets, &imported.morph_targets] {
                assert_eq!(targets.len(), 2);
                for (t, name, x) in [(&targets[0], "mouthSmileL", 0.021), (&targets[1], "corr_smile", 0.006)] {
                    assert_eq!(t.name, name);
                    assert_eq!(t.deltas[0].dpos, [x, 0.0, 0.0]);
                }
            }
        }
    }

    #[test]
    fn model_morph_targets_roundtrip_glb_and_gltf_spec_compliant() {
        let model = morphed_two_part_model();
        let input = ExportInput::new(&model);

        // 1. Verify glTF JSON spec compliance (targets, exact POSITION min/max, weights, targetNames).
        let (gltf_text, bin) = export_gltf(&input, None).expect("export embedded glTF");
        assert!(bin.is_empty());
        let doc = Json::parse(&gltf_text).expect("valid glTF JSON");
        let mesh0 = &doc.get("meshes").and_then(Json::as_array).unwrap()[0];
        let weights = mesh0.get("weights").and_then(Json::as_array).expect("mesh.weights");
        assert_eq!(weights.len(), 2);
        let tnames: Vec<&str> = mesh0
            .get("extras")
            .and_then(|e| e.get("targetNames"))
            .and_then(Json::as_array)
            .expect("extras.targetNames")
            .iter()
            .map(|v| v.as_str().unwrap())
            .collect();
        assert_eq!(tnames, vec!["mouthSmileL", "jawOpen"]);
        let prims = mesh0.get("primitives").and_then(Json::as_array).unwrap();
        assert_eq!(prims.len(), 2);
        let accs = doc.get("accessors").and_then(Json::as_array).unwrap();
        for pr in prims {
            let tgts = pr.get("targets").and_then(Json::as_array).expect("primitive.targets");
            assert_eq!(tgts.len(), 2);
            for tgt in tgts {
                let pa = tgt.get("POSITION").and_then(Json::as_u64).expect("target POSITION") as usize;
                let na = tgt.get("NORMAL").and_then(Json::as_u64).expect("target NORMAL") as usize;
                assert_eq!(accs[pa].get("type").and_then(Json::as_str), Some("VEC3"));
                assert_eq!(accs[pa].get("componentType").and_then(Json::as_u64), Some(5126));
                assert!(accs[pa].get("min").is_some() && accs[pa].get("max").is_some(), "glTF 2.0 requires min/max on morph POSITION");
                assert_eq!(accs[na].get("type").and_then(Json::as_str), Some("VEC3"));
            }
        }
        // Check exact min/max bounds on target 0 (mouthSmileL) POSITION accessor.
        let pa0 = prims[0].get("targets").unwrap().as_array().unwrap()[0].get("POSITION").unwrap().as_u64().unwrap() as usize;
        let lo0: Vec<f32> = accs[pa0].get("min").unwrap().as_array().unwrap().iter().map(|v| v.as_f64().unwrap() as f32).collect();
        let hi0: Vec<f32> = accs[pa0].get("max").unwrap().as_array().unwrap().iter().map(|v| v.as_f64().unwrap() as f32).collect();
        assert!((lo0[0] - 0.0).abs() < 1e-6 && (lo0[1] - 0.0).abs() < 1e-6 && (lo0[2] - (-0.005)).abs() < 1e-6);
        assert!((hi0[0] - 0.012).abs() < 1e-6 && (hi0[1] - 0.018).abs() < 1e-6 && (hi0[2] - 0.004).abs() < 1e-6);

        // 2. Round-trip through BOTH GLB and embedded glTF: zero warnings, bit-accurate deltas (< 1e-5).
        let glb = export_glb(&input).expect("export GLB");
        for (label, payload) in [("glb", glb.as_slice()), ("gltf", gltf_text.as_bytes())] {
            let imp = import_bytes(payload, None, &ImportOptions::default())
                .unwrap_or_else(|e| panic!("{label}: {e}"));
            assert!(imp.warnings.is_empty(), "{label} warnings: {:?}", imp.warnings);
            assert_eq!(imp.morph_targets.len(), 2, "{label}");
            assert_eq!(imp.model.extras.morphs.len(), 2, "{label}");
            for (src, (dst_ir, dst_m)) in model
                .extras
                .morphs
                .iter()
                .zip(imp.morph_targets.iter().zip(&imp.model.extras.morphs))
            {
                assert_eq!(dst_ir.name, src.name, "{label}");
                assert_eq!(dst_m.name, src.name, "{label}");
                assert_eq!(dst_ir.deltas.len(), src.deltas.len(), "{label}/{}", src.name);
                assert_eq!(dst_m.deltas.len(), src.deltas.len(), "{label}/{}", src.name);
                for (sd, (dd_ir, dd_m)) in src.deltas.iter().zip(dst_ir.deltas.iter().zip(&dst_m.deltas)) {
                    assert_eq!(dd_ir.vert, sd.vert, "{label}/{}", src.name);
                    assert_eq!(dd_m.vert, sd.vert, "{label}/{}", src.name);
                    for k in 0..3 {
                        assert!((dd_ir.dpos[k] - sd.dpos[k]).abs() < 1e-5, "{label}/{} dpos", src.name);
                        assert!((dd_ir.dnrm[k] - sd.dnrm[k]).abs() < 1e-5, "{label}/{} dnrm", src.name);
                        assert!((dd_m.dpos[k] - sd.dpos[k]).abs() < 1e-5, "{label}/{} model dpos", src.name);
                        assert!((dd_m.dnrm[k] - sd.dnrm[k]).abs() < 1e-5, "{label}/{} model dnrm", src.name);
                    }
                }
            }
        }
    }
}
