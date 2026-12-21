//! Canonical engine-agnostic intermediate representation (`AssetIR`, version 1) with
//! deterministic canonicalization and `StableHasher` content fingerprinting.

use std::collections::BTreeMap;

use specula_anim::math::{self as amath, Affine, Transform};
use specula_core::hash::StableHasher;
use specula_core::Json;

/// Canonical AssetIR schema version.
pub const ASSET_IR_VERSION: u32 = 1;

const HASH_SEED: u64 = 0x4153_5345_5449_5231; // "ASSETIR1"

/// Canonicalizes `-0.0` to `+0.0`; preserves non-zero values and NaN/Inf untouched.
#[inline]
pub fn canon_f32(v: f32) -> f32 {
    if v == 0.0 {
        0.0
    } else {
        v
    }
}

/// Canonicalizes `-0.0` to `+0.0`; preserves non-zero values and NaN/Inf untouched.
#[inline]
pub fn canon_f64(v: f64) -> f64 {
    if v == 0.0 {
        0.0
    } else {
        v
    }
}

#[inline]
fn canon_v2(v: [f32; 2]) -> [f32; 2] {
    [canon_f32(v[0]), canon_f32(v[1])]
}

#[inline]
fn canon_v3(v: [f32; 3]) -> [f32; 3] {
    [canon_f32(v[0]), canon_f32(v[1]), canon_f32(v[2])]
}

#[inline]
fn canon_v4(v: [f32; 4]) -> [f32; 4] {
    [canon_f32(v[0]), canon_f32(v[1]), canon_f32(v[2]), canon_f32(v[3])]
}

/// Canonicalizes a quaternion (`-0.0 -> +0.0`, hemisphere `w >= 0` when finite).
pub fn canon_quat(q: [f32; 4]) -> [f32; 4] {
    if q.iter().any(|x| !x.is_finite()) {
        return q;
    }
    let flip = q[3] < 0.0
        || (q[3] == 0.0 && (q[2] < 0.0 || (q[2] == 0.0 && (q[1] < 0.0 || (q[1] == 0.0 && q[0] < 0.0)))));
    let q = if flip { [-q[0], -q[1], -q[2], -q[3]] } else { q };
    canon_v4(q)
}

/// Generic structured metadata value for engine-agnostic annotations and record hints.
#[derive(Clone, Debug, PartialEq)]
pub enum MetaValue {
    Null,
    Bool(bool),
    Int(i64),
    Float(f64),
    Str(String),
    Array(Vec<MetaValue>),
    Map(BTreeMap<String, MetaValue>),
}

impl MetaValue {
    pub fn canonicalize(&mut self) {
        match self {
            MetaValue::Float(v) => *v = canon_f64(*v),
            MetaValue::Array(items) => {
                for item in items {
                    item.canonicalize();
                }
            }
            MetaValue::Map(map) => {
                for val in map.values_mut() {
                    val.canonicalize();
                }
            }
            _ => {}
        }
    }

    pub fn to_json(&self) -> Json {
        match self {
            MetaValue::Null => Json::Null,
            MetaValue::Bool(b) => Json::Bool(*b),
            MetaValue::Int(i) => Json::from(*i),
            MetaValue::Float(f) => Json::Num(*f),
            MetaValue::Str(s) => Json::Str(s.clone()),
            MetaValue::Array(items) => Json::arr(items.iter().map(MetaValue::to_json)),
            MetaValue::Map(map) => Json::obj(map.iter().map(|(k, v)| (k.as_str(), v.to_json()))),
        }
    }

    pub fn from_json(j: &Json) -> MetaValue {
        match j {
            Json::Null => MetaValue::Null,
            Json::Bool(b) => MetaValue::Bool(*b),
            Json::Num(n) => match j.as_i64() {
                Some(i) => MetaValue::Int(i),
                None => MetaValue::Float(*n),
            },
            Json::Str(s) => MetaValue::Str(s.clone()),
            Json::Arr(items) => MetaValue::Array(items.iter().map(MetaValue::from_json).collect()),
            Json::Obj(pairs) => {
                let mut map = BTreeMap::new();
                for (k, v) in pairs {
                    map.insert(k.clone(), MetaValue::from_json(v));
                }
                MetaValue::Map(map)
            }
        }
    }

