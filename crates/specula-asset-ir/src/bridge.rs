//! Lossless bidirectional bridge between `specula_model::Model` (+ `specula_anim::Skeleton`)
//! and canonical [`AssetIR`].
//!
//! All colour conversions (`sRGB8 <-> linear`) and orientation conversions
//! (`ModelLandmark::frame <-> SocketIR::rotation`) use `specula_core::dmath` and IEEE basic
//! operations only, guaranteeing bit-identical results across platforms.

use std::collections::BTreeMap;
use std::fmt;
use std::sync::{Arc, OnceLock};

use specula_anim::math::{self as amath, Affine, Transform};
use specula_anim::Skeleton;
use specula_core::dmath;
use specula_core::hash::StableHasher;
use specula_model::math3;
use specula_model::texgraph::TextureSet;
use specula_model::{
    Bone, Bounds, Collider, MaterialKind, MaterialPreset, MeshData, Model, ModelExtras,
    ModelLandmark, Part, Rig,
};

use crate::ir::{
    canon_f32, canon_quat, AlphaModeIR, AssetIR, ColliderIR, CoordinateSystem, GeometryIR, JointIR,
    MaterialSlotIR, MetaValue, MorphDeltaIR, MorphTargetIR, SkeletonIR, SkinWeightsIR, SocketIR,
    SubmeshIR, TextureColorSpace, TextureIR, TextureSemantic, ASSET_IR_VERSION,
};

/// Error returned when converting between `specula_model` / `specula_anim` types and [`AssetIR`].
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct BridgeError {
    pub path: String,
    pub message: String,
}

impl BridgeError {
    pub fn new(path: impl Into<String>, message: impl Into<String>) -> Self {
        BridgeError { path: path.into(), message: message.into() }
    }
}

impl fmt::Display for BridgeError {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        if self.path.is_empty() {
            f.write_str(&self.message)
        } else {
            write!(f, "{}: {}", self.path, self.message)
        }
    }
}

impl std::error::Error for BridgeError {}

// ── Deterministic sRGB <-> linear colour conversion ─────────────────────────────────────────

fn decode_srgb(s: f32) -> f32 {
    if s <= 0.040_45 {
        s / 12.92
    } else {
        dmath::pow((s + 0.055) / 1.055, 2.4)
    }
}

fn encode_srgb(x: f32) -> f32 {
    let x = x.clamp(0.0, 1.0);
    if x <= 0.003_130_8 {
        x * 12.92
    } else {
        1.055 * dmath::pow(x, 1.0 / 2.4) - 0.055
    }
}

struct SrgbTables {
    linear: [f32; 256],
    thresholds: [f32; 255],
}

fn srgb_tables() -> &'static SrgbTables {
    static TABLES: OnceLock<SrgbTables> = OnceLock::new();
    TABLES.get_or_init(|| {
        let mut t = SrgbTables { linear: [0.0; 256], thresholds: [0.0; 255] };
        for (k, v) in t.linear.iter_mut().enumerate() {
            *v = decode_srgb(k as f32 / 255.0);
        }
        for (k, v) in t.thresholds.iter_mut().enumerate() {
            *v = decode_srgb((k as f32 + 0.5) / 255.0);
        }
        t
    })
}

/// Deterministic sRGB8 code to linear `0.0..=1.0`.
pub fn srgb8_to_linear(c: u8) -> f32 {
    srgb_tables().linear[c as usize]
}

/// Deterministic linear `0.0..=1.0` to sRGB8 code (exact round-trip inverse of [`srgb8_to_linear`]).
pub fn linear_to_srgb8(x: f32) -> u8 {
    if x.is_nan() || x <= 0.0 {
        return 0;
    }
    srgb_tables().thresholds.partition_point(|&t| t <= x) as u8
}

fn unorm8(x: f32) -> u8 {
    if x.is_nan() || x <= 0.0 {
        return 0;
    }
    dmath::round(x.min(1.0) * 255.0) as u8
}

// ── Deterministic orthonormal basis <-> unit quaternion ───────────────────────────────────────

/// Converts a right-handed orthonormal basis `[right, up, forward]` to a canonical unit
/// quaternion `[x, y, z, w]` (`w >= 0`), orthonormalizing inputs deterministically.
pub fn basis_to_quat(frame: [[f32; 3]; 3]) -> [f32; 4] {
    let mut r = math3::normalize(frame[0]);
    if math3::dot(r, r) < 0.5 {
        r = [1.0, 0.0, 0.0];
    }
    let u_proj = math3::sub(frame[1], math3::scale(r, math3::dot(frame[1], r)));
    let mut u = math3::normalize(u_proj);
    if math3::dot(u, u) < 0.5 {
        u = math3::perpendicular(r);
    }
    let f = math3::normalize(math3::cross(r, u));
    canon_quat(amath::qfrom_cols([r, u, f]))
}

/// Converts a unit quaternion `[x, y, z, w]` into a right-handed orthonormal basis
/// `[right, up, forward]` (matrix columns).
pub fn quat_to_basis(q: [f32; 4]) -> [[f32; 3]; 3] {
    let c = amath::qcols(amath::qnorm(q));
    [
        [canon_f32(c[0][0]), canon_f32(c[0][1]), canon_f32(c[0][2])],
        [canon_f32(c[1][0]), canon_f32(c[1][1]), canon_f32(c[1][2])],
        [canon_f32(c[2][0]), canon_f32(c[2][1]), canon_f32(c[2][2])],
    ]
}