    pub fn hash_into(&self, h: &mut StableHasher) {
        match self {
            MetaValue::Null => h.write_u8(0),
            MetaValue::Bool(b) => {
                h.write_u8(1);
                h.write_bool(*b);
            }
            MetaValue::Int(i) => {
                h.write_u8(2);
                h.write_i64(*i);
            }
            MetaValue::Float(f) => {
                h.write_u8(3);
                h.write_f64(canon_f64(*f));
            }
            MetaValue::Str(s) => {
                h.write_u8(4);
                h.write_str(s);
            }
            MetaValue::Array(items) => {
                h.write_u8(5);
                h.write_u64(items.len() as u64);
                for item in items {
                    item.hash_into(h);
                }
            }
            MetaValue::Map(map) => {
                h.write_u8(6);
                h.write_u64(map.len() as u64);
                for (k, v) in map {
                    h.write_str(k);
                    v.hash_into(h);
                }
            }
        }
    }
}

/// Per-vertex skinning weights supporting either 4 or 8 bone influences.
#[derive(Clone, Debug, PartialEq)]
pub enum SkinWeightsIR {
    Four { joints: Vec<[u16; 4]>, weights: Vec<[f32; 4]> },
    Eight { joints: Vec<[u16; 8]>, weights: Vec<[f32; 8]> },
}

impl SkinWeightsIR {
    pub fn vertex_count(&self) -> usize {
        match self {
            SkinWeightsIR::Four { weights, .. } => weights.len(),
            SkinWeightsIR::Eight { weights, .. } => weights.len(),
        }
    }

    pub fn joint_len(&self) -> usize {
        match self {
            SkinWeightsIR::Four { joints, .. } => joints.len(),
            SkinWeightsIR::Eight { joints, .. } => joints.len(),
        }
    }

    pub fn influences_per_vertex(&self) -> usize {
        match self {
            SkinWeightsIR::Four { .. } => 4,
            SkinWeightsIR::Eight { .. } => 8,
        }
    }

    pub fn weight_sum(&self, vertex: usize) -> Option<f32> {
        match self {
            SkinWeightsIR::Four { weights, .. } => weights.get(vertex).map(|w| w[0] + w[1] + w[2] + w[3]),
            SkinWeightsIR::Eight { weights, .. } => weights.get(vertex).map(|w| w.iter().copied().sum()),
        }
    }

    pub fn canonicalize(&mut self) {
        match self {
            SkinWeightsIR::Four { weights, .. } => {
                for w in weights {
                    *w = canon_v4(*w);
                }
            }
            SkinWeightsIR::Eight { weights, .. } => {
                for w in weights {
                    for x in w.iter_mut() {
                        *x = canon_f32(*x);
                    }
                }
            }
        }
    }

    fn hash_into(&self, h: &mut StableHasher) {
        match self {
            SkinWeightsIR::Four { joints, weights } => {
                h.write_u8(4);
                h.write_u64(joints.len() as u64);
                for j in joints {
                    for &idx in j {
                        h.write_u32(u32::from(idx));
                    }
                }
                h.write_u64(weights.len() as u64);
                for w in weights {
                    for &x in w {
                        h.write_f32(canon_f32(x));
                    }
                }
            }
            SkinWeightsIR::Eight { joints, weights } => {
                h.write_u8(8);
                h.write_u64(joints.len() as u64);
                for j in joints {
                    for &idx in j {
                        h.write_u32(u32::from(idx));
                    }
                }
                h.write_u64(weights.len() as u64);
                for w in weights {
                    for &x in w {
                        h.write_f32(canon_f32(x));
                    }
                }
            }
        }
    }
}

/// Contiguous triangle-index draw range referencing one material slot.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct SubmeshIR {
    pub name: String,
    pub material_index: usize,
    pub first_index: u32,
    pub index_count: u32,
    /// Optional zone/partition bit index (e.g. hit/damage/visibility zone).
    pub zone_bit: Option<u8>,
}

/// Canonical indexed triangle geometry buffer.
#[derive(Clone, Debug, Default, PartialEq)]
pub struct GeometryIR {
    pub positions: Vec<[f32; 3]>,
    pub normals: Vec<[f32; 3]>,
    /// MikkTSpace tangents (`xyz` unit, `w` = ±1 handedness).
    pub tangents: Vec<[f32; 4]>,
    /// Optional explicit bitangents (empty when derived via `cross(N, T.xyz) * T.w`).
    pub bitangents: Vec<[f32; 3]>,
    /// Multi-channel UVs (`uv_channels[0]` is primary TEXCOORD_0).
    pub uv_channels: Vec<Vec<[f32; 2]>>,
    /// Linear RGBA vertex colours (`0.0..=1.0`).
    pub colors: Vec<[f32; 4]>,
    pub skin: Option<SkinWeightsIR>,
    pub indices: Vec<u32>,
    pub submeshes: Vec<SubmeshIR>,
}

impl GeometryIR {
    pub fn vertex_count(&self) -> usize {
        self.positions.len()
    }

    pub fn triangle_count(&self) -> usize {
        self.indices.len() / 3
    }

    /// Finite axis-aligned bounding box of `positions`, or `None` if no finite positions exist.
    pub fn aabb(&self) -> Option<([f32; 3], [f32; 3])> {
        let mut min = [f32::INFINITY; 3];
        let mut max = [f32::NEG_INFINITY; 3];
        let mut any = false;
        for &p in &self.positions {
            if p.iter().all(|v| v.is_finite()) {
                let p = canon_v3(p);
                for k in 0..3 {
                    if p[k] < min[k] {
                        min[k] = p[k];
                    }
                    if p[k] > max[k] {
                        max[k] = p[k];
                    }
                }
                any = true;
            }
        }
        any.then_some((min, max))
    }

    pub fn canonicalize(&mut self) {
        for p in &mut self.positions {
            *p = canon_v3(*p);
        }
        for n in &mut self.normals {
            *n = canon_v3(*n);
        }
        for t in &mut self.tangents {
            *t = canon_v4(*t);
        }
        for b in &mut self.bitangents {
            *b = canon_v3(*b);
        }
        for ch in &mut self.uv_channels {
            for uv in ch {
                *uv = canon_v2(*uv);
            }
        }
        for c in &mut self.colors {
            *c = canon_v4(*c);
        }
        if let Some(skin) = &mut self.skin {
            skin.canonicalize();
        }
    }

    pub fn hash_into(&self, h: &mut StableHasher) {
        h.write_u64(self.positions.len() as u64);
        for p in &self.positions {
            for &x in p {
                h.write_f32(canon_f32(x));
            }
        }
        h.write_u64(self.normals.len() as u64);
        for n in &self.normals {
            for &x in n {
                h.write_f32(canon_f32(x));
            }
        }
        h.write_u64(self.tangents.len() as u64);
        for t in &self.tangents {
            for &x in t {
                h.write_f32(canon_f32(x));
            }
        }
        h.write_u64(self.bitangents.len() as u64);
        for b in &self.bitangents {
            for &x in b {
                h.write_f32(canon_f32(x));
            }
        }
        h.write_u64(self.uv_channels.len() as u64);
        for ch in &self.uv_channels {
            h.write_u64(ch.len() as u64);
            for uv in ch {
                h.write_f32(canon_f32(uv[0]));
                h.write_f32(canon_f32(uv[1]));
            }
        }
        h.write_u64(self.colors.len() as u64);
        for c in &self.colors {
            for &x in c {
                h.write_f32(canon_f32(x));
            }
        }
        match &self.skin {
            None => h.write_u8(0),
            Some(s) => {
                h.write_u8(1);
                s.hash_into(h);
            }
        }
        h.write_u64(self.indices.len() as u64);
        for &idx in &self.indices {
            h.write_u32(idx);
        }
        h.write_u64(self.submeshes.len() as u64);
        for s in &self.submeshes {
            h.write_str(&s.name);
            h.write_u64(s.material_index as u64);
            h.write_u32(s.first_index);
            h.write_u32(s.index_count);
            match s.zone_bit {
                None => h.write_u8(0),
                Some(z) => {
                    h.write_u8(1);
                    h.write_u8(z);
                }
            }
        }
    }
}

/// One joint in a parents-first skeleton hierarchy.
#[derive(Clone, Debug, PartialEq)]
pub struct JointIR {
    pub name: String,
    pub parent: Option<u16>,
    pub bind_translation: [f32; 3],
    /// Unit quaternion `[x, y, z, w]`.
    pub bind_rotation: [f32; 4],
    pub bind_scale: [f32; 3],
    /// Column-major 4×4 inverse bind matrix.
    pub inverse_bind_matrix: [f32; 16],
    /// Optional model-space segment tail hint for rig round-trips.
    pub tail_hint: Option<[f32; 3]>,
}

impl JointIR {
    pub fn bind_transform(&self) -> Transform {
        Transform { t: self.bind_translation, r: self.bind_rotation, s: self.bind_scale }
    }

    pub fn canonicalize(&mut self) {
        self.bind_translation = canon_v3(self.bind_translation);
        self.bind_rotation = canon_quat(self.bind_rotation);
        self.bind_scale = canon_v3(self.bind_scale);
        for v in &mut self.inverse_bind_matrix {
            *v = canon_f32(*v);
        }
        if let Some(tail) = &mut self.tail_hint {
            *tail = canon_v3(*tail);
        }
    }
}