fn affine_to_col_major(a: &Affine) -> [f32; 16] {
    [
        a.cols[0][0], a.cols[0][1], a.cols[0][2], 0.0,
        a.cols[1][0], a.cols[1][1], a.cols[1][2], 0.0,
        a.cols[2][0], a.cols[2][1], a.cols[2][2], 0.0,
        a.t[0], a.t[1], a.t[2], 1.0,
    ]
}

fn col_major_to_affine(m: [f32; 16]) -> Affine {
    Affine {
        cols: [[m[0], m[1], m[2]], [m[4], m[5], m[6]], [m[8], m[9], m[10]]],
        t: [m[12], m[13], m[14]],
    }
}

// ── Geometry conversion helpers ─────────────────────────────────────────────────────────────

fn mesh_to_geometry(
    mesh: &MeshData,
    materials: &mut Vec<MaterialSlotIR>,
    mat_index: &mut BTreeMap<String, usize>,
) -> GeometryIR {
    let colors: Vec<[f32; 4]> = mesh
        .colors
        .iter()
        .map(|&[r, g, b, a]| {
            [srgb8_to_linear(r), srgb8_to_linear(g), srgb8_to_linear(b), a as f32 / 255.0]
        })
        .collect();

    let uv_channels = if mesh.uvs.is_empty() { Vec::new() } else { vec![mesh.uvs.clone()] };

    let skin = if mesh.is_skinned() {
        let joints = mesh
            .joints
            .iter()
            .map(|&[a, b, c, d]| [u16::from(a), u16::from(b), u16::from(c), u16::from(d)])
            .collect();
        let weights = mesh
            .weights
            .iter()
            .map(|&[a, b, c, d]| [a as f32 / 255.0, b as f32 / 255.0, c as f32 / 255.0, d as f32 / 255.0])
            .collect();
        Some(SkinWeightsIR::Four { joints, weights })
    } else {
        None
    };

    let mut submeshes = Vec::with_capacity(mesh.parts.len());
    for part in &mesh.parts {
        let m_idx = match mat_index.get(&part.material) {
            Some(&idx) => idx,
            None => {
                let idx = materials.len();
                materials.push(MaterialSlotIR { name: part.material.clone(), ..MaterialSlotIR::default() });
                mat_index.insert(part.material.clone(), idx);
                idx
            }
        };
        submeshes.push(SubmeshIR {
            name: part.material.clone(),
            material_index: m_idx,
            first_index: part.first_index,
            index_count: part.index_count,
            zone_bit: None,
        });
    }

    GeometryIR {
        positions: mesh.positions.clone(),
        normals: mesh.normals.clone(),
        tangents: mesh.tangents.clone(),
        bitangents: Vec::new(),
        uv_channels,
        colors,
        skin,
        indices: mesh.indices.clone(),
        submeshes,
    }
}

fn quantize_weights_u8(weights: [f32; 4]) -> [u8; 4] {
    let clean: [f64; 4] = [
        if weights[0].is_finite() && weights[0] > 0.0 { f64::from(weights[0]) } else { 0.0 },
        if weights[1].is_finite() && weights[1] > 0.0 { f64::from(weights[1]) } else { 0.0 },
        if weights[2].is_finite() && weights[2] > 0.0 { f64::from(weights[2]) } else { 0.0 },
        if weights[3].is_finite() && weights[3] > 0.0 { f64::from(weights[3]) } else { 0.0 },
    ];
    let sum: f64 = clean[0] + clean[1] + clean[2] + clean[3];
    if !sum.is_finite() || sum <= 1e-12 {
        return [255, 0, 0, 0];
    }
    let scale = 255.0 / sum;
    let scaled: [f64; 4] = [
        clean[0] * scale,
        clean[1] * scale,
        clean[2] * scale,
        clean[3] * scale,
    ];
    // Fast exact path for already-quantized weights that round directly to sum 255.
    let rounded: [u16; 4] = [
        dmath::round_f64(scaled[0]) as u16,
        dmath::round_f64(scaled[1]) as u16,
        dmath::round_f64(scaled[2]) as u16,
        dmath::round_f64(scaled[3]) as u16,
    ];
    if rounded[0] + rounded[1] + rounded[2] + rounded[3] == 255 {
        return [rounded[0] as u8, rounded[1] as u8, rounded[2] as u8, rounded[3] as u8];
    }
    // Largest-remainder deterministic distribution so weights always sum to 255.
    let mut base = [0u16; 4];
    let mut rem = [(0.0f64, 0usize); 4];
    let mut total = 0u16;
    for k in 0..4 {
        let fl = dmath::floor_f64(scaled[k]);
        base[k] = fl as u16;
        total += base[k];
        rem[k] = (scaled[k] - fl, k);
    }
    rem.sort_by(|a, b| b.0.total_cmp(&a.0).then_with(|| a.1.cmp(&b.1)));
    let need = 255u16.saturating_sub(total) as usize;
    for &(_, k) in rem.iter().take(need.min(4)) {
        base[k] += 1;
    }
    [base[0] as u8, base[1] as u8, base[2] as u8, base[3] as u8]
}