/// Parents-first skeleton hierarchy.
#[derive(Clone, Debug, Default, PartialEq)]
pub struct SkeletonIR {
    pub joints: Vec<JointIR>,
}

impl SkeletonIR {
    pub fn len(&self) -> usize {
        self.joints.len()
    }

    pub fn is_empty(&self) -> bool {
        self.joints.is_empty()
    }

    pub fn find(&self, name: &str) -> Option<usize> {
        self.joints.iter().position(|j| j.name == name)
    }

    /// Validates parents-first ordering, unique names, and finite joint transforms.
    pub fn validate(&self) -> Result<(), String> {
        for (i, j) in self.joints.iter().enumerate() {
            if j.name.is_empty() {
                return Err(format!("joint {i} has an empty name"));
            }
            if self.joints[..i].iter().any(|o| o.name == j.name) {
                return Err(format!("duplicate joint name '{}'", j.name));
            }
            if let Some(p) = j.parent {
                if p as usize >= i {
                    return Err(format!("joint '{}' parent {p} is not earlier than index {i}", j.name));
                }
            }
            let finite = j.bind_translation.iter().all(|v| v.is_finite())
                && j.bind_rotation.iter().all(|v| v.is_finite())
                && j.bind_scale.iter().all(|v| v.is_finite())
                && j.inverse_bind_matrix.iter().all(|v| v.is_finite())
                && j.tail_hint.is_none_or(|t| t.iter().all(|v| v.is_finite()));
            if !finite {
                return Err(format!("joint '{}' contains non-finite transform values", j.name));
            }
        }
        Ok(())
    }

    /// Computes bind-pose model-space affine transforms in a single parents-first pass.
    pub fn world_transforms(&self) -> Vec<Affine> {
        let mut out: Vec<Affine> = Vec::with_capacity(self.joints.len());
        for (i, j) in self.joints.iter().enumerate() {
            let local = j.bind_transform().to_affine();
            let world = match j.parent {
                Some(p) if (p as usize) < i => amath::compose(&out[p as usize], &local),
                _ => local,
            };
            out.push(world);
        }
        out
    }

    pub fn canonicalize(&mut self) {
        for j in &mut self.joints {
            j.canonicalize();
        }
    }

    fn hash_into(&self, h: &mut StableHasher) {
        h.write_u64(self.joints.len() as u64);
        for j in &self.joints {
            h.write_str(&j.name);
            match j.parent {
                None => h.write_u8(0),
                Some(p) => {
                    h.write_u8(1);
                    h.write_u32(u32::from(p));
                }
            }
            for &x in &j.bind_translation {
                h.write_f32(canon_f32(x));
            }
            for &x in &canon_quat(j.bind_rotation) {
                h.write_f32(canon_f32(x));
            }
            for &x in &j.bind_scale {
                h.write_f32(canon_f32(x));
            }
            for &x in &j.inverse_bind_matrix {
                h.write_f32(canon_f32(x));
            }
            match j.tail_hint {
                None => h.write_u8(0),
                Some(t) => {
                    h.write_u8(1);
                    for x in t {
                        h.write_f32(canon_f32(x));
                    }
                }
            }
        }
    }
}

/// Coordinate system convention tag carried by [`AssetIR`] for boundary conversion tracking.
/// Specula's canonical space is [`CoordinateSystem::RightHandedYUpMeters`] (+Y up, +Z forward, metres).
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub enum CoordinateSystem {
    #[default]
    RightHandedYUpMeters,
    RightHandedZUpMeters,
}

impl CoordinateSystem {
    pub fn as_str(self) -> &'static str {
        match self {
            CoordinateSystem::RightHandedYUpMeters => "right_handed_y_up_meters",
            CoordinateSystem::RightHandedZUpMeters => "right_handed_z_up_meters",
        }
    }

    pub fn from_str_tag(s: &str) -> Option<Self> {
        match s {
            "right_handed_y_up_meters" => Some(CoordinateSystem::RightHandedYUpMeters),
            "right_handed_z_up_meters" => Some(CoordinateSystem::RightHandedZUpMeters),
            _ => None,
        }
    }
}