fn geometry_to_mesh(geom: &GeometryIR, materials: &[MaterialSlotIR]) -> Result<MeshData, BridgeError> {
    let colors: Vec<[u8; 4]> = if geom.colors.is_empty() {
        vec![[255, 255, 255, 255]; geom.positions.len()]
    } else {
        geom.colors
            .iter()
            .map(|&[r, g, b, a]| [linear_to_srgb8(r), linear_to_srgb8(g), linear_to_srgb8(b), unorm8(a)])
            .collect()
    };

    let uvs = geom.uv_channels.first().cloned().unwrap_or_default();

    let (joints, weights) = match &geom.skin {
        None => (Vec::new(), Vec::new()),
        Some(SkinWeightsIR::Four { joints, weights }) => {
            let mut out_j = Vec::with_capacity(joints.len());
            let mut out_w = Vec::with_capacity(weights.len());
            for (v, (&j, &w)) in joints.iter().zip(weights.iter()).enumerate() {
                let mut jb = [0u8; 4];
                for k in 0..4 {
                    if j[k] > 255 {
                        return Err(BridgeError::new(
                            format!("geometry.skin[{v}]"),
                            format!("joint index {} exceeds specula_model u8 limit (255)", j[k]),
                        ));
                    }
                    jb[k] = j[k] as u8;
                }
                out_j.push(jb);
                out_w.push(quantize_weights_u8(w));
            }
            (out_j, out_w)
        }
        Some(SkinWeightsIR::Eight { joints, weights }) => {
            let mut out_j = Vec::with_capacity(joints.len());
            let mut out_w = Vec::with_capacity(weights.len());
            for (v, (&j, &w)) in joints.iter().zip(weights.iter()).enumerate() {
                let mut pairs: [(u16, f32); 8] = std::array::from_fn(|k| {
                    let wk = if w[k].is_finite() && w[k] > 0.0 { w[k] } else { 0.0 };
                    (j[k], wk)
                });
                pairs.sort_by(|a, b| b.1.total_cmp(&a.1).then_with(|| a.0.cmp(&b.0)));
                let mut jb = [0u8; 4];
                let mut wf = [0.0f32; 4];
                for k in 0..4 {
                    if pairs[k].0 > 255 {
                        return Err(BridgeError::new(
                            format!("geometry.skin[{v}]"),
                            format!("joint index {} exceeds specula_model u8 limit (255)", pairs[k].0),
                        ));
                    }
                    jb[k] = pairs[k].0 as u8;
                    wf[k] = pairs[k].1;
                }
                out_j.push(jb);
                out_w.push(quantize_weights_u8(wf));
            }
            (out_j, out_w)
        }
    };

    let mut parts = Vec::with_capacity(geom.submeshes.len());
    for (i, sub) in geom.submeshes.iter().enumerate() {
        let mat_name = materials
            .get(sub.material_index)
            .map(|m| m.name.clone())
            .ok_or_else(|| {
                BridgeError::new(
                    format!("geometry.submeshes[{i}].material_index"),
                    format!("material index {} out of range ({})", sub.material_index, materials.len()),
                )
            })?;
        parts.push(Part { material: mat_name, first_index: sub.first_index, index_count: sub.index_count, zone_bit: None });
    }

    Ok(MeshData {
        positions: geom.positions.clone(),
        normals: geom.normals.clone(),
        colors,
        indices: geom.indices.clone(),
        parts,
        joints,
        weights,
        uvs,
        tangents: geom.tangents.clone(),
        tri_loops: Vec::new(),
        part_tris: Vec::new(),
    })
}

fn build_mesh_provenance(mesh: &MeshData) -> Option<crate::provenance::ProvenanceTableIR> {
    let mut table = if mesh.tri_loops.is_empty() {
        crate::provenance::ProvenanceTableIR::default()
    } else {
        crate::provenance::ProvenanceTableIR::from_tri_loops(&mesh.tri_loops, &mesh.indices)
    };
    if !mesh.part_tris.is_empty() {
        table.merge_entries(crate::provenance::ProvenanceTableIR::from_part_tris(&mesh.part_tris, &mesh.indices));
    }
    (!table.is_empty()).then_some(table)
}

// ── Skeleton & Landmark conversion helpers ──────────────────────────────────────────────────

fn skeleton_to_ir(skel: &Skeleton) -> SkeletonIR {
    let mut joints = Vec::with_capacity(skel.len());
    for i in 0..skel.len() {
        joints.push(JointIR {
            name: skel.names[i].clone(),
            parent: skel.parents[i],
            bind_translation: skel.rest[i].t,
            bind_rotation: canon_quat(skel.rest[i].r),
            bind_scale: skel.rest[i].s,
            inverse_bind_matrix: affine_to_col_major(&skel.inverse_bind[i]),
            tail_hint: Some(skel.tails[i]),
        });
    }
    SkeletonIR { joints }
}

fn landmark_to_socket(
    lm: &ModelLandmark,
    skel: Option<&SkeletonIR>,
    world: &[Affine],
) -> SocketIR {
    let lm_rot = basis_to_quat(lm.frame);
    if let (Some(idx), Some(s)) = (lm.bone_idx, skel) {
        if let (Some(joint), Some(bone_world)) = (s.joints.get(idx as usize), world.get(idx as usize)) {
            if let Some(inv_parent) = amath::inverse(bone_world) {
                let local_pos = inv_parent.apply_point(lm.pos);
                let lm_aff = Affine { cols: lm.frame, t: lm.pos };
                let local_aff = amath::compose(&inv_parent, &lm_aff);
                let local_rot = canon_quat(amath::rotation_of(&local_aff));
                return SocketIR {
                    name: lm.name.clone(),
                    parent_joint: Some(joint.name.clone()),
                    position: local_pos,
                    rotation: local_rot,
                    scale: [1.0, 1.0, 1.0],
                    radius_m: lm.radius_m,
                    sweep_envelope: None,
                    tags: BTreeMap::new(),
                };
            }
        }
    }
    SocketIR {
        name: lm.name.clone(),
        parent_joint: None,
        position: lm.pos,
        rotation: lm_rot,
        scale: [1.0, 1.0, 1.0],
        radius_m: lm.radius_m,
        sweep_envelope: None,
        tags: BTreeMap::new(),
    }
}