/// Optional kinematic articulation / sweep envelope on a [`SocketIR`] for clearance checks.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct SweepEnvelope {
    /// Pitch angular bounds `[min_deg, max_deg]`.
    pub pitch_deg: [f32; 2],
    /// Yaw angular bounds `[min_deg, max_deg]`.
    pub yaw_deg: [f32; 2],
    /// Fold/stow angular bounds `[min_deg, max_deg]`.
    pub fold_deg: [f32; 2],
    /// Swept clearance radius in metres across the articulation range.
    pub swept_radius_m: f32,
}

impl SweepEnvelope {
    pub fn canonicalize(&mut self) {
        self.pitch_deg = canon_v2(self.pitch_deg);
        self.yaw_deg = canon_v2(self.yaw_deg);
        self.fold_deg = canon_v2(self.fold_deg);
        self.swept_radius_m = canon_f32(self.swept_radius_m);
    }

    fn hash_into(&self, h: &mut StableHasher) {
        for &x in self.pitch_deg.iter().chain(&self.yaw_deg).chain(&self.fold_deg) {
            h.write_f32(canon_f32(x));
        }
        h.write_f32(canon_f32(self.swept_radius_m));
    }
}

/// Named attachment point, landmark, or transform node (e.g. `AP_*`, `Bone_*`, `hand.grip_l`).
#[derive(Clone, Debug, PartialEq)]
pub struct SocketIR {
    pub name: String,
    /// Optional parent joint name; `None` means relative to model root.
    pub parent_joint: Option<String>,
    /// Local position in metres relative to `parent_joint` (or model root).
    pub position: [f32; 3],
    /// Local unit quaternion `[x, y, z, w]`.
    pub rotation: [f32; 4],
    /// Local scale (usually `[1.0, 1.0, 1.0]`).
    pub scale: [f32; 3],
    /// Contact/clearance radius in metres (`0.0` for point-only sockets).
    pub radius_m: f32,
    /// Optional kinematic sweep envelope for articulated mounts.
    pub sweep_envelope: Option<SweepEnvelope>,
    pub tags: BTreeMap<String, String>,
}

impl SocketIR {
    pub fn local_transform(&self) -> Transform {
        Transform { t: self.position, r: self.rotation, s: self.scale }
    }

    pub fn canonicalize(&mut self) {
        self.position = canon_v3(self.position);
        self.rotation = canon_quat(self.rotation);
        self.scale = canon_v3(self.scale);
        self.radius_m = canon_f32(self.radius_m);
        if let Some(env) = &mut self.sweep_envelope {
            env.canonicalize();
        }
    }

    fn hash_into(&self, h: &mut StableHasher) {
        h.write_str(&self.name);
        match &self.parent_joint {
            None => h.write_u8(0),
            Some(p) => {
                h.write_u8(1);
                h.write_str(p);
            }
        }
        for &x in &self.position {
            h.write_f32(canon_f32(x));
        }
        for &x in &canon_quat(self.rotation) {
            h.write_f32(canon_f32(x));
        }
        for &x in &self.scale {
            h.write_f32(canon_f32(x));
        }
        h.write_f32(canon_f32(self.radius_m));
        match &self.sweep_envelope {
            None => h.write_u8(0),
            Some(env) => {
                h.write_u8(1);
                env.hash_into(h);
            }
        }
        h.write_u64(self.tags.len() as u64);
        for (k, v) in &self.tags {
            h.write_str(k);
            h.write_str(v);
        }
    }
}

/// Alternate material assignment target for variant/skin/swap systems.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct MaterialSwapRef {
    pub target_material: String,
    pub label: Option<String>,
    pub tags: BTreeMap<String, String>,
}

/// Alpha blending behaviour of a PBR material slot.
#[derive(Clone, Copy, Debug, PartialEq)]
pub enum AlphaModeIR {
    Opaque,
    Mask { cutoff: f32 },
    Blend,
}

/// Canonical PBR metallic-roughness material slot.
#[derive(Clone, Debug, PartialEq)]
pub struct MaterialSlotIR {
    pub name: String,
    /// Linear RGBA base colour factor.
    pub base_color_factor: [f32; 4],
    pub metallic_factor: f32,
    pub roughness_factor: f32,
    /// Linear RGB emissive factor.
    pub emissive_factor: [f32; 3],
    pub emissive_strength: f32,
    pub specular_factor: f32,
    pub alpha_mode: AlphaModeIR,
    pub double_sided: bool,
    pub base_color_texture: Option<usize>,
    pub normal_texture: Option<usize>,
    pub metallic_roughness_texture: Option<usize>,
    pub occlusion_texture: Option<usize>,
    pub emissive_texture: Option<usize>,
    pub material_swaps: BTreeMap<String, MaterialSwapRef>,
    pub extra: BTreeMap<String, MetaValue>,
}