fn socket_to_landmark(
    socket: &SocketIR,
    skel: Option<&SkeletonIR>,
    world: &[Affine],
) -> ModelLandmark {
    if let (Some(parent_name), Some(s)) = (&socket.parent_joint, skel) {
        if let Some(idx) = s.find(parent_name) {
            if let Some(bone_world) = world.get(idx) {
                let local_aff = socket.local_transform().to_affine();
                let world_aff = amath::compose(bone_world, &local_aff);
                let world_rot = amath::rotation_of(&world_aff);
                return ModelLandmark {
                    name: socket.name.clone(),
                    bone_idx: Some(idx as u16),
                    pos: world_aff.t,
                    frame: quat_to_basis(world_rot),
                    radius_m: socket.radius_m,
                };
            }
        }
    }
    ModelLandmark {
        name: socket.name.clone(),
        bone_idx: None,
        pos: socket.position,
        frame: quat_to_basis(socket.rotation),
        radius_m: socket.radius_m,
    }
}

// ── Material & TextureSet conversion helpers ────────────────────────────────────────────────

fn preset_to_slot(name: &str, preset: &MaterialPreset) -> MaterialSlotIR {
    let base_lin = [
        decode_srgb(preset.color[0].clamp(0.0, 1.0)),
        decode_srgb(preset.color[1].clamp(0.0, 1.0)),
        decode_srgb(preset.color[2].clamp(0.0, 1.0)),
        preset.color[3],
    ];
    let mut extra = BTreeMap::new();
    extra.insert(
        "specula.material_kind".to_owned(),
        MetaValue::Str(match preset.kind {
            MaterialKind::Standard => "standard".to_owned(),
            MaterialKind::Glass => "glass".to_owned(),
        }),
    );
    extra.insert("specula.opacity".to_owned(), MetaValue::Float(f64::from(preset.opacity)));

    MaterialSlotIR {
        name: name.to_owned(),
        base_color_factor: base_lin,
        metallic_factor: preset.metallic,
        roughness_factor: preset.roughness,
        emissive_factor: if preset.emissive > 0.0 {
            [base_lin[0], base_lin[1], base_lin[2]]
        } else {
            [0.0, 0.0, 0.0]
        },
        emissive_strength: preset.emissive,
        specular_factor: preset.specular,
        alpha_mode: match preset.kind {
            MaterialKind::Standard => AlphaModeIR::Opaque,
            MaterialKind::Glass => AlphaModeIR::Blend,
        },
        double_sided: false,
        base_color_texture: None,
        normal_texture: None,
        metallic_roughness_texture: None,
        occlusion_texture: None,
        emissive_texture: None,
        material_swaps: BTreeMap::new(),
        extra,
    }
}

fn slot_to_preset(slot: &MaterialSlotIR) -> MaterialPreset {
    let kind = match slot.extra.get("specula.material_kind") {
        Some(MetaValue::Str(s)) if s == "glass" => MaterialKind::Glass,
        Some(MetaValue::Str(s)) if s == "standard" => MaterialKind::Standard,
        _ => match slot.alpha_mode {
            AlphaModeIR::Blend => MaterialKind::Glass,
            _ => MaterialKind::Standard,
        },
    };
    let opacity = match slot.extra.get("specula.opacity") {
        Some(MetaValue::Float(v)) => *v as f32,
        _ => slot.base_color_factor[3],
    };
    MaterialPreset {
        kind,
        color: [
            encode_srgb(slot.base_color_factor[0]),
            encode_srgb(slot.base_color_factor[1]),
            encode_srgb(slot.base_color_factor[2]),
            slot.base_color_factor[3],
        ],
        roughness: slot.roughness_factor,
        metallic: slot.metallic_factor,
        emissive: slot.emissive_strength,
        specular: slot.specular_factor,
        opacity,
    }
}

// ── Public AssetIR bridge methods ───────────────────────────────────────────────────────────