impl Default for MaterialSlotIR {
    fn default() -> Self {
        MaterialSlotIR {
            name: String::new(),
            base_color_factor: [1.0, 1.0, 1.0, 1.0],
            metallic_factor: 0.0,
            roughness_factor: 0.5,
            emissive_factor: [0.0, 0.0, 0.0],
            emissive_strength: 0.0,
            specular_factor: 0.5,
            alpha_mode: AlphaModeIR::Opaque,
            double_sided: false,
            base_color_texture: None,
            normal_texture: None,
            metallic_roughness_texture: None,
            occlusion_texture: None,
            emissive_texture: None,
            material_swaps: BTreeMap::new(),
            extra: BTreeMap::new(),
        }
    }
}

impl MaterialSlotIR {
    pub fn canonicalize(&mut self) {
        self.base_color_factor = canon_v4(self.base_color_factor);
        self.metallic_factor = canon_f32(self.metallic_factor);
        self.roughness_factor = canon_f32(self.roughness_factor);
        self.emissive_factor = canon_v3(self.emissive_factor);
        self.emissive_strength = canon_f32(self.emissive_strength);
        self.specular_factor = canon_f32(self.specular_factor);
        if let AlphaModeIR::Mask { cutoff } = &mut self.alpha_mode {
            *cutoff = canon_f32(*cutoff);
        }
        for v in self.extra.values_mut() {
            v.canonicalize();
        }
    }