impl AssetIR {
    /// Losslessly converts a `specula_model::Model` (and optional `specula_anim::Skeleton`) into
    /// a canonical [`AssetIR`].
    pub fn from_specula_model(
        model: &Model,
        skeleton: Option<&Skeleton>,
    ) -> Result<AssetIR, BridgeError> {
        let mut materials = Vec::with_capacity(model.materials.len());
        let mut mat_index = BTreeMap::new();
        for (name, preset) in &model.materials {
            let idx = materials.len();
            materials.push(preset_to_slot(name, preset));
            mat_index.insert(name.clone(), idx);
        }

        let mut textures = Vec::new();
        let mut tex_set_records = Vec::new();
        for (key, tex_set) in &model.extras.textures {
            let base_idx = textures.len();
            textures.push(TextureIR {
                name: format!("{key}.base_color"),
                width: tex_set.size,
                height: tex_set.size,
                color_space: TextureColorSpace::Srgb,
                semantic: TextureSemantic::BaseColor,
                rgba8: tex_set.base_color.clone(),
                uri: None,
            });
            let mr_idx = textures.len();
            textures.push(TextureIR {
                name: format!("{key}.metallic_roughness"),
                width: tex_set.size,
                height: tex_set.size,
                color_space: TextureColorSpace::Linear,
                semantic: TextureSemantic::MetallicRoughness,
                rgba8: tex_set.metallic_roughness.clone(),
                uri: None,
            });
            let norm_idx = tex_set.normal.as_ref().map(|bytes| {
                let idx = textures.len();
                textures.push(TextureIR {
                    name: format!("{key}.normal"),
                    width: tex_set.size,
                    height: tex_set.size,
                    color_space: TextureColorSpace::Linear,
                    semantic: TextureSemantic::Normal,
                    rgba8: bytes.clone(),
                    uri: None,
                });
                idx
            });
            let em_idx = tex_set.emissive.as_ref().map(|bytes| {
                let idx = textures.len();
                textures.push(TextureIR {
                    name: format!("{key}.emissive"),
                    width: tex_set.size,
                    height: tex_set.size,
                    color_space: TextureColorSpace::Srgb,
                    semantic: TextureSemantic::Emissive,
                    rgba8: bytes.clone(),
                    uri: None,
                });
                idx
            });

            if let Some(&m_idx) = mat_index.get(key) {
                let slot = &mut materials[m_idx];
                slot.base_color_texture = Some(base_idx);
                slot.metallic_roughness_texture = Some(mr_idx);
                slot.normal_texture = norm_idx;
                slot.emissive_texture = em_idx;
                if tex_set.alpha_cutoff > 0.0 && matches!(slot.alpha_mode, AlphaModeIR::Opaque) {
                    slot.alpha_mode = AlphaModeIR::Mask { cutoff: tex_set.alpha_cutoff };
                }
            }

            let mut rec = BTreeMap::new();
            rec.insert("key".to_owned(), MetaValue::Str(key.clone()));
            rec.insert("name".to_owned(), MetaValue::Str(tex_set.name.clone()));
            rec.insert("size".to_owned(), MetaValue::Int(i64::from(tex_set.size)));
            rec.insert("base_color_idx".to_owned(), MetaValue::Int(base_idx as i64));
            rec.insert("mr_idx".to_owned(), MetaValue::Int(mr_idx as i64));
            if let Some(n) = norm_idx {
                rec.insert("normal_idx".to_owned(), MetaValue::Int(n as i64));
            }
            if let Some(e) = em_idx {
                rec.insert("emissive_idx".to_owned(), MetaValue::Int(e as i64));
            }
            rec.insert("alpha_cutoff".to_owned(), MetaValue::Float(f64::from(tex_set.alpha_cutoff)));
            rec.insert("hash".to_owned(), MetaValue::Str(format!("{:016x}", tex_set.hash)));
            rec.insert("work".to_owned(), MetaValue::Int(tex_set.work as i64));
            tex_set_records.push(MetaValue::Map(rec));
        }

        let geometry = match model.lods.first() {
            Some(m) => mesh_to_geometry(m, &mut materials, &mut mat_index),
            None => GeometryIR::default(),
        };
        let lods = model
            .lods
            .iter()
            .skip(1)
            .map(|m| mesh_to_geometry(m, &mut materials, &mut mat_index))
            .collect();

        let skel_ir = if let Some(s) = skeleton {
            Some(skeleton_to_ir(s))
        } else if let Some(rig) = &model.rig {
            let derived = Skeleton::from_rig(rig)
                .map_err(|e| BridgeError::new("rig", format!("invalid rig: {e}")))?;
            Some(skeleton_to_ir(&derived))
        } else {
            None
        };

        let world_bones = skel_ir.as_ref().map(SkeletonIR::world_transforms).unwrap_or_default();
        let sockets = model
            .extras
            .landmarks
            .iter()
            .map(|lm| landmark_to_socket(lm, skel_ir.as_ref(), &world_bones))
            .collect();

        let colliders = match &model.collider {
            Collider::None => Vec::new(),
            Collider::Aabb { min, max } => vec![ColliderIR::Aabb { min: *min, max: *max }],
            Collider::Capsule { a, b, radius } => {
                vec![ColliderIR::Capsule { a: *a, b: *b, radius: *radius }]
            }
            Collider::ConvexHull { points, indices } => {
                vec![ColliderIR::ConvexHull { points: points.clone(), indices: indices.clone() }]
            }
        };

        let mut metadata = BTreeMap::new();
        metadata.insert("specula.seed".to_owned(), MetaValue::Str(model.seed.to_string()));
        if !model.params.is_empty() {
            let mut pm = BTreeMap::new();
            for (k, v) in &model.params {
                pm.insert(k.clone(), MetaValue::Float(*v));
            }
            metadata.insert("specula.params".to_owned(), MetaValue::Map(pm));
        }
        if !tex_set_records.is_empty() {
            metadata.insert("specula.texture_sets".to_owned(), MetaValue::Array(tex_set_records));
        }

        let provenance = model.lods.first().and_then(build_mesh_provenance);

        let morph_targets: Vec<MorphTargetIR> = model
            .extras
            .morphs
            .iter()
            .map(|m| MorphTargetIR {
                name: m.name.clone(),
                deltas: m
                    .deltas
                    .iter()
                    .map(|d| MorphDeltaIR { vert: d.vert, dpos: d.dpos, dnrm: d.dnrm })
                    .collect(),
                default_weight: 0.0,
            })
            .collect();

        let mut ir = AssetIR {
            version: ASSET_IR_VERSION,
            id: model.name.clone(),
            coordinate_system: CoordinateSystem::RightHandedYUpMeters,
            geometry,
            lods,
            lod_ratios: model.lod_ratios.clone(),
            morph_targets,
            skeleton: skel_ir,
            sockets,
            materials,
            textures,
            colliders,
            provenance,
            metadata,
        };
        ir.canonicalize();
        Ok(ir)
    }

    /// Converts a standalone [`MeshData`] into a canonical [`AssetIR`], automatically populating
    /// [`AssetIR::provenance`] from [`MeshData::tri_loops`] and [`MeshData::part_tris`] when present.
    pub fn from_mesh_data(id: impl Into<String>, mesh: &MeshData) -> AssetIR {
        let mut materials = Vec::new();
        let mut mat_index = BTreeMap::new();
        let geometry = mesh_to_geometry(mesh, &mut materials, &mut mat_index);
        let provenance = build_mesh_provenance(mesh);
        let mut ir = AssetIR {
            version: ASSET_IR_VERSION,
            id: id.into(),
            coordinate_system: CoordinateSystem::RightHandedYUpMeters,
            geometry,
            lods: Vec::new(),
            lod_ratios: vec![1.0],
            morph_targets: Vec::new(),
            skeleton: None,
            sockets: Vec::new(),
            materials,
            textures: Vec::new(),
            colliders: Vec::new(),
            provenance,
            metadata: BTreeMap::new(),
        };
        ir.canonicalize();
        ir
    }

    /// Reconstructs an optional `specula_anim::Skeleton` from [`AssetIR::skeleton`].
    pub fn to_specula_skeleton(&self) -> Result<Option<Skeleton>, BridgeError> {
        let Some(skel) = &self.skeleton else {
            return Ok(None);
        };
        skel.validate().map_err(|e| BridgeError::new("skeleton", e))?;
        if skel.is_empty() {
            return Ok(None);
        }
        let names = skel.joints.iter().map(|j| j.name.clone()).collect();
        let parents = skel.joints.iter().map(|j| j.parent).collect();
        let rest: Vec<Transform> = skel.joints.iter().map(JointIR::bind_transform).collect();
        let mut out = Skeleton::new(names, parents, rest)
            .map_err(|e| BridgeError::new("skeleton", e.to_string()))?;
        for (i, j) in skel.joints.iter().enumerate() {
            out.inverse_bind[i] = col_major_to_affine(j.inverse_bind_matrix);
            if let Some(tail) = j.tail_hint {
                out.tails[i] = tail;
            }
        }
        Ok(Some(out))
    }

    /// Losslessly reconstructs a `specula_model::Model` from this [`AssetIR`].
    pub fn to_specula_model(&self) -> Result<Model, BridgeError> {
        let mut lods = Vec::with_capacity(1 + self.lods.len());
        let mut lod0 = geometry_to_mesh(&self.geometry, &self.materials)?;
        if let Some(prov) = &self.provenance {
            if !prov.loop_handles().is_empty() {
                let tri_count = lod0.triangle_count();
                lod0.tri_loops = prov
                    .tri_to_loop_map(tri_count)
                    .into_iter()
                    .map(|opt| opt.map(str::to_owned))
                    .collect();
            }
            let ph = prov.part_handles();
            if !ph.is_empty() {
                lod0.part_tris = ph
                    .into_iter()
                    .filter_map(|e| {
                        e.handle
                            .as_str()
                            .strip_prefix(crate::provenance::PART_HANDLE_PREFIX)
                            .filter(|s| !s.is_empty())
                            .map(|s| (s.to_owned(), e.triangle_ranges.clone()))
                    })
                    .collect();
            }
        }
        lods.push(lod0);
        for lod in &self.lods {
            lods.push(geometry_to_mesh(lod, &self.materials)?);
        }

        let lod_ratios = if self.lod_ratios.len() == lods.len() {
            self.lod_ratios.clone()
        } else {
            let base = lods[0].triangle_count().max(1) as f32;
            lods.iter()
                .enumerate()
                .map(|(i, m)| if i == 0 { 1.0 } else { m.triangle_count() as f32 / base })
                .collect()
        };

        let bounds = lods.first().map_or(Bounds::EMPTY, MeshData::bounds);
        let open_edges = lods.first().map_or(0, MeshData::open_edge_count);

        let materials: Vec<(String, MaterialPreset)> =
            self.materials.iter().map(|m| (m.name.clone(), slot_to_preset(m))).collect();

        let (rig, world_bones) = match &self.skeleton {
            Some(skel) if !skel.is_empty() => {
                skel.validate().map_err(|e| BridgeError::new("skeleton", e))?;
                let world = skel.world_transforms();
                let bones = skel
                    .joints
                    .iter()
                    .enumerate()
                    .map(|(i, j)| Bone {
                        name: j.name.clone(),
                        parent: j.parent.map(usize::from),
                        head: world[i].t,
                        tail: j.tail_hint.unwrap_or(world[i].t),
                    })
                    .collect();
                (Some(Rig { bones }), world)
            }
            _ => (None, Vec::new()),
        };

        let mut landmarks: Vec<ModelLandmark> = self
            .sockets
            .iter()
            .map(|s| socket_to_landmark(s, self.skeleton.as_ref(), &world_bones))
            .collect();
        landmarks.sort_by(|a, b| a.name.cmp(&b.name));

        let collider = match self.colliders.first() {
            None => Collider::None,
            Some(ColliderIR::Aabb { min, max }) => Collider::Aabb { min: *min, max: *max },
            Some(ColliderIR::Capsule { a, b, radius }) => {
                Collider::Capsule { a: *a, b: *b, radius: *radius }
            }
            Some(ColliderIR::ConvexHull { points, indices }) => {
                Collider::ConvexHull { points: points.clone(), indices: indices.clone() }
            }
            Some(ColliderIR::TriangleMesh { positions, .. }) => {
                let b = Bounds::of(positions);
                Collider::Aabb { min: b.min, max: b.max }
            }
        };

        let morphs: Vec<specula_model::morph::MorphTarget> = self
            .morph_targets
            .iter()
            .map(|mt| specula_model::morph::MorphTarget {
                name: mt.name.clone(),
                deltas: mt
                    .deltas
                    .iter()
                    .map(|d| specula_model::morph::MorphDelta {
                        vert: d.vert,
                        dpos: d.dpos,
                        dnrm: d.dnrm,
                    })
                    .collect(),
            })
            .collect();
        let mut extras = ModelExtras { landmarks, morphs, ..ModelExtras::default() };
        if let Some(MetaValue::Array(records)) = self.metadata.get("specula.texture_sets") {
            for rec in records {
                if let MetaValue::Map(map) = rec {
                    if let Some((key, set)) = rebuild_texture_set(map, &self.textures) {
                        extras.textures.push((key, Arc::new(set)));
                    }
                }
            }
        }

        let seed = match self.metadata.get("specula.seed") {
            Some(MetaValue::Str(s)) => s.parse::<u64>().unwrap_or(0),
            Some(MetaValue::Int(i)) if *i >= 0 => *i as u64,
            _ => 0,
        };
        let mut params = Vec::new();
        if let Some(MetaValue::Map(pm)) = self.metadata.get("specula.params") {
            for (k, v) in pm {
                if let MetaValue::Float(f) = v {
                    params.push((k.clone(), *f));
                }
            }
        }

        let mut h = StableHasher::new();
        for m in &lods {
            h.write_u64(m.content_hash());
        }
        h.write_u64(self.content_hash());

        Ok(Model {
            name: self.id.clone(),
            lods,
            lod_ratios,
            collider,
            materials,
            bounds,
            open_edges,
            hash: h.finish(),
            params,
            seed,
            budget: (None, None),
            notes: Vec::new(),
            rig,
            extras,
            wind: None,
        })
    }
}