    fn hash_into(&self, h: &mut StableHasher) {
        h.write_str(&self.name);
        for &x in &self.base_color_factor {
            h.write_f32(canon_f32(x));
        }
        h.write_f32(canon_f32(self.metallic_factor));
        h.write_f32(canon_f32(self.roughness_factor));
        for &x in &self.emissive_factor {
            h.write_f32(canon_f32(x));
        }
        h.write_f32(canon_f32(self.emissive_strength));
        h.write_f32(canon_f32(self.specular_factor));
        match self.alpha_mode {
            AlphaModeIR::Opaque => h.write_u8(0),
            AlphaModeIR::Mask { cutoff } => {
                h.write_u8(1);
                h.write_f32(canon_f32(cutoff));
            }
            AlphaModeIR::Blend => h.write_u8(2),
        }
        h.write_bool(self.double_sided);
        for slot in [
            self.base_color_texture,
            self.normal_texture,
            self.metallic_roughness_texture,
            self.occlusion_texture,
            self.emissive_texture,
        ] {
            match slot {
                None => h.write_u8(0),
                Some(idx) => {
                    h.write_u8(1);
                    h.write_u64(idx as u64);
                }
            }
        }
        h.write_u64(self.material_swaps.len() as u64);
        for (k, swap) in &self.material_swaps {
            h.write_str(k);
            h.write_str(&swap.target_material);
            match &swap.label {
                None => h.write_u8(0),
                Some(l) => {
                    h.write_u8(1);
                    h.write_str(l);
                }
            }
            h.write_u64(swap.tags.len() as u64);
            for (tk, tv) in &swap.tags {
                h.write_str(tk);
                h.write_str(tv);
            }
        }
        h.write_u64(self.extra.len() as u64);
        for (k, v) in &self.extra {
            h.write_str(k);
            v.hash_into(h);
        }
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum TextureColorSpace {
    Srgb,
    Linear,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum TextureSemantic {
    BaseColor,
    Normal,
    MetallicRoughness,
    Occlusion,
    Emissive,
    Custom,
}

/// Decoded RGBA8 image or external texture reference.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct TextureIR {
    pub name: String,
    pub width: u32,
    pub height: u32,
    pub color_space: TextureColorSpace,
    pub semantic: TextureSemantic,
    /// Raw RGBA8 texels (`width * height * 4`), or empty when external-only via `uri`.
    pub rgba8: Vec<u8>,
    pub uri: Option<String>,
}

impl TextureIR {
    fn hash_into(&self, h: &mut StableHasher) {
        h.write_str(&self.name);
        h.write_u32(self.width);
        h.write_u32(self.height);
        h.write_u8(match self.color_space {
            TextureColorSpace::Srgb => 0,
            TextureColorSpace::Linear => 1,
        });
        h.write_u8(match self.semantic {
            TextureSemantic::BaseColor => 0,
            TextureSemantic::Normal => 1,
            TextureSemantic::MetallicRoughness => 2,
            TextureSemantic::Occlusion => 3,
            TextureSemantic::Emissive => 4,
            TextureSemantic::Custom => 5,
        });
        h.write_bytes(&self.rgba8);
        match &self.uri {
            None => h.write_u8(0),
            Some(u) => {
                h.write_u8(1);
                h.write_str(u);
            }
        }
    }
}

/// Canonical collision volume in model space.
#[derive(Clone, Debug, PartialEq)]
pub enum ColliderIR {
    Aabb { min: [f32; 3], max: [f32; 3] },
    Capsule { a: [f32; 3], b: [f32; 3], radius: f32 },
    ConvexHull { points: Vec<[f32; 3]>, indices: Vec<u32> },
    TriangleMesh { positions: Vec<[f32; 3]>, indices: Vec<u32> },
}

impl ColliderIR {
    pub fn canonicalize(&mut self) {
        match self {
            ColliderIR::Aabb { min, max } => {
                *min = canon_v3(*min);
                *max = canon_v3(*max);
            }
            ColliderIR::Capsule { a, b, radius } => {
                *a = canon_v3(*a);
                *b = canon_v3(*b);
                *radius = canon_f32(*radius);
            }
            ColliderIR::ConvexHull { points, .. } => {
                for p in points {
                    *p = canon_v3(*p);
                }
            }
            ColliderIR::TriangleMesh { positions, .. } => {
                for p in positions {
                    *p = canon_v3(*p);
                }
            }
        }
    }

    fn hash_into(&self, h: &mut StableHasher) {
        match self {
            ColliderIR::Aabb { min, max } => {
                h.write_u8(0);
                for &x in min.iter().chain(max.iter()) {
                    h.write_f32(canon_f32(x));
                }
            }
            ColliderIR::Capsule { a, b, radius } => {
                h.write_u8(1);
                for &x in a.iter().chain(b.iter()) {
                    h.write_f32(canon_f32(x));
                }
                h.write_f32(canon_f32(*radius));
            }
            ColliderIR::ConvexHull { points, indices } => {
                h.write_u8(2);
                h.write_u64(points.len() as u64);
                for p in points {
                    for &x in p {
                        h.write_f32(canon_f32(x));
                    }
                }
                h.write_u64(indices.len() as u64);
                for &i in indices {
                    h.write_u32(i);
                }
            }
            ColliderIR::TriangleMesh { positions, indices } => {
                h.write_u8(3);
                h.write_u64(positions.len() as u64);
                for p in positions {
                    for &x in p {
                        h.write_f32(canon_f32(x));
                    }
                }
                h.write_u64(indices.len() as u64);
                for &i in indices {
                    h.write_u32(i);
                }
            }
        }
    }
}

/// Sparse per-vertex position and normal displacement for one [`MorphTargetIR`].
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct MorphDeltaIR {
    pub vert: u32,
    pub dpos: [f32; 3],
    pub dnrm: [f32; 3],
}

impl MorphDeltaIR {
    pub fn canonicalize(&mut self) {
        self.dpos = canon_v3(self.dpos);
        self.dnrm = canon_v3(self.dnrm);
    }

    fn hash_into(&self, h: &mut StableHasher) {
        h.write_u32(self.vert);
        for &x in &self.dpos {
            h.write_f32(canon_f32(x));
        }
        for &x in &self.dnrm {
            h.write_f32(canon_f32(x));
        }
    }
}

/// Named sparse morph target (blendshape) aligned to [`AssetIR::geometry`] vertex indices.
#[derive(Clone, Debug, PartialEq)]
pub struct MorphTargetIR {
    pub name: String,
    pub deltas: Vec<MorphDeltaIR>,
    pub default_weight: f32,
}

impl MorphTargetIR {
    pub fn canonicalize(&mut self) {
        self.default_weight = canon_f32(self.default_weight);
        for d in &mut self.deltas {
            d.canonicalize();
        }
        self.deltas.sort_by_key(|d| d.vert);
    }

    fn hash_into(&self, h: &mut StableHasher) {
        h.write_str(&self.name);
        h.write_f32(canon_f32(self.default_weight));
        h.write_u64(self.deltas.len() as u64);
        for d in &self.deltas {
            d.hash_into(h);
        }
    }
}

/// Top-level canonical asset intermediate representation.
#[derive(Clone, Debug, PartialEq)]
pub struct AssetIR {
    pub version: u32,
    pub id: String,
    pub coordinate_system: CoordinateSystem,
    /// Primary (LOD 0) geometry.
    pub geometry: GeometryIR,
    /// Optional coarser LOD meshes (LOD 1..N).
    pub lods: Vec<GeometryIR>,
    /// Optional requested triangle ratios (`[1.0, ...]`).
    pub lod_ratios: Vec<f32>,
    /// Named sparse per-vertex morph targets (blendshapes) aligned to `geometry` vertices.
    pub morph_targets: Vec<MorphTargetIR>,
    pub skeleton: Option<SkeletonIR>,
    pub sockets: Vec<SocketIR>,
    pub materials: Vec<MaterialSlotIR>,
    pub textures: Vec<TextureIR>,
    pub colliders: Vec<ColliderIR>,
    pub provenance: Option<crate::provenance::ProvenanceTableIR>,
    pub metadata: BTreeMap<String, MetaValue>,
}

impl AssetIR {
    pub fn new(id: impl Into<String>) -> AssetIR {
        AssetIR {
            version: ASSET_IR_VERSION,
            id: id.into(),
            coordinate_system: CoordinateSystem::RightHandedYUpMeters,
            geometry: GeometryIR::default(),
            lods: Vec::new(),
            lod_ratios: Vec::new(),
            morph_targets: Vec::new(),
            skeleton: None,
            sockets: Vec::new(),
            materials: Vec::new(),
            textures: Vec::new(),
            colliders: Vec::new(),
            provenance: None,
            metadata: BTreeMap::new(),
        }
    }

    /// Canonicalizes signed zeros (`-0.0 -> +0.0`), quaternion hemispheres, and sorts sockets.
    pub fn canonicalize(&mut self) {
        self.geometry.canonicalize();
        for lod in &mut self.lods {
            lod.canonicalize();
        }
        for r in &mut self.lod_ratios {
            *r = canon_f32(*r);
        }
        for mt in &mut self.morph_targets {
            mt.canonicalize();
        }
        if let Some(skel) = &mut self.skeleton {
            skel.canonicalize();
        }
        for s in &mut self.sockets {
            s.canonicalize();
        }
        self.sockets.sort_by(|a, b| a.name.cmp(&b.name).then_with(|| a.parent_joint.cmp(&b.parent_joint)));
        for m in &mut self.materials {
            m.canonicalize();
        }
        for c in &mut self.colliders {
            c.canonicalize();
        }
        for v in self.metadata.values_mut() {
            v.canonicalize();
        }
    }

    /// Deterministic 64-bit `StableHasher` content fingerprint (independent of socket input order
    /// and signed-zero representation).
    pub fn content_hash(&self) -> u64 {
        let mut h = StableHasher::with_seed(HASH_SEED);
        h.write_u32(self.version);
        h.write_str(&self.id);
        h.write_str(self.coordinate_system.as_str());
        self.geometry.hash_into(&mut h);
        h.write_u64(self.lods.len() as u64);
        for lod in &self.lods {
            lod.hash_into(&mut h);
        }
        h.write_u64(self.lod_ratios.len() as u64);
        for &r in &self.lod_ratios {
            h.write_f32(canon_f32(r));
        }
        h.write_u64(self.morph_targets.len() as u64);
        for mt in &self.morph_targets {
            mt.hash_into(&mut h);
        }
        match &self.skeleton {
            None => h.write_u8(0),
            Some(skel) => {
                h.write_u8(1);
                skel.hash_into(&mut h);
            }
        }
        let mut sorted_sockets: Vec<&SocketIR> = self.sockets.iter().collect();
        sorted_sockets.sort_by(|a, b| a.name.cmp(&b.name).then_with(|| a.parent_joint.cmp(&b.parent_joint)));
        h.write_u64(sorted_sockets.len() as u64);
        for s in sorted_sockets {
            s.hash_into(&mut h);
        }
        h.write_u64(self.materials.len() as u64);
        for m in &self.materials {
            m.hash_into(&mut h);
        }
        h.write_u64(self.textures.len() as u64);
        for t in &self.textures {
            t.hash_into(&mut h);
        }
        h.write_u64(self.colliders.len() as u64);
        for c in &self.colliders {
            c.hash_into(&mut h);
        }
        match &self.provenance {
            None => h.write_u8(0),
            Some(p) => {
                h.write_u8(1);
                p.hash_into(&mut h);
            }
        }
        h.write_u64(self.metadata.len() as u64);
        for (k, v) in &self.metadata {
            h.write_str(k);
            v.hash_into(&mut h);
        }
        h.finish()
    }

    /// Lowercase 16-digit hexadecimal content fingerprint.
    pub fn content_hash_hex(&self) -> String {
        format!("{:016x}", self.content_hash())
    }
}