fn rebuild_texture_set(
    map: &BTreeMap<String, MetaValue>,
    textures: &[TextureIR],
) -> Option<(String, TextureSet)> {
    let key = match map.get("key")? {
        MetaValue::Str(s) => s.clone(),
        _ => return None,
    };
    let name = match map.get("name")? {
        MetaValue::Str(s) => s.clone(),
        _ => return None,
    };
    let size = match map.get("size")? {
        MetaValue::Int(i) if *i >= 0 => *i as u32,
        _ => return None,
    };
    let get_bytes = |field: &str| -> Option<Vec<u8>> {
        let idx = match map.get(field)? {
            MetaValue::Int(i) if *i >= 0 => *i as usize,
            _ => return None,
        };
        textures.get(idx).map(|t| t.rgba8.clone())
    };
    let base_color = get_bytes("base_color_idx")?;
    let metallic_roughness = get_bytes("mr_idx")?;
    let normal = get_bytes("normal_idx");
    let emissive = get_bytes("emissive_idx");
    let alpha_cutoff = match map.get("alpha_cutoff") {
        Some(MetaValue::Float(f)) => *f as f32,
        _ => 0.0,
    };
    let hash = match map.get("hash") {
        Some(MetaValue::Str(s)) => u64::from_str_radix(s, 16).unwrap_or(0),
        _ => 0,
    };
    let work = match map.get("work") {
        Some(MetaValue::Int(i)) if *i >= 0 => *i as u64,
        _ => 0,
    };
    Some((
        key,
        TextureSet {
            name,
            size,
            base_color,
            normal,
            metallic_roughness,
            emissive,
            alpha_cutoff,
            hash,
            work,
        },
    ))
}

#[cfg(test)]
mod morph_bridge_tests {
    use super::*;
    use crate::codec::{CodecErrorCode, CodecLimits};
    use specula_model::morph::{MorphDelta, MorphTarget};

    #[test]
    fn morph_target_ir_canonicalizes_hashes_validates_and_bridges_losslessly() {
        let mesh = MeshData {
            positions: vec![[0.0, 0.0, 0.0], [1.0, 0.0, 0.0], [0.0, 1.0, 0.0], [1.0, 1.0, 0.0]],
            normals: vec![[0.0, 0.0, 1.0]; 4],
            colors: vec![[200, 180, 160, 255]; 4],
            indices: vec![0, 1, 2, 1, 3, 2],
            parts: vec![Part { material: "skin".into(), first_index: 0, index_count: 6, zone_bit: None }],
            ..MeshData::default()
        };
        let extras = ModelExtras {
            morphs: vec![
                MorphTarget {
                    name: "mouthSmileL".into(),
                    deltas: vec![
                        MorphDelta { vert: 3, dpos: [0.004, 0.006, 0.002], dnrm: [0.02, 0.03, -0.01] },
                        MorphDelta { vert: 1, dpos: [0.002, 0.003, -0.0], dnrm: [-0.0, 0.01, 0.0] },
                    ],
                },
                MorphTarget {
                    name: "eyeBlinkL".into(),
                    deltas: vec![MorphDelta { vert: 2, dpos: [0.0, -0.008, 0.001], dnrm: [0.0, -0.05, 0.02] }],
                },
            ],
            ..ModelExtras::default()
        };
        let model = Model {
            name: "face_morph_unit".into(),
            bounds: mesh.bounds(),
            open_edges: mesh.open_edge_count(),
            lods: vec![mesh],
            lod_ratios: vec![1.0],
            collider: Collider::None,
            materials: vec![(
                "skin".into(),
                MaterialPreset {
                    kind: MaterialKind::Standard,
                    color: [0.8, 0.7, 0.6, 1.0],
                    roughness: 0.55,
                    metallic: 0.0,
                    emissive: 0.0,
                    specular: 0.25,
                    opacity: 1.0,
                },
            )],
            hash: 0,
            params: Vec::new(),
            seed: 1,
            budget: (None, None),
            notes: Vec::new(),
            rig: None,
            extras,
            wind: None,
        };

        let ir = AssetIR::from_specula_model(&model, None).expect("model -> IR");
        assert_eq!(ir.morph_targets.len(), 2);
        assert_eq!(ir.morph_targets[0].name, "mouthSmileL");
        assert_eq!(ir.morph_targets[0].default_weight, 0.0);
        // Canonicalization sorts deltas ascending by vertex index and normalizes -0.0 -> +0.0.
        assert_eq!(ir.morph_targets[0].deltas.iter().map(|d| d.vert).collect::<Vec<_>>(), vec![1, 3]);
        assert_eq!(ir.morph_targets[0].deltas[0].dpos[2].to_bits(), 0.0f32.to_bits());
        assert_eq!(ir.morph_targets[1].name, "eyeBlinkL");
        assert_eq!(ir.morph_targets[1].deltas.len(), 1);

        // Content hash changes when a morph delta or default weight changes.
        let mut ir_mod = ir.clone();
        ir_mod.morph_targets[0].default_weight = 0.25;
        assert_ne!(ir.content_hash(), ir_mod.content_hash());

        // Round-trip IR -> Model preserves morphs losslessly.
        let restored = ir.to_specula_model().expect("IR -> model");
        assert_eq!(restored.extras.morphs.len(), 2);
        assert_eq!(restored.extras.morphs[0].name, "mouthSmileL");
        assert_eq!(restored.extras.morphs[0].deltas.len(), 2);
        assert_eq!(restored.extras.morphs[0].deltas[1].dpos, [0.004, 0.006, 0.002]);
        assert_eq!(restored.extras.morphs[0].deltas[1].dnrm, [0.02, 0.03, -0.01]);
        assert_eq!(restored.extras.morphs[1].name, "eyeBlinkL");

        // CodecLimits::validate_ir rejects out-of-range vertex indices and non-finite weights/deltas.
        let limits = CodecLimits::default();
        limits.validate_ir(&ir).expect("valid morph IR passes");
        let mut oob = ir.clone();
        oob.morph_targets[0].deltas[0].vert = 99;
        assert_eq!(limits.validate_ir(&oob).unwrap_err().code, CodecErrorCode::ValidationFailed);
        let mut nan_w = ir.clone();
        nan_w.morph_targets[0].default_weight = f32::NAN;
        assert_eq!(limits.validate_ir(&nan_w).unwrap_err().code, CodecErrorCode::ValidationFailed);
    }

    #[test]
    fn recipe_part_provenance_bridges_through_model_and_mesh_data_when_sharing_material() {
        let style = specula_model::Style::parse(r##"{"style":"t","materials":{"steel":{"color":"#808890","roughness":0.4,"metallic":0.8}}}"##).unwrap();
        let recipe = r##"{
          "recipe": 1, "name": "shared_mat_axe", "lods": [],
          "parts": [
            { "name": "head_block", "material": "steel", "shape": { "op": "box", "size": [0.10, 0.08, 0.06] } },
            { "name": "handle", "material": "steel", "shape": { "op": "cylinder", "radius": 0.02, "height": 0.50, "sides": 8 }, "ops": [{ "op": "move", "by": [0.0, -0.25, 0.0] }] },
            { "name": "blade", "material": "steel", "shape": { "op": "box", "size": [0.14, 0.16, 0.02] }, "ops": [{ "op": "move", "by": [0.10, 0.0, 0.0] }] }
          ]
        }"##;
        let bp = specula_model::BuildParams { geometry_only: true, ..specula_model::BuildParams::new(&style) };
        let model = specula_model::build(recipe, &bp).expect("build axe");
        assert_eq!(model.lods[0].parts.len(), 1, "all 3 parts merged into 1 material submesh");
        assert_eq!(model.lods[0].part_tris.len(), 3, "recipe part boundaries preserved on MeshData");

        let ir = AssetIR::from_specula_model(&model, None).expect("from_specula_model");
        let prov = ir.provenance.as_ref().expect("provenance present");
        assert_eq!(prov.handle_names(), vec!["part::blade", "part::handle", "part::head_block"]);
        let direct = AssetIR::from_mesh_data("axe_mesh", &model.lods[0]);
        assert_eq!(direct.provenance, ir.provenance, "from_mesh_data matches from_specula_model provenance");
        let roundtrip = ir.to_specula_model().expect("to_specula_model");
        assert_eq!(roundtrip.lods[0].part_tris.len(), 3);
    }
}
