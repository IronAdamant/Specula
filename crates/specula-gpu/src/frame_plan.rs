//! Pure-CPU frame planner shared across all [`crate::backend::RenderBackend`] implementations
//! (Vulkan, Metal, and Null).
//!
//! Owns:
//! - GPU ABI structs (`#[repr(C)]`, verified against `.spesh` `std430` reflection in `shader_abi_tests.rs`):
//!   `PushConstants`, `FrameData`, `DrawRecord`, `GpuPointLight`, `SurfaceVertex`.
//! - Backend-neutral resource metadata tables (`MeshMeta`, `TextureMeta`, `MeshLookup`, `TextureLookup`).
//! - Shared validation (`check_frame`, `check_ids`, `validate_mesh_streams`, shader reflection checks).
//! - Shared frame planning (`prepare_frame`, `build_records`, `append_shadow_records`, `frame_data`).
//! - Shared frame render-graph topology declaration (`FrameShape`, `FrameRes`, `FramePass`, `declare_frame`).
//!
//! Zero Vulkan, Metal, or OS/driver types live here.

use crate::batch::{Bounds, Plan};
use crate::format::{Extent2D, Final, ImageDesc, ImageLayout, PixelFormat, Prior, SyncAccess, SyncStage};
use crate::graph::{Load, RenderGraph, Res};
use crate::overlay::{build_overlay, check_overlay, overlay_units, OverlayRecord};
use crate::post::{
    bloom_level_size, PostMode, BLOOM_BLURS, BLOOM_DOWN_PASSES, BLOOM_LEVELS, BLOOM_UP_PASSES, MAX_BLOOM_LEVELS,
};
use crate::shadow::{plan_shadows, ShadowData, ShadowPlan};
use crate::sprite::{check_2d, plan_2d, ItemRecord, Plan2d};
use crate::{
    DrawItem, ErrorReason, FrameDesc, GpuError, IdKind, Limit, Material, MemoryKind, MeshId, MeshStream, MeshStreams,
    SkinVertex, TextureFormat, TextureId, Vertex, MAX_BONE_MATRICES, MAX_ID_OCCLUDERS, MAX_POINT_LIGHTS,
    MAX_SHADOW_CASCADES, PASS_BLOOM, PASS_FXAA, PASS_OVERLAY, PASS_SCENE, PASS_SHADOW, PASS_SPRITES, PASS_TONEMAP,
};
use specula_shader::ast::{CustomShaderKind, StageKind};
use specula_shader::ir::Reflection;
use std::collections::HashMap;
use std::mem::size_of;

/// Names of all 60 built-in `.spesh` shader stages (shared across Vulkan, Metal, and Null).
pub const BUILTIN_SHADER_NAMES: [&str; 60] = [
    "mesh.vert",
    "mesh.frag",
    "shadow.vert",
    "fullscreen.vert",
    "bloom_down.frag",
    "bloom_up.frag",
    "composite.frag",
    "fxaa.frag",
    "sky.vert",
    "sky.frag",
    "overlay.vert",
    "overlay.frag",
    "mesh_skin.vert",
    "mesh_tex.vert",
    "mesh_skin_tex.vert",
    "mesh_tex.frag",
    "shadow_skin.vert",
    "shadow_mask.vert",
    "shadow_skin_mask.vert",
    "shadow_mask.frag",
    "ssao.frag",
    "ssao_blur.frag",
    "sprite.vert",
    "sprite.frag",
    "shape.vert",
    "shape.frag",
    "sprite_shadow.vert",
    "sprite_shadow.frag",
    "ids.vert",
    "ids.frag",
    "ids_count.frag",
    "ids_resolve.frag",
    "ids_skin.vert",
    "ids_tex.vert",
    "ids_skin_tex.vert",
    "ids_tex.frag",
    "ids_count_tex.frag",
    "ids_sprite.vert",
    "ids_sprite.frag",
    "ids_shape.vert",
    "ids_shape.frag",
    "ids_sprite_count.frag",
    "particle.vert",
    "particle.frag",
    "decal.vert",
    "decal.frag",
    "flash_state.frag",
    "flash_cells.frag",
    "terrain.vert",
    "terrain.frag",
    "terrain_shadow.vert",
    "ids_terrain.vert",
    "water.frag",
    "shadow_sway.vert",
    "shadow_sway.frag",
    "mesh_form.frag",
    "mesh_tex_form.frag",
    "terrain_form.frag",
    "hair.frag",
    "hair_tex.frag",
];

pub fn builtin_shader_names() -> &'static [&'static str] {
    &BUILTIN_SHADER_NAMES
}

/// Offscreen targets and the tone mapped image FXAA reads (readback bytes are sRGB RGBA8).
pub const LDR_FORMAT: PixelFormat = PixelFormat::Rgba8Srgb;
/// The colour format of HDR scene targets (bloom input).
pub const HDR_FORMAT: PixelFormat = PixelFormat::Rgba16Float;
/// The flash watch's per-texel state: extremes, directions, means and transitions.
pub const FLASH_STATE_FORMAT: PixelFormat = PixelFormat::Rgba16Float;
/// Pixels across one flash block (one texel of the blocks the window reads back).
pub const FLASH_BLOCK: u32 = 8;
/// Scene and ID depth format.
pub const DEPTH_FORMAT: PixelFormat = PixelFormat::D32Float;

/// Bits of the scene shaders' specialization constant 0 (`FEATURES`).
pub const FEAT_SHADOWS: u32 = 1;
pub const FEAT_FOG: u32 = 2;
/// Output linear, exposed HDR for the post chain instead of tone mapped display values.
pub const FEAT_HDR: u32 = 4;
/// The opaque pipeline: Lit/Hair only (blended materials specialized away).
pub const FEAT_OPAQUE: u32 = 8;
/// The blended pipeline: no Lit path (Intel RaptorLake guard).
pub const FEAT_BLENDED: u32 = 16;
/// Screen-space ambient occlusion: HDR scene alpha carries exposed ambient luminance.
pub const FEAT_SSAO: u32 = 32;
/// Skinned pipelines (fragment stage leaves lava lamp ray marcher out).
pub const FEAT_SKINNED: u32 = 64;
/// Specialization bit of the multiplying decal pipeline.
pub const FEAT_DECAL_MULTIPLY: u32 = 256;
/// Baked GI: ambient term comes from probes.
pub const FEAT_GI: u32 = 512;
/// With [`FEAT_GI`]: per-pixel probe sampler (tier high).
pub const FEAT_GI_PIXEL: u32 = 1024;
/// A form view (`FrameDesc::form`).
pub const FEAT_FORM: u32 = 4096;
/// Material AOV form view (`FormView::Albedo..=Specular`, modes `5..=9`): routes `Material::Hair`
/// draws to `hair_frag.spesh` instead of `mesh_form.frag` while keeping `1..=4` bit-identical.
/// CPU-side routing flag only (masked off before shader specialization / pipeline keys).
pub const FEAT_FORM_AOV: u32 = 8192;

/// Bits of the tonemap pass's specialization constant (`shaders/composite.frag`).
pub const COMPOSITE_GRADING: u32 = 1;
pub const COMPOSITE_SSAO: u32 = 2;
pub const COMPOSITE_LUMA: u32 = 4;
/// The FXAA pass's specialization constant (`shaders/fxaa.frag`).
pub const FXAA_LUMA_ALPHA: u32 = 1;

/// Push constant bytes every pipeline layout reserves (the minimum every device supports).
pub const PUSH_BYTES: u32 = 128;

/// Push constants shared by both stages, set once per batch; must match `Push` in `shaders/mesh.*`.
#[repr(C)]
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct PushConstants {
    /// Device address of this frame's [`FrameData`].
    pub frame: u64,
    /// Device address of this frame's [`DrawRecord`] array.
    pub draws: u64,
    /// [`Material`] as `MAT_*` in the shader (one per batch).
    pub material: u32,
    /// Glass: 0 = back faces, 1 = front faces.
    pub pass: u32,
    /// Device address of this frame's bone matrices (or terrain records for terrain).
    pub bones: u64,
}

/// Per-draw data as the shaders read it; must match `Draw` in `shaders/frame.spesh` (std430).
#[repr(C)]
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct DrawRecord {
    /// Object → world, column-major.
    pub model: [f32; 16],
    /// Linear RGB; a = opacity (or emissive for `Material::Hair`).
    pub color: [f32; 4],
    /// Linear RGB secondary colour; a = seed (or hair optical params for `Material::Hair`).
    pub color2: [f32; 4],
    /// emissive, metallic, roughness, specular (or hair params for `Material::Hair`).
    pub params: [f32; 4],
    /// Texture slots + 1 (0 = none): base | normal << 16, metallic-roughness | emissive << 16;
    /// the first bone matrix; flags (`EXT_*`) | alpha cutoff (unorm8) << 8.
    pub ext: [u32; 4],
}

/// [`DrawRecord::ext`]`[3]`: alpha masking on (cutoff in bits 8..16).
pub const EXT_ALPHA_MASK: u32 = 1;
/// [`DrawRecord::ext`]`[3]`: `color2` holds an emissive colour of the material's own.
pub const EXT_EMISSIVE_COLOR: u32 = 2;
/// `ext.w`: the draw sways in the wind ([`wind_bits`]); its weight is painted (vertex alpha).
pub const EXT_WIND: u32 = 4;
pub const EXT_WIND_PAINTED: u32 = 8;
/// `ext.w`: anisotropic hair/fur draw ([`Material::Hair`]).
pub const EXT_HAIR: u32 = 16;
/// `ext.w`: skin subsurface scattering ([`crate::MaterialExt::Skin`]): `color2.rgb` the linear
/// scatter tint (unless [`EXT_EMISSIVE_COLOR`]), scatter strength unorm8 << 16, sebum lobe
/// unorm8 << 24 (the wind term's bits: a skin draw never sways).
pub const EXT_SKIN_SSS: u32 = 32;
/// `ext.w`: the metallic-roughness texture's red channel is baked cavity occlusion (glTF ORM).
pub const EXT_ORM_AO: u32 = 64;

/// One vertex of a mesh's surface stream (binding 2): UV and tangent (snorm16 xyz + sign).
#[repr(C)]
#[derive(Clone, Copy, Debug, Default, PartialEq)]
pub struct SurfaceVertex {
    pub uv: [f32; 2],
    pub tangent: [i16; 4],
}

const _: () = assert!(size_of::<SkinVertex>() == 8 && size_of::<SurfaceVertex>() == 16);

/// One point light as the shader reads it.
#[repr(C)]
#[derive(Clone, Copy, Debug, Default, PartialEq)]
pub struct GpuPointLight {
    /// xyz world position, w range (m).
    pub pos_range: [f32; 4],
    /// Linear RGB × intensity; w unused.
    pub color: [f32; 4],
}

/// Per-frame data read through a buffer device address; must match `Frame` in `shaders/frame.spesh`.
#[repr(C)]
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct FrameData {
    pub view_proj: [f32; 16],
    /// xyz camera position, w time in seconds.
    pub camera_time: [f32; 4],
    /// xyz direction towards the sun (normalized), w unused.
    pub sun_dir: [f32; 4],
    /// Linear RGB × intensity; w unused.
    pub sun_color: [f32; 4],
    /// Linear RGB × intensity; w exposure.
    pub ambient: [f32; 4],
    /// Linear clear colour; w = 1 for tone mapping.
    pub sky: [f32; 4],
    /// Width, height (pixels), point light count, unused.
    pub viewport: [f32; 4],
    pub lights: [GpuPointLight; MAX_POINT_LIGHTS],
    /// Inverse of `view_proj` (identity if singular).
    pub inv_view_proj: [f32; 16],
    /// World → shadow clip per cascade.
    pub shadow_mats: [[f32; 16]; MAX_SHADOW_CASCADES as usize],
    /// Cascades in use, filter radius (texels of cascade 0), normal offset (texels), unused.
    pub shadow_params: [f32; 4],
    /// World size of a texel per cascade.
    pub shadow_texel: [f32; 4],
    /// View depth = xyz·p + w.
    pub shadow_axis: [f32; 4],
    /// View depths where shadows start and finish fading out; unused.
    pub shadow_fade: [f32; 4],
    /// Linear RGB; w density per metre at the reference height.
    pub fog_color: [f32; 4],
    /// Falloff per metre, reference height, start distance, sun scatter.
    pub fog_params: [f32; 4],
    /// Linear RGB × intensity; w disc radius (radians, 0 = none).
    pub sky_zenith: [f32; 4],
    /// Linear RGB × intensity; w disc intensity.
    pub sky_horizon: [f32; 4],
    /// Linear RGB × intensity; w glow strength.
    pub sky_ground: [f32; 4],
    /// Horizon sharpness, the sky is drawn (1), the form view (0 the world), curvature scale (m).
    pub sky_params: [f32; 4],
    /// Horizontal wind direction × strength (world x, z), frequency (Hz), gust.
    pub wind: [f32; 4],
    /// Swaying draws fade out between these distances (m; end 0: never), shadow fade start/end.
    pub foliage: [f32; 4],
    /// Baked GI: volume count, visibility on, irradiance view, per-draw flag.
    pub gi_params: [f32; 4],
    /// Device address of the GI buffer (0: none).
    pub gi_address: u64,
    /// Device address of the per-draw GI (0: none).
    pub gi_draws: u64,
}

pub const FRAME_DATA_SIZE: u64 = size_of::<FrameData>() as u64;
/// Where the draw records start in a frame's upload buffer (frame data first, 256-aligned).
pub const RECORDS_OFFSET: u64 = FRAME_DATA_SIZE.div_ceil(256) * 256;
pub const RECORD_SIZE: u64 = size_of::<DrawRecord>() as u64;
/// Records a fresh upload buffer has room for.
pub const INITIAL_RECORDS: u32 = 256;
/// Most draw records one frame may hold: instance indices are `u32`.
pub const MAX_DRAW_RECORDS: u64 = u32::MAX as u64;

const _: () = assert!(RECORDS_OFFSET >= FRAME_DATA_SIZE && RECORDS_OFFSET.is_multiple_of(256));
const _: () = assert!(size_of::<PushConstants>() <= 128);
const _: () = assert!(size_of::<ItemRecord>() as u64 <= RECORD_SIZE);

pub const MAT_LIT: u32 = 0;
pub const MAT_GLASS: u32 = 1;
pub const MAT_BLOB_SHADOW: u32 = 2;
pub const MAT_LAVA_LAMP: u32 = 3;
pub const MAT_TERRAIN: u32 = 4;
pub const MAT_WATER: u32 = 5;
pub const MAT_HAIR: u32 = 6;

pub fn material_id(m: Material) -> u32 {
    match m {
        Material::Lit => MAT_LIT,
        Material::Glass => MAT_GLASS,
        Material::BlobShadow => MAT_BLOB_SHADOW,
        Material::LavaLamp => MAT_LAVA_LAMP,
        Material::Terrain => MAT_TERRAIN,
        Material::Water => MAT_WATER,
        Material::Hair => MAT_HAIR,
    }
}

// ---------------------------------------------------------------------------------------------
// Backend-neutral resource metadata tables
// ---------------------------------------------------------------------------------------------

/// CPU-side metadata of an uploaded mesh (shared by Vulkan, Metal, and Null).
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct MeshMeta {
    pub bounds: Bounds,
    pub index_count: u32,
    pub joints: u32,
    pub has_skin: bool,
    pub has_uvs: bool,
    pub has_tangents: bool,
}

/// CPU-side metadata of an uploaded texture (shared by Vulkan, Metal, and Null).
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct TextureMeta {
    pub slot: u32,
    pub extent: Extent2D,
    pub format: TextureFormat,
    pub mip_levels: u32,
}

/// Backend-agnostic mesh table lookup used by [`check_frame`] and [`prepare_frame`].
pub trait MeshLookup {
    fn mesh_meta(&self, id: MeshId) -> Option<MeshMeta>;
}

/// Backend-agnostic texture table lookup used by [`check_frame`] and [`prepare_frame`].
pub trait TextureLookup {
    fn texture_meta(&self, id: TextureId) -> Option<TextureMeta>;

    fn slot(&self, id: TextureId) -> Option<u32> {
        self.texture_meta(id).map(|m| m.slot)
    }
}

impl MeshLookup for HashMap<u32, MeshMeta> {
    fn mesh_meta(&self, id: MeshId) -> Option<MeshMeta> {
        self.get(&id.0).copied()
    }
}

impl TextureLookup for HashMap<u32, TextureMeta> {
    fn texture_meta(&self, id: TextureId) -> Option<TextureMeta> {
        self.get(&id.0).copied()
    }
}

/// Checked, packed mesh streams ready for upload by any backend.
pub struct ValidatedMesh {
    pub skin: Option<Vec<SkinVertex>>,
    pub surface: Option<Vec<SurfaceVertex>>,
    pub joints: u32,
    pub total_bytes: u64,
    pub bounds: Bounds,
}

/// A tangent as the surface stream stores it: xyz normalized, snorm16, w the sign (±1).
pub fn snorm16_tangent(t: [f32; 4]) -> [i16; 4] {
    let len = (t[0] * t[0] + t[1] * t[1] + t[2] * t[2]).sqrt();
    let n = |v: f32| if len > 1e-20 && len.is_finite() { v / len } else { 0.0 };
    let q = |v: f32| (v.clamp(-1.0, 1.0) * 32767.0).round() as i16;
    [q(n(t[0])), q(n(t[1])), q(n(t[2])), if t[3] < 0.0 { -32767 } else { 32767 }]
}

/// Validate mesh vertex/index/stream inputs and pack optional skin/surface streams.
pub fn validate_mesh_streams(vertices: &[Vertex], indices: &[u32], streams: &MeshStreams<'_>) -> Result<ValidatedMesh, GpuError> {
    if vertices.is_empty() || indices.is_empty() {
        return Err(GpuError::new(format!(
            "upload_mesh: need at least one vertex and one triangle (got {} vertices, {} indices)",
            vertices.len(),
            indices.len()
        )));
    }
    if !indices.len().is_multiple_of(3) {
        return Err(GpuError::new(format!("upload_mesh: index count {} is not a multiple of 3", indices.len())));
    }
    if let Some((at, &bad)) = indices.iter().enumerate().find(|(_, &i)| i as usize >= vertices.len()) {
        return Err(GpuError::new(format!(
            "upload_mesh: index {bad} at position {at} is out of range ({} vertices)",
            vertices.len()
        )));
    }
    let n = vertices.len();
    let bad = |stream: MeshStream, vertex: usize, why: String| {
        GpuError::rejected(ErrorReason::BadStream { stream, vertex: vertex as u32 }, format!("upload_mesh: {why}"))
    };
    let mut joints = 0u32;
    let skin: Option<Vec<SkinVertex>> = match streams.skin {
        None => None,
        Some(skin) => {
            if skin.len() != n {
                return Err(bad(MeshStream::Skin, skin.len(), format!("{} skin entries for {n} vertices", skin.len())));
            }
            let mut clean = Vec::with_capacity(n);
            for (i, s) in skin.iter().enumerate() {
                let mut c = *s;
                for k in 0..4 {
                    if s.weights[k] == 0 {
                        c.joints[k] = 0;
                    } else if s.joints[k] == 255 {
                        return Err(bad(
                            MeshStream::Skin,
                            i,
                            format!("vertex {i} gives weight to joint 255 (joints are 0..=254)"),
                        ));
                    }
                    joints = joints.max(c.joints[k] as u32 + 1);
                }
                clean.push(c);
            }
            Some(clean)
        }
    };
    let surface: Option<Vec<SurfaceVertex>> = match streams.uvs {
        None => None,
        Some(uvs) => {
            if uvs.len() != n {
                return Err(bad(MeshStream::Uvs, uvs.len(), format!("{} UVs for {n} vertices", uvs.len())));
            }
            let generated;
            let tangents = match streams.tangents {
                Some(t) if t.len() != n => {
                    return Err(bad(MeshStream::Tangents, t.len(), format!("{} tangents for {n} vertices", t.len())));
                }
                Some(t) => t,
                None => {
                    let positions: Vec<[f32; 3]> = vertices.iter().map(|v| v.position).collect();
                    let normals: Vec<[f32; 3]> = vertices.iter().map(|v| v.normal).collect();
                    generated = crate::generate_tangents(&positions, &normals, uvs, indices);
                    &generated
                }
            };
            Some(uvs.iter().zip(tangents).map(|(&uv, t)| SurfaceVertex { uv, tangent: snorm16_tangent(*t) }).collect())
        }
    };
    let vb_bytes = std::mem::size_of_val(vertices) as u64;
    let skin_bytes = skin.as_ref().map_or(0, |s| std::mem::size_of_val(s.as_slice()) as u64);
    let surface_bytes = surface.as_ref().map_or(0, |s| std::mem::size_of_val(s.as_slice()) as u64);
    let ib_bytes = std::mem::size_of_val(indices) as u64;
    let skin_offset = vb_bytes;
    let surface_offset = skin_offset + skin_bytes;
    let index_offset = surface_offset + surface_bytes;
    Ok(ValidatedMesh {
        skin,
        surface,
        joints,
        total_bytes: index_offset + ib_bytes,
        bounds: crate::batch::mesh_bounds(vertices),
    })
}

/// Validate a built-in shader stage replacement (name, SPIR-V structure, execution model, RaptorLake guards).
pub fn validate_builtin_shader_spv(name: &str, spv: &[u8]) -> Result<usize, GpuError> {
    let idx = BUILTIN_SHADER_NAMES
        .iter()
        .position(|&n| n == name)
        .ok_or_else(|| GpuError::new(format!("unknown built-in shader: {name}")))?;
    let summary = specula_shader::spirv_validate(spv).map_err(|e| GpuError::new(format!("spirv_validate ({name}): {e}")))?;
    let expected_model = if name.ends_with(".vert") {
        0u32
    } else if name.ends_with(".frag") {
        4u32
    } else {
        return Err(GpuError::new(format!("unknown shader stage suffix for '{name}'")));
    };
    if !summary.execution_models.contains(&expected_model) {
        return Err(GpuError::new(format!(
            "stage mismatch for '{name}': expected execution model {expected_model}, got {:?}",
            summary.execution_models
        )));
    }
    specula_shader::check_raptorlake_guards(name, spv).map_err(|e| GpuError::new(format!("raptorlake_guards ({name}): {e}")))?;
    Ok(idx)
}

/// Validate a custom surface or post fragment shader's SPIR-V and reflection.
/// Returns `Ok(requires_uvs)` (true for custom surface shaders that read location 5 or 6).
pub fn validate_custom_shader_reflection(
    kind: CustomShaderKind,
    name: &str,
    spv: &[u8],
    reflection: &Reflection,
) -> Result<bool, GpuError> {
    if name.is_empty() {
        return Err(GpuError::new("custom shader name must not be empty"));
    }
    let summary = specula_shader::spirv_validate(spv).map_err(|e| GpuError::new(format!("spirv_validate ({name}): {e}")))?;
    if !summary.execution_models.contains(&4u32) {
        return Err(GpuError::new(format!(
            "custom shader '{name}' SPIR-V must have Fragment execution model (4), got {:?}",
            summary.execution_models
        )));
    }
    if reflection.stage != StageKind::Fragment {
        return Err(GpuError::new(format!("custom shader '{name}' must be a Fragment stage, got {:?}", reflection.stage)));
    }
    if reflection.push_size > PUSH_BYTES {
        return Err(GpuError::new(format!(
            "custom shader '{name}' push constant size {} exceeds {PUSH_BYTES} bytes",
            reflection.push_size
        )));
    }
    for b in &reflection.bindings {
        if b.set != 0 || (b.binding != 0 && b.binding != 1) {
            return Err(GpuError::new(format!(
                "custom shader '{name}' binding ({}, {}) is incompatible with global descriptor set 0",
                b.set, b.binding
            )));
        }
    }
    if reflection.outputs.is_empty() || !reflection.outputs.iter().all(|o| o.location == 0 && o.ty == "vec4") {
        return Err(GpuError::new(format!("custom shader '{name}' must declare location 0 vec4 output only")));
    }
    match kind {
        CustomShaderKind::Surface => {
            specula_shader::check_custom_surface_guards(spv)
                .map_err(|e| GpuError::new(format!("custom_surface_guards ({name}): {e}")))?;
            for i in &reflection.inputs {
                if !matches!(i.location, 0 | 1 | 2 | 3 | 5 | 6) {
                    return Err(GpuError::new(format!(
                        "custom surface shader '{name}' uses unsupported input location {}",
                        i.location
                    )));
                }
            }
            Ok(reflection.inputs.iter().any(|i| i.location == 5 || i.location == 6))
        }
        CustomShaderKind::Post => {
            for i in &reflection.inputs {
                if i.location != 0 || i.ty != "vec2" {
                    return Err(GpuError::new(format!(
                        "custom post shader '{name}' uses unsupported input location {} ({})",
                        i.location, i.ty
                    )));
                }
            }
            Ok(false)
        }
    }
}

// ---------------------------------------------------------------------------------------------
// Variants, readbacks, and public status types
// ---------------------------------------------------------------------------------------------

/// Which stream/feature variants of the pipelines exist.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct Variants {
    pub skinned: bool,
    pub textured: bool,
    pub gi: bool,
    pub gi_pixel: bool,
    pub terrain: bool,
    pub form: bool,
}

impl Variants {
    pub fn has(self, skinned: bool, textured: bool) -> bool {
        (!skinned || self.skinned) && (!textured || self.textured)
    }

    pub fn or(self, o: Variants) -> Variants {
        Variants {
            skinned: self.skinned || o.skinned,
            textured: self.textured || o.textured,
            gi: self.gi || o.gi,
            gi_pixel: self.gi_pixel || o.gi_pixel,
            terrain: self.terrain || o.terrain,
            form: self.form || o.form,
        }
    }

    pub fn any_gi(self) -> bool {
        self.gi || self.gi_pixel
    }
}

/// A fault injected into the next background build (tests of the failure path).
#[doc(hidden)]
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum BackgroundFault {
    /// The worker's first pipeline fails with out-of-device-memory.
    Error,
    /// The worker panics after creating its first pipeline.
    Panic,
    /// The worker's first pipeline of a form view fails (the others are made).
    FormError,
}

/// Pipeline variants ready to draw with, and those a background build failed to make.
#[derive(Clone, Debug, Default, PartialEq)]
pub struct PipelineVariants {
    pub skinned: bool,
    pub textured: bool,
    pub gi: bool,
    pub gi_pixel: bool,
    pub terrain: bool,
    pub form: bool,
    pub failed: Option<VariantFailure>,
}

/// Variants a background build could not make, and why.
#[derive(Clone, Debug, PartialEq)]
pub struct VariantFailure {
    pub skinned: bool,
    pub textured: bool,
    pub gi: bool,
    pub gi_pixel: bool,
    pub terrain: bool,
    pub form: bool,
    pub pipeline: String,
    pub error: GpuError,
}

/// Offscreen colour images copied into their target's readback buffer on the GPU, and copied out
/// of that buffer by the host, since start-up.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct Readbacks {
    pub gpu_copies: u64,
    pub host_reads: u64,
}

/// The draws the colour passes actually recorded in an ID render, after every pipeline and
/// variant readiness check.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct ColourRecord {
    pub draws: Vec<u32>,
    pub draws_2d: Vec<u32>,
    pub(crate) skip: Vec<usize>,
}

/// How an upload buffer's capacity (in records) follows demand.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct UploadSizing {
    pub capacity: u32,
    quiet_uses: u32,
    quiet_peak: u32,
}

impl UploadSizing {
    pub const SHRINK_AFTER: u32 = 300;

    pub fn new(capacity: u32) -> UploadSizing {
        UploadSizing { capacity, quiet_uses: 0, quiet_peak: 0 }
    }

    pub fn next(&mut self, records: usize) -> Result<Option<u32>, GpuError> {
        if records as u64 > MAX_DRAW_RECORDS {
            return Err(GpuError::limit(Limit::DrawRecords, records as u64, MAX_DRAW_RECORDS));
        }
        let records = records as u32;
        if records > self.capacity {
            self.quiet_uses = 0;
            self.quiet_peak = 0;
            return Ok(Some(records.max(self.capacity.saturating_mul(2))));
        }
        if self.capacity <= INITIAL_RECORDS || records > self.capacity / 4 {
            self.quiet_uses = 0;
            self.quiet_peak = 0;
            return Ok(None);
        }
        self.quiet_uses += 1;
        self.quiet_peak = self.quiet_peak.max(records);
        if self.quiet_uses < Self::SHRINK_AFTER {
            return Ok(None);
        }
        let target = self.quiet_peak.saturating_mul(2).max(INITIAL_RECORDS);
        self.quiet_uses = 0;
        self.quiet_peak = 0;
        Ok((target < self.capacity).then_some(target))
    }
}

// ---------------------------------------------------------------------------------------------
// Colour conversion & packing
// ---------------------------------------------------------------------------------------------

/// sRGB-encoded channel → linear (IEC 61966-2-1), clamped to 0..1.
pub fn srgb_to_linear(c: f32) -> f32 {
    let c = if c.is_nan() { 0.0 } else { c.clamp(0.0, 1.0) };
    if c <= 0.04045 {
        c / 12.92
    } else {
        ((c + 0.055) / 1.055).powf(2.4)
    }
}

/// RGB converted to linear; alpha passed through.
pub fn srgb_to_linear_rgba(c: [f32; 4]) -> [f32; 4] {
    [srgb_to_linear(c[0]), srgb_to_linear(c[1]), srgb_to_linear(c[2]), c[3]]
}

/// FxHash-style hasher for small fixed keys (no DoS concern: keys are our own colours).
#[derive(Default)]
pub struct FastHasher(u64);

impl std::hash::Hasher for FastHasher {
    fn write(&mut self, bytes: &[u8]) {
        for &b in bytes {
            self.write_u64(b as u64);
        }
    }

    fn write_u32(&mut self, n: u32) {
        self.write_u64(n as u64);
    }

    fn write_u64(&mut self, n: u64) {
        self.0 = (self.0.rotate_left(5) ^ n).wrapping_mul(0x517c_c1b7_2722_0a95);
    }

    fn finish(&self) -> u64 {
        self.0
    }
}

/// sRGB → linear conversions remembered across frames, keyed by the exact input bits.
#[derive(Default)]
pub struct LinearCache {
    map: HashMap<[u32; 3], [f32; 3], std::hash::BuildHasherDefault<FastHasher>>,
    last: Option<([u32; 3], [f32; 3])>,
}

impl LinearCache {
    const MAX_ENTRIES: usize = 1 << 16;

    pub fn get(&mut self, rgb: [f32; 3]) -> [f32; 3] {
        let key = rgb.map(f32::to_bits);
        if let Some((k, v)) = self.last {
            if k == key {
                return v;
            }
        }
        if let Some(&v) = self.map.get(&key) {
            self.last = Some((key, v));
            return v;
        }
        if self.map.len() >= Self::MAX_ENTRIES {
            self.map.clear();
        }
        let v = rgb.map(srgb_to_linear);
        self.map.insert(key, v);
        self.last = Some((key, v));
        v
    }
}

/// A draw's wind term in its record's `ext.w`: only non-skinned `Lit` draws sway; 0 for the rest.
pub fn wind_bits(d: &DrawItem) -> u32 {
    let w = &d.surface.wind;
    if w.is_none() || d.material != Material::Lit || d.skin.is_some() || matches!(d.surface.ext, crate::MaterialExt::Skin(_)) {
        return 0;
    }
    let amount = ((w.amount.min(1.0) * 255.0).round() as u32).clamp(1, 255);
    let height = if w.height.is_finite() { ((w.height.clamp(0.03, 8.0) * 32.0).round() as u32).clamp(1, 255) } else { 32 };
    EXT_WIND | if w.painted { EXT_WIND_PAINTED } else { 0 } | amount << 16 | height << 24
}

/// The camera's world position: the point that `view_proj` maps to clip x = y = w = 0.
pub fn camera_position(view_proj: &[f32; 16]) -> [f32; 3] {
    let mut a = [[0.0f64; 5]; 4];
    for (r, row) in a.iter_mut().enumerate() {
        for (c, cell) in row.iter_mut().take(4).enumerate() {
            *cell = view_proj[c * 4 + r] as f64;
        }
        row[4] = if r == 2 { 1.0 } else { 0.0 };
    }
    for col in 0..4 {
        let pivot = (col..4).max_by(|&x, &y| a[x][col].abs().total_cmp(&a[y][col].abs())).unwrap_or(col);
        if a[pivot][col].abs() < 1e-12 {
            return [0.0; 3];
        }
        a.swap(col, pivot);
        let pivot_row = a[col];
        for (r, row) in a.iter_mut().enumerate() {
            if r != col {
                let f = row[col] / pivot_row[col];
                for (cell, p) in row.iter_mut().zip(pivot_row).skip(col) {
                    *cell -= f * p;
                }
            }
        }
    }
    let p: [f64; 4] = std::array::from_fn(|r| a[r][4] / a[r][r]);
    if p[3].abs() < 1e-12 || !p.iter().all(|v| v.is_finite()) {
        return [0.0; 3];
    }
    [(p[0] / p[3]) as f32, (p[1] / p[3]) as f32, (p[2] / p[3]) as f32]
}

fn foliage_data(w: &crate::WindSettings) -> [f32; 4] {
    let (a, b) = (w.fade_start, w.fade_end);
    let [c, d] = crate::shadow::sway_shadow_fade(w.shadow_end);
    if a.is_finite() && b.is_finite() && a >= 0.0 && b > a {
        [a, b, c, d]
    } else {
        [0.0, 0.0, c, d]
    }
}

fn wind_data(w: &crate::WindSettings) -> [f32; 4] {
    let [x, _, z] = w.direction;
    let len = (x * x + z * z).sqrt();
    let strength = if w.strength.is_finite() { w.strength.clamp(0.0, crate::MAX_WIND_STRENGTH) } else { 0.0 };
    if len.is_nan() || len <= 1e-6 || !len.is_finite() || strength == 0.0 {
        return [0.0; 4];
    }
    let freq = if w.frequency.is_finite() { w.frequency.clamp(0.0, 8.0) } else { 0.0 };
    let gust = if w.gust.is_finite() { w.gust.clamp(0.0, 1.0) } else { 0.0 };
    [x / len * strength, z / len * strength, freq, gust]
}

/// Pack `frame` (and its shadow cascades) for the shaders.
pub fn frame_data(frame: &FrameDesc, extent: Extent2D, shadow: &ShadowData) -> FrameData {
    let env = &frame.environment;
    let lin = |c: [f32; 3], k: f32| {
        let l = srgb_to_linear_rgba([c[0], c[1], c[2], 1.0]);
        [l[0] * k, l[1] * k, l[2] * k, 0.0]
    };
    let d = env.sun_direction;
    let len = (d[0] * d[0] + d[1] * d[1] + d[2] * d[2]).sqrt();
    let sun_dir = if len > 1e-6 && len.is_finite() { [d[0] / len, d[1] / len, d[2] / len, 0.0] } else { [0.0, 1.0, 0.0, 0.0] };
    let mut ambient = lin(env.ambient_color, env.ambient_intensity.max(0.0));
    ambient[3] = env.exposure.max(0.0);
    let mut sky = srgb_to_linear_rgba(frame.clear_color);
    sky[3] = if env.tonemap { 1.0 } else { 0.0 };
    let mut lights = [GpuPointLight::default(); MAX_POINT_LIGHTS];
    for (slot, l) in lights.iter_mut().zip(frame.lights) {
        let p = l.position;
        *slot = GpuPointLight { pos_range: [p[0], p[1], p[2], l.range.max(1e-3)], color: lin(l.color, l.intensity.max(0.0)) };
    }
    let vp = &frame.view_proj;
    let c = if vp[3] == 0.0 && vp[7] == 0.0 && vp[11] == 0.0 {
        crate::sprite::view_2d(vp, frame.reverse_z).position
    } else {
        camera_position(vp)
    };
    let (fog, sky_s) = (&env.fog, &env.sky);
    let sky_k = sky_s.intensity.max(0.0);
    const IDENTITY: [f32; 16] = [1.0, 0.0, 0.0, 0.0, 0.0, 1.0, 0.0, 0.0, 0.0, 0.0, 1.0, 0.0, 0.0, 0.0, 0.0, 1.0];
    FrameData {
        view_proj: frame.view_proj,
        camera_time: [c[0], c[1], c[2], frame.time_s],
        sun_dir,
        sun_color: lin(env.sun_color, env.sun_intensity.max(0.0)),
        ambient,
        sky,
        viewport: [extent.width as f32, extent.height as f32, frame.lights.len().min(MAX_POINT_LIGHTS) as f32, 0.0],
        lights,
        inv_view_proj: crate::shadow::invert(&frame.view_proj).unwrap_or(IDENTITY),
        shadow_mats: shadow.matrices,
        shadow_params: [shadow.count as f32, shadow.softness, shadow.normal_offset, 0.0],
        shadow_texel: shadow.texel,
        shadow_axis: shadow.axis,
        shadow_fade: [shadow.fade[0], shadow.fade[1], 0.0, 0.0],
        fog_color: {
            let mut c = lin(fog.color, 1.0);
            c[3] = fog.density.max(0.0);
            c
        },
        fog_params: [fog.falloff.max(0.0), fog.height, fog.start_distance.max(0.0), fog.sun_scatter.max(0.0)],
        sky_zenith: {
            let mut c = lin(sky_s.zenith, sky_k);
            c[3] = sky_s.disc_size_deg.clamp(0.0, 45.0).to_radians();
            c
        },
        sky_horizon: {
            let mut c = lin(sky_s.horizon, sky_k);
            c[3] = sky_s.disc_intensity.max(0.0);
            c
        },
        sky_ground: {
            let mut c = lin(sky_s.ground, sky_k);
            c[3] = sky_s.glow.max(0.0);
            c
        },
        sky_params: [
            sky_s.horizon_sharpness.clamp(0.1, 64.0),
            if sky_s.enabled { 1.0 } else { 0.0 },
            frame.form as u8 as f32,
            if frame.form_scale.is_finite() { frame.form_scale.clamp(1e-4, 1e4) } else { 0.05 },
        ],
        wind: wind_data(&env.wind),
        foliage: foliage_data(&env.wind),
        gi_params: [0.0; 4],
        gi_address: 0,
        gi_draws: 0,
    }
}

/// The shader-side record of a draw (colours converted to linear, parameters clamped).
#[cfg(test)]
pub fn draw_record(draw: &DrawItem) -> DrawRecord {
    draw_record_with(draw, &mut |rgb| rgb.map(srgb_to_linear), &|_| None)
}

pub fn draw_record_with(
    draw: &DrawItem,
    linear: &mut impl FnMut([f32; 3]) -> [f32; 3],
    slot: &impl Fn(TextureId) -> Option<u32>,
) -> DrawRecord {
    let s = &draw.surface;
    match (draw.material, &s.ext) {
        (Material::Terrain, crate::MaterialExt::Terrain(p)) => {
            let (color, color2, ext) = crate::terrain::patch_fields(p);
            return DrawRecord { model: draw.model, color, color2, params: [0.0; 4], ext };
        }
        (Material::Water, ext) => {
            let style = match ext {
                crate::MaterialExt::Water(w) => *w,
                _ => crate::WaterStyle::default(),
            };
            let (color, color2, params, ext) = crate::water::fields(&style, linear);
            return DrawRecord { model: draw.model, color, color2, params, ext };
        }
        (Material::Hair, ext) => {
            let h = crate::hair::style_of(ext);
            let c = linear([draw.color[0], draw.color[1], draw.color[2]]);
            let emissive = if s.emissive.is_finite() { s.emissive.max(0.0) } else { 0.0 };
            let t = &s.textures;
            let id = |tex: Option<TextureId>| tex.and_then(slot).map_or(0, |sl| (sl + 1) & 0xffff);
            let mut ext_words = [
                id(t.base_color) | (id(t.normal) << 16),
                id(t.metallic_roughness) | (id(t.emissive) << 16),
                draw.skin.unwrap_or(0),
                EXT_HAIR,
            ];
            let cutoff = crate::hair::effective_alpha_cutoff(&h, t);
            if t.base_color.is_some() && cutoff > 0.0 {
                ext_words[3] |= EXT_ALPHA_MASK | ((cutoff.min(1.0) * 255.0).round() as u32) << 8;
            }
            let normal_scale = if t.normal_scale.is_finite() { t.normal_scale } else { 1.0 };
            let base_rough = if s.roughness.is_finite() { s.roughness.clamp(0.0, 1.0) } else { 0.5 };
            let eff_rough = (base_rough + h.roughness_shift).clamp(0.05, 1.0);
            let spec_scale = if s.specular.is_finite() && s.specular > 0.0 { s.specular.clamp(0.0, 4.0) } else { 1.0 };
            return DrawRecord {
                model: draw.model,
                color: [c[0], c[1], c[2], emissive],
                color2: [h.eumelanin, h.pheomelanin, h.cuticle_tilt_deg.to_radians(), normal_scale],
                params: [eff_rough, h.medulla_scatter, h.stylised_band, spec_scale],
                ext: ext_words,
            };
        }
        _ => {}
    }
    let c = linear([draw.color[0], draw.color[1], draw.color[2]]);
    let mut c2 = linear(s.color2);
    let mut color2_a = s.seed;
    let emissive = if s.emissive.is_finite() { s.emissive.max(0.0) } else { 0.0 };
    let metallic = if s.metallic.is_finite() { s.metallic.clamp(0.0, 1.0) } else { 0.0 };
    let roughness = if s.roughness.is_finite() { s.roughness.clamp(0.0, 1.0) } else { 0.5 };
    let specular = if s.specular.is_finite() { s.specular.max(0.0) } else { 0.0 };
    let mut ext = [0, 0, draw.skin.unwrap_or(0), wind_bits(draw)];
    let t = &s.textures;
    if draw.material == Material::Lit && *t != crate::MaterialTextures::NONE {
        let id = |t: Option<TextureId>| t.and_then(slot).map_or(0, |s| (s + 1) & 0xffff);
        ext[0] = id(t.base_color) | id(t.normal) << 16;
        ext[1] = id(t.metallic_roughness) | id(t.emissive) << 16;
        color2_a = if t.normal_scale.is_finite() { t.normal_scale } else { 1.0 };
        if let Some(e) = t.emissive_color.or(t.emissive.map(|_| [1.0; 3])) {
            let l = linear(e);
            c2 = [l[0] * emissive, l[1] * emissive, l[2] * emissive];
            ext[3] |= EXT_EMISSIVE_COLOR;
        } else {
            c2 = [0.0; 3];
        }
        if t.alpha_cutoff > 0.0 {
            ext[3] |= EXT_ALPHA_MASK | ((t.alpha_cutoff.min(1.0) * 255.0).round() as u32) << 8;
        }
    }
    if draw.material == Material::Lit {
        let mr = t.metallic_roughness.and_then(slot).is_some();
        match s.ext {
            crate::MaterialExt::Skin(k) => {
                let k = k.clamped();
                // Strength and lobe take the wind term's bits (skin never sways).
                ext[3] = (ext[3] & !(EXT_WIND | EXT_WIND_PAINTED | 0xffff_0000)) | EXT_SKIN_SSS | k.packed_bits();
                if ext[3] & EXT_EMISSIVE_COLOR == 0 {
                    c2 = linear(k.scatter_color);
                }
                if k.orm_ao && mr {
                    ext[3] |= EXT_ORM_AO;
                }
            }
            crate::MaterialExt::OrmAo if mr => ext[3] |= EXT_ORM_AO,
            _ => {}
        }
    }
    DrawRecord {
        model: draw.model,
        color: [c[0], c[1], c[2], draw.color[3]],
        color2: [c2[0], c2[1], c2[2], color2_a],
        params: [emissive, metallic, roughness, specular],
        ext,
    }
}

/// Fill `out` with the records of `plan.entries`, in order.
pub fn build_records(
    frame: &FrameDesc,
    plan: &Plan,
    textures: &impl TextureLookup,
    cache: &mut LinearCache,
    out: &mut Vec<DrawRecord>,
) {
    out.clear();
    out.reserve(plan.entries.len());
    let mut last: Option<(&DrawItem, DrawRecord)> = None;
    let slot = |t: TextureId| textures.slot(t);
    for &(i, _) in &plan.entries {
        let d = &frame.draws[i];
        let record = match last {
            Some((prev, r))
                if prev.color == d.color
                    && prev.surface == d.surface
                    && prev.material == d.material
                    && prev.skin.is_some() == d.skin.is_some() =>
            {
                DrawRecord { model: d.model, ext: [r.ext[0], r.ext[1], d.skin.unwrap_or(0), r.ext[3]], ..r }
            }
            _ => draw_record_with(d, &mut |rgb| cache.get(rgb), &slot),
        };
        last = Some((d, record));
        out.push(record);
    }
}

/// Append one record per shadow caster entry: its model, its palette, and for alpha-masked
/// casters the base colour slot and cutoff.
pub fn append_shadow_records(
    frame: &FrameDesc,
    shadow: &ShadowPlan,
    textures: &impl TextureLookup,
    out: &mut Vec<DrawRecord>,
) {
    out.reserve(shadow.entries.len());
    out.extend(shadow.entries.iter().map(|&i| {
        let d = &frame.draws[i];
        let mut ext = [0, 0, d.skin.unwrap_or(0), wind_bits(d)];
        if crate::shadow::masked(d) {
            let t = &d.surface.textures;
            let cutoff = if d.material == Material::Hair {
                ext[3] |= EXT_HAIR;
                crate::hair::effective_alpha_cutoff(&crate::hair::style_of(&d.surface.ext), t)
            } else {
                t.alpha_cutoff
            };
            ext[0] = t.base_color.and_then(|id| textures.slot(id)).map_or(0, |s| (s + 1) & 0xffff);
            ext[3] |= EXT_ALPHA_MASK | ((cutoff.min(1.0) * 255.0).round() as u32) << 8;
        }
        DrawRecord { model: d.model, color: [0.0; 4], color2: [0.0; 4], params: [0.0; 4], ext }
    }));
}

/// Record units that `n` terrain material records take in the upload buffer.
pub fn terrain_units(n: usize) -> usize {
    (n * size_of::<crate::terrain::TerrainRecord>()).div_ceil(RECORD_SIZE as usize)
}

/// Record units (of [`DrawRecord`]'s size) that `bones` matrices take in the upload buffer.
pub fn bone_units(bones: usize) -> usize {
    (bones * size_of::<[f32; 16]>()).div_ceil(RECORD_SIZE as usize)
}

/// Reusable CPU-side scratch for preparing frames: once warm, preparing a frame allocates nothing.
#[derive(Default)]
pub struct FrameScratch {
    pub plan: Plan,
    pub shadow: ShadowPlan,
    pub records: Vec<DrawRecord>,
    pub overlay: Vec<OverlayRecord>,
    pub linear: LinearCache,
    pub two_d: Plan2d,
    pub effects: crate::effects::EffectsPlan,
    pub effects_at: usize,
    pub gi: crate::gi::GiBinding,
    pub glyph_store: (u64, u32),
    pub gi_words: Vec<[u32; 4]>,
    pub gi_cache: crate::gi::DrawGiCache,
    pub terrains: Vec<crate::terrain::TerrainRecord>,
    pub terrains_at: usize,
}

impl FrameScratch {
    /// Index of the first shadow caster record (they follow the camera's records).
    pub fn shadow_first_record(&self) -> u32 {
        self.plan.entries.len() as u32
    }
}

/// Pure-CPU layout and data produced by [`prepare_frame`], ready for any backend to upload.
pub struct PreparedFrame {
    pub data: FrameData,
    pub before_effects: usize,
    pub gi_at: usize,
    pub gi_units: usize,
    pub terrains_at: usize,
    pub total_units: usize,
}

/// Fail early (before recording) if a draw names a mesh or texture that does not exist, a
/// skinned draw's palette leaves the frame's bone matrices, or there are too many lights or bones.
pub fn check_frame(meshes: &impl MeshLookup, textures: &impl TextureLookup, frame: &FrameDesc) -> Result<(), GpuError> {
    check_overlay(frame.overlay, textures)?;
    check_2d(frame.draws_2d, &frame.text, meshes, textures)?;
    crate::effects::check_effects(&frame.effects, textures)?;
    crate::post::check_lut(&frame.environment, textures)?;
    if frame.lights.len() > MAX_POINT_LIGHTS {
        return Err(GpuError::limit(Limit::PointLights, frame.lights.len() as u64, MAX_POINT_LIGHTS as u64));
    }
    if frame.bones.len() > MAX_BONE_MATRICES {
        return Err(GpuError::limit(Limit::BoneMatrices, frame.bones.len() as u64, MAX_BONE_MATRICES as u64));
    }
    if frame.terrains.len() > crate::terrain::MAX_TERRAINS {
        return Err(GpuError::limit(Limit::Terrains, frame.terrains.len() as u64, crate::terrain::MAX_TERRAINS as u64));
    }
    for (i, t) in frame.terrains.iter().enumerate() {
        if let Some(id) = crate::terrain::textures(t).find(|t| textures.slot(*t).is_none()) {
            return Err(GpuError::unknown(IdKind::Texture, id.0, &format!(" in terrain {i}")));
        }
        let max = crate::terrain::MAX_SIDE;
        if !(2..=max).contains(&t.columns) || !(2..=max).contains(&t.rows) || !t.cell.iter().all(|c| c.is_finite() && *c > 0.0) {
            let reason = ErrorReason::TerrainOutside { draw: u32::MAX, terrain: i as u32, terrains: frame.terrains.len() as u32 };
            return Err(GpuError::rejected(
                reason,
                format!("terrain {i}: {} x {} samples (2..={max} a side) of cell {:?} (finite, > 0)", t.columns, t.rows, t.cell),
            ));
        }
    }
    for (i, d) in frame.draws.iter().enumerate() {
        let Some(mesh) = meshes.mesh_meta(d.mesh) else {
            return Err(GpuError::unknown(IdKind::Mesh, d.mesh.0, " in draw list"));
        };
        if d.material == Material::Terrain {
            let n = frame.terrains.len() as u32;
            match d.surface.ext {
                crate::MaterialExt::Terrain(p) if p.terrain < n && p.level < 31 => {}
                crate::MaterialExt::Terrain(p) => {
                    let reason = ErrorReason::TerrainOutside { draw: i as u32, terrain: p.terrain, terrains: n };
                    return Err(GpuError::rejected(
                        reason,
                        format!("draw {i}: its terrain patch names terrain {} (level {}), but the frame has {n} terrains", p.terrain, p.level),
                    ));
                }
                _ => {
                    let reason = ErrorReason::TerrainOutside { draw: i as u32, terrain: u32::MAX, terrains: n };
                    return Err(GpuError::rejected(
                        reason,
                        format!("draw {i}: a terrain draw needs Surface::ext = MaterialExt::Terrain (use terrain::patch_draw)"),
                    ));
                }
            }
        }
        if let Some(t) = d.surface.textures.ids().find(|t| textures.slot(*t).is_none()) {
            return Err(GpuError::unknown(IdKind::Texture, t.0, " in draw list (material textures)"));
        }
        if let (Some(first), true) = (d.skin, mesh.has_skin) {
            if first as u64 + mesh.joints as u64 > frame.bones.len() as u64 {
                let reason = ErrorReason::PaletteOutside { draw: i as u32, first, joints: mesh.joints, bones: frame.bones.len() as u32 };
                return Err(GpuError::rejected(
                    reason,
                    format!(
                        "draw {i}: its palette starts at bone matrix {first} and its mesh needs {} matrices, but the frame has {}",
                        mesh.joints,
                        frame.bones.len()
                    ),
                ));
            }
        }
    }
    Ok(())
}

/// `render_with_ids`' argument checks.
pub fn check_ids(frame: &FrameDesc, ids: &[u32], occluders: &[[u32; 4]]) -> Result<(), GpuError> {
    if occluders.len() > MAX_ID_OCCLUDERS {
        return Err(GpuError::limit(Limit::IdOccluders, occluders.len() as u64, MAX_ID_OCCLUDERS as u64));
    }
    let expected = frame.draws.len() + frame.draws_2d.len();
    if ids.len() != expected {
        return Err(GpuError::rejected(
            ErrorReason::DataLength { given: ids.len() as u64, expected: expected as u64 },
            format!(
                "render_with_ids: {} ids for {} draws and {} 2D draws (one per draw, the 2D ones after)",
                ids.len(),
                frame.draws.len(),
                frame.draws_2d.len()
            ),
        ));
    }
    Ok(())
}

/// Pure-CPU frame preparation: frustum culling, batching, shadow cascade planning, record packing,
/// 2D/effects/overlay/GI/terrain record emission into reused `scratch`.
pub fn prepare_frame(
    meshes: &impl MeshLookup,
    textures: &impl TextureLookup,
    frame: &FrameDesc,
    extent: Extent2D,
    scratch: &mut FrameScratch,
) -> PreparedFrame {
    let bounds = |m: MeshId| meshes.mesh_meta(m).map(|mesh| mesh.bounds);
    crate::batch::plan_into(frame, bounds, &mut scratch.plan);
    plan_shadows(frame, &scratch.plan, bounds, &mut scratch.shadow);
    build_records(frame, &scratch.plan, textures, &mut scratch.linear, &mut scratch.records);
    append_shadow_records(frame, &scratch.shadow, textures, &mut scratch.records);
    build_overlay(frame.overlay, textures, &mut scratch.linear, &mut scratch.overlay);
    let shadows = frame.environment.shadow.enabled;
    plan_2d(frame, bounds, textures, &mut scratch.linear, shadows, scratch.glyph_store, &mut scratch.two_d);
    let effects = if scratch.gi.active() && scratch.gi.view == crate::GiView::Irradiance {
        crate::Effects { particles: &[], ..frame.effects }
    } else {
        frame.effects
    };
    crate::effects::plan_effects(&effects, textures, &mut scratch.linear, &mut scratch.effects);
    let items_len = scratch.two_d.records.len();
    let before_effects =
        scratch.records.len() + overlay_units(scratch.overlay.len(), RECORD_SIZE as usize) + bone_units(frame.bones.len()) + items_len;
    let (pu, mu, du) = scratch.effects.units(RECORD_SIZE as usize);
    let mut data = frame_data(frame, extent, &scratch.shadow.data);

    scratch.gi_words.clear();
    if let (true, Some(span)) = (scratch.gi.active(), scratch.gi.quality.per_draw_span()) {
        let _z = specula_core::profile::zone("gpu.gi_draws");
        let flat = [data.ambient[0], data.ambient[1], data.ambient[2]];
        let spacing = frame.gi.volumes.iter().map(|v| v.spacing).fold(f32::MAX, f32::min);
        let (cache, words, plan) = (&mut scratch.gi_cache, &mut scratch.gi_words, &scratch.plan);
        cache.begin(frame.gi.key, flat, scratch.gi.quality);
        for &(i, _) in &plan.entries {
            let d = &frame.draws[i];
            let own = d.bounds.filter(|b| b.iter().all(|v| v.is_finite()) && b[3] >= 0.0);
            let mut raw = [0u32; 21];
            raw[0] = d.mesh.0;
            for (r, v) in raw[1..17].iter_mut().zip(d.model) {
                *r = v.to_bits();
            }
            if let Some(b) = d.bounds {
                for (r, v) in raw[17..].iter_mut().zip(b) {
                    *r = v.to_bits();
                }
            }
            let id = || {
                let mut h = specula_core::hash::StableHasher::with_seed(0x4749_4452_4157_0002);
                for w in raw {
                    h.write_u32(w);
                }
                h.finish()
            };
            let rec = cache.get(i, raw, id, || {
                let mesh = bounds(d.mesh);
                let (center, r) = match (own, mesh) {
                    (Some(b), _) => ([b[0], b[1], b[2]], b[3]),
                    (None, Some(b)) => crate::batch::world_sphere(&d.model, b),
                    (None, None) => ([d.model[12], d.model[13], d.model[14]], f32::INFINITY),
                };
                let water = d.material == Material::Water;
                let small = r <= span * spacing;
                if !small && !water {
                    return crate::gi::lean_draw();
                }
                let (lo, hi) = match (mesh, own) {
                    (Some(b), _) if b.half.iter().all(|h| h.is_finite()) => crate::batch::world_box(&d.model, b),
                    _ => ([center[0] - r, center[1] - r, center[2] - r], [center[0] + r, center[1] + r, center[2] + r]),
                };
                if !lo.iter().chain(&hi).all(|v| v.is_finite()) {
                    return crate::gi::lean_draw();
                }
                crate::gi::sample_cube(frame.gi.volumes, lo, hi, spacing, flat)
            });
            words.extend_from_slice(&[
                [rec[0], rec[1], rec[2], rec[3]],
                [rec[4], rec[5], rec[6], rec[7]],
                [rec[8], rec[9], rec[10], rec[11]],
            ]);
        }
        cache.end();
    }
    let gi_units = (scratch.gi_words.len() * 16).div_ceil(RECORD_SIZE as usize);
    scratch.terrains.clear();
    scratch
        .terrains
        .extend(frame.terrains.iter().map(|t| crate::terrain::record(t, &mut |c| scratch.linear.get(c), &|id| textures.slot(id))));
    let gi_at = before_effects + pu + mu + du;
    let terrains_at = gi_at + gi_units;
    let total_units = terrains_at + terrain_units(scratch.terrains.len());
    data.gi_params = scratch.gi.params();
    data.gi_address = if scratch.gi.active() { scratch.gi.address } else { 0 };
    if gi_units == 0 {
        data.gi_params[3] = 0.0;
    }
    scratch.effects_at = before_effects;
    scratch.terrains_at = terrains_at;
    PreparedFrame { data, before_effects, gi_at, gi_units, terrains_at, total_units }
}

/// The scene features a frame prepared in `scratch` uses, given whether it renders a shadow map.
pub fn frame_features(frame: &FrameDesc, scratch: &FrameScratch, have_shadow_map: bool) -> u32 {
    if frame.form != crate::FormView::World {
        let mut f = FEAT_FORM;
        if frame.form as u8 >= crate::FormView::Albedo as u8 {
            f |= FEAT_FORM_AOV;
        }
        if have_shadow_map && scratch.shadow.data.count > 0 {
            f |= FEAT_SHADOWS;
        }
        if frame.environment.ssao.enabled {
            f |= FEAT_SSAO;
        }
        return f;
    }
    let mut f = 0;
    if have_shadow_map && scratch.shadow.data.count > 0 {
        f |= FEAT_SHADOWS;
    }
    if frame.environment.fog.enabled {
        f |= FEAT_FOG;
    }
    if frame.environment.ssao.enabled {
        f |= FEAT_SSAO;
    }
    if scratch.gi.active() {
        f |= FEAT_GI;
        if scratch.gi.quality.per_pixel() {
            f |= FEAT_GI_PIXEL;
        }
    }
    f
}

// ---------------------------------------------------------------------------------------------
// RenderGraph frame topology declaration
// ---------------------------------------------------------------------------------------------

/// A pass of the frame graph (the tag backend recorders dispatch on).
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum FramePass {
    Shadow,
    Ssao,
    SsaoBlur(u8),
    Scene,
    BloomDown(u8),
    BloomUp(u8),
    Tonemap,
    Fxaa,
    CustomPost,
    Overlay,
    Sprites,
    Decals,
    SceneBlend,
    Particles,
    Water,
    IdBuffer,
    IdCopy,
    IdResolve,
    FlashState,
    FlashCells,
    FlashCopy,
}

impl FramePass {
    /// The timing ([`crate::PassTiming::name`]) the pass counts towards.
    pub fn timing(self) -> &'static str {
        match self {
            FramePass::Shadow => PASS_SHADOW,
            FramePass::Ssao | FramePass::SsaoBlur(_) => crate::PASS_SSAO,
            FramePass::Scene => PASS_SCENE,
            FramePass::BloomDown(_) | FramePass::BloomUp(_) => PASS_BLOOM,
            FramePass::Tonemap => PASS_TONEMAP,
            FramePass::Fxaa => PASS_FXAA,
            FramePass::CustomPost => "post_custom",
            FramePass::Overlay => PASS_OVERLAY,
            FramePass::IdBuffer | FramePass::IdCopy | FramePass::IdResolve => crate::PASS_ID_BUFFER,
            FramePass::Sprites => PASS_SPRITES,
            FramePass::SceneBlend => PASS_SCENE,
            FramePass::Decals => crate::PASS_DECALS,
            FramePass::Particles => crate::PASS_PARTICLES,
            FramePass::Water => crate::PASS_WATER,
            FramePass::FlashState => crate::PASS_FLASH,
            FramePass::FlashCells => crate::PASS_FLASH_CELLS,
            FramePass::FlashCopy => crate::PASS_FLASH_COPY,
        }
    }
}

/// Pure-CPU frame graph.
pub type FrameGraph = RenderGraph<FramePass>;

/// The flash watch's sizes for a final image of `extent`.
pub fn flash_sizes(extent: Extent2D) -> ((u32, u32), (u32, u32)) {
    let (w, h) = (extent.width.max(1), extent.height.max(1));
    ((w.div_ceil(2), h.div_ceil(2)), (w.div_ceil(FLASH_BLOCK), h.div_ceil(FLASH_BLOCK)))
}

/// Which part of the scene a scene pass records.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum ScenePart {
    All,
    Opaque,
    Blended,
}

/// Where the scene pass hands over to other work inside its rendering instance.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Hook {
    TwoD,
    End,
}

/// The resources of a declared frame in its graph (unused ones are `Res::default()`).
#[derive(Clone, Copy, Debug, Default)]
pub struct FrameRes {
    pub extent: Extent2D,
    pub out: Res,
    pub depth: Res,
    pub shadow: Option<Res>,
    pub scene: Res,
    pub hdr: Res,
    pub ldr: Res,
    pub post_in: Res,
    pub custom_post: bool,
    pub levels: [Res; MAX_BLOOM_LEVELS as usize],
    pub blurs: [Res; MAX_BLOOM_LEVELS as usize - 1],
    pub bloom_levels: u32,
    pub fxaa: bool,
    pub post_hdr: bool,
    pub ssao: Option<Extent2D>,
    pub ao_raw: Res,
    pub ao_across: Res,
    pub ao: Res,
    pub split: bool,
    pub scene_blend: bool,
    pub particles: bool,
    pub water: bool,
    pub flash_prev: Res,
    pub flash_next: Res,
    pub flash_blocks: Res,
    pub flash_blocks_size: (u32, u32),
    pub flash_readback: Res,
    pub flash_reset: bool,
}

/// What a frame renders into and which passes it runs.
#[derive(Clone, Copy, Debug)]
pub struct FrameShape {
    pub out_name: &'static str,
    pub format: PixelFormat,
    pub extent: Extent2D,
    pub prior: Prior,
    pub fin: Final,
    pub mode: PostMode,
    pub shadow: Option<ImageDesc>,
    pub overlay: bool,
    pub two_d: bool,
    pub ssao: Option<Extent2D>,
    pub decals: bool,
    pub particles: bool,
    pub water: bool,
    pub blended: bool,
    pub flash: bool,
    pub flash_reset: bool,
    pub custom_post: bool,
}

/// What a frame's content asked of its shape, apart from its size and the environment.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct ContentHint {
    pub shadow_casters: bool,
    pub overlay: bool,
    pub two_d: bool,
    pub particles: bool,
    pub decals: bool,
    pub water: bool,
    pub blended: bool,
}

/// Whether `batch` is a textured `Material::Hair` batch containing at least one alpha-masked draw
/// that requires the Pass 2 alpha-blended wisp fringe pass.
pub fn batch_has_hair_fringe(frame: &FrameDesc, plan: &Plan, b: &crate::batch::Batch) -> bool {
    b.material == Material::Hair
        && b.textured
        && plan.entries[b.first as usize..(b.first + b.count) as usize]
            .iter()
            .any(|&(idx, _)| crate::shadow::masked(&frame.draws[idx]))
}

/// Whether `plan` has any scene draw that executes in the blended phase (non-water blended
/// materials or alpha-masked `Material::Hair` wisp fringes).
pub fn has_scene_blended(frame: &FrameDesc, plan: &Plan) -> bool {
    plan.batches
        .iter()
        .any(|b| (b.material.blended() && b.material != Material::Water) || batch_has_hair_fringe(frame, plan, b))
}

impl ContentHint {
    pub fn of(frame: &FrameDesc, scratch: &FrameScratch) -> ContentHint {
        ContentHint {
            shadow_casters: scratch.shadow.data.count > 0,
            overlay: !frame.overlay.is_empty(),
            two_d: !frame.draws_2d.is_empty(),
            particles: !frame.effects.particles.is_empty(),
            decals: !scratch.effects.decals.is_empty(),
            water: scratch.plan.batches.iter().any(|b| b.material == Material::Water),
            blended: has_scene_blended(frame, &scratch.plan),
        }
    }
}

/// Formats for `(scene, composite, fxaa)` passes given the final target format and post mode.
pub fn frame_pass_formats(final_format: PixelFormat, mode: PostMode, custom_post_on: bool) -> (PixelFormat, PixelFormat, PixelFormat) {
    let scene_format = if mode.hdr() {
        HDR_FORMAT
    } else if mode.fxaa || custom_post_on {
        LDR_FORMAT
    } else {
        final_format
    };
    let composite_format = if mode.fxaa || custom_post_on { LDR_FORMAT } else { final_format };
    let fxaa_format = if custom_post_on { LDR_FORMAT } else { final_format };
    (scene_format, composite_format, fxaa_format)
}

/// Declare a frame's passes into `g`.
pub fn declare_frame(g: &mut FrameGraph, s: &FrameShape) -> FrameRes {
    g.begin();
    let (w, h) = (s.extent.width, s.extent.height);
    let mode = s.mode;
    let mut r = FrameRes {
        extent: s.extent,
        bloom_levels: mode.bloom_levels,
        fxaa: mode.fxaa,
        post_hdr: mode.hdr(),
        custom_post: s.custom_post,
        ssao: s.ssao,
        ..Default::default()
    };
    r.out = g.import_image(s.out_name, s.format, w, h, s.prior, s.fin);
    let depth = ImageDesc {
        bindless: s.ssao.is_some() || s.decals || s.particles || s.water,
        ..ImageDesc::depth(DEPTH_FORMAT, w, h, MemoryKind::RenderTargets)
    };
    r.depth = g.transient("depth", depth);
    if let Some(desc) = s.shadow {
        let map = g.shared("shadow", desc);
        g.pass("shadow", FramePass::Shadow).depth(map, Load::Clear);
        r.shadow = Some(map);
    }
    if mode.hdr() {
        r.hdr = g.transient("hdr", ImageDesc::color(HDR_FORMAT, w, h, MemoryKind::PostTargets));
    }
    if mode.fxaa {
        r.ldr = g.transient("ldr", ImageDesc::color(LDR_FORMAT, w, h, MemoryKind::PostTargets));
    }
    if s.custom_post {
        r.post_in = g.transient("post_in", ImageDesc::color(LDR_FORMAT, w, h, MemoryKind::PostTargets));
    }
    r.scene = if mode.hdr() {
        r.hdr
    } else if mode.fxaa {
        r.ldr
    } else if s.custom_post {
        r.post_in
    } else {
        r.out
    };
    let scene = g.pass("scene", FramePass::Scene).color(r.scene, Load::Clear).depth(r.depth, Load::Clear);
    if let Some(map) = r.shadow {
        scene.sampled(map);
    }
    if s.decals || s.water {
        r.split = true;
        if s.decals {
            let decals = g.pass("decals", FramePass::Decals).sampled(r.depth).color(r.scene, Load::Keep);
            if let Some(map) = r.shadow {
                decals.sampled(map);
            }
        }
        if s.water {
            r.water = true;
            let water = g.pass("water", FramePass::Water).sampled(r.depth).color(r.scene, Load::Keep);
            if let Some(map) = r.shadow {
                water.sampled(map);
            }
        }
        if s.blended || s.two_d {
            r.scene_blend = true;
            let blend = g.pass("scene_blend", FramePass::SceneBlend).color(r.scene, Load::Keep).depth(r.depth, Load::Keep);
            if let Some(map) = r.shadow {
                blend.sampled(map);
            }
        }
    }
    if s.two_d {
        g.pass("sprites", FramePass::Sprites).inline().color(r.scene, Load::Keep).depth(r.depth, Load::Keep);
    }
    if s.particles {
        r.particles = true;
        g.pass("particles", FramePass::Particles).sampled(r.depth).color(r.scene, Load::Keep);
    }
    if let Some(size) = s.ssao {
        crate::ssao::declare(g, &mut r, size);
    }
    let overlay = |g: &mut FrameGraph, out| {
        if s.overlay {
            g.pass("overlay", FramePass::Overlay).inline().color(out, Load::Keep);
        }
    };
    if mode.direct() && !s.custom_post {
        overlay(g, r.out);
    }
    if mode.bloom() {
        let n = mode.bloom_levels as usize;
        for i in 0..n {
            let size = bloom_level_size(s.extent, i as u32);
            r.levels[i] = g.transient(BLOOM_LEVELS[i], ImageDesc::color(HDR_FORMAT, size.width, size.height, MemoryKind::PostTargets));
            if i + 1 < n {
                r.blurs[i] = g.transient(BLOOM_BLURS[i], ImageDesc::color(HDR_FORMAT, size.width, size.height, MemoryKind::PostTargets));
            }
        }
        for (i, name) in BLOOM_DOWN_PASSES.iter().enumerate().take(n) {
            let src = if i == 0 { r.hdr } else { r.levels[i - 1] };
            g.pass(name, FramePass::BloomDown(i as u8)).sampled(src).color(r.levels[i], Load::DontCare);
        }
        for i in (1..n).rev() {
            let smaller = if i == n - 1 { r.levels[i] } else { r.blurs[i] };
            g.pass(BLOOM_UP_PASSES[i - 1], FramePass::BloomUp(i as u8))
                .sampled(smaller)
                .sampled(r.levels[i - 1])
                .color(r.blurs[i - 1], Load::DontCare);
        }
    }
    if mode.hdr() {
        let dst = if mode.fxaa {
            r.ldr
        } else if s.custom_post {
            r.post_in
        } else {
            r.out
        };
        let mut tonemap = g.pass("post_tonemap", FramePass::Tonemap).sampled(r.hdr);
        if mode.bloom() {
            let n = mode.bloom_levels as usize;
            tonemap = tonemap.sampled(if n > 1 { r.blurs[0] } else { r.levels[0] });
        }
        if r.ssao.is_some() {
            tonemap = tonemap.sampled(r.ao);
        }
        tonemap.color(dst, Load::DontCare);
        if !mode.fxaa && !s.custom_post {
            overlay(g, r.out);
        }
    }
    if mode.fxaa {
        let dst = if s.custom_post { r.post_in } else { r.out };
        g.pass("post_fxaa", FramePass::Fxaa).sampled(r.ldr).color(dst, Load::DontCare);
        if !s.custom_post {
            overlay(g, r.out);
        }
    }
    if s.custom_post {
        g.pass("post_custom", FramePass::CustomPost).sampled(r.post_in).color(r.out, Load::DontCare);
        overlay(g, r.out);
    }
    if s.flash {
        let (half, blocks) = flash_sizes(s.extent);
        if !s.flash_reset {
            let prior = Prior::Contents {
                layout: ImageLayout::ShaderReadOnly,
                stage: SyncStage::FragmentShader,
                access: SyncAccess::SAMPLED_READ,
            };
            r.flash_prev = g.import_image("flash_state", FLASH_STATE_FORMAT, half.0, half.1, prior, Final::Sampled);
        }
        let after_reads = Prior::Discard { after: SyncStage::FragmentShader };
        r.flash_next = g.import_image("flash_state_next", FLASH_STATE_FORMAT, half.0, half.1, after_reads, Final::Sampled);
        r.flash_blocks = g.transient("flash_blocks", ImageDesc::color(HDR_FORMAT, blocks.0, blocks.1, MemoryKind::PostTargets));
        r.flash_blocks_size = blocks;
        r.flash_reset = s.flash_reset;
        let state = g.pass("flash_state", FramePass::FlashState).sampled(r.out);
        let state = if s.flash_reset { state } else { state.sampled(r.flash_prev) };
        state.color(r.flash_next, Load::DontCare);
        g.pass("flash_cells", FramePass::FlashCells).sampled(r.flash_next).color(r.flash_blocks, Load::DontCare);
        let bytes = u64::from(blocks.0) * u64::from(blocks.1) * 8;
        r.flash_readback = g.import_buffer("flash_readback", bytes, Prior::Discard { after: SyncStage::Host }, Final::HostRead);
        g.pass("flash_copy", FramePass::FlashCopy).transfer_src(r.flash_blocks).transfer_dst(r.flash_readback);
    }
    r
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::{HairStyle, MaterialExt, Surface};
    use std::mem::offset_of;

    #[test]
    fn push_constants_match_shader_layout() {
        assert_eq!(size_of::<PushConstants>(), 32);
        assert_eq!(offset_of!(PushConstants, draws), 8);
        assert_eq!(offset_of!(PushConstants, material), 16);
        assert_eq!(offset_of!(PushConstants, pass), 20);
        assert_eq!(offset_of!(PushConstants, bones), 24);
        assert_eq!(offset_of!(SurfaceVertex, tangent), 8);
        assert_eq!(offset_of!(SkinVertex, weights), 4);
        assert_eq!(size_of::<Vertex>(), 28);
        assert_eq!(offset_of!(Vertex, color), 24);
    }

    #[test]
    fn draw_record_matches_shader_layout() {
        assert_eq!(offset_of!(DrawRecord, color), 64);
        assert_eq!(offset_of!(DrawRecord, color2), 80);
        assert_eq!(offset_of!(DrawRecord, params), 96);
        assert_eq!(offset_of!(DrawRecord, ext), 112);
        assert_eq!(size_of::<DrawRecord>(), 128);
        assert_eq!(RECORDS_OFFSET, 1280);
    }

    #[test]
    fn frame_data_matches_shader_layout() {
        assert_eq!(offset_of!(FrameData, camera_time), 64);
        assert_eq!(offset_of!(FrameData, viewport), 144);
        assert_eq!(offset_of!(FrameData, lights), 160);
        assert_eq!(offset_of!(FrameData, inv_view_proj), 160 + 32 * MAX_POINT_LIGHTS);
        assert_eq!(offset_of!(FrameData, shadow_mats), 736);
        assert_eq!(offset_of!(FrameData, shadow_params), 992);
        assert_eq!(offset_of!(FrameData, shadow_fade), 1040);
        assert_eq!(offset_of!(FrameData, fog_color), 1056);
        assert_eq!(offset_of!(FrameData, sky_params), 1136);
        assert_eq!(offset_of!(FrameData, wind), 1152);
        assert_eq!(offset_of!(FrameData, foliage), 1168);
        assert_eq!(offset_of!(FrameData, gi_params), 1184);
        assert_eq!(offset_of!(FrameData, gi_address), 1200);
        assert_eq!(offset_of!(FrameData, gi_draws), 1208);
        assert_eq!(size_of::<FrameData>(), 1216);
    }

    #[test]
    fn hair_draw_record_packs_optics_and_alpha_mask() {
        const ID: [f32; 16] = [1.0, 0.0, 0.0, 0.0, 0.0, 1.0, 0.0, 0.0, 0.0, 0.0, 1.0, 0.0, 0.0, 0.0, 0.0, 1.0];
        let mut d = DrawItem::new(MeshId(1), ID, [1.0, 0.5, 0.25, 1.0]);
        d.material = Material::Hair;
        d.surface.roughness = 0.4;
        d.surface.textures.base_color = Some(TextureId(7));
        d.surface.ext = MaterialExt::Hair(HairStyle {
            eumelanin: 1.5,
            pheomelanin: 0.4,
            cuticle_tilt_deg: -6.0,
            roughness_shift: 0.1,
            medulla_scatter: 0.6,
            stylised_band: 0.75,
            alpha_cutoff: 0.5,
        });
        let r = draw_record_with(&d, &mut |c| c, &|id| (id.0 == 7).then_some(4));
        assert_eq!(r.color2[0], 1.5);
        assert_eq!(r.color2[1], 0.4);
        assert!((r.color2[2] - (-6.0f32).to_radians()).abs() < 1e-6);
        assert!((r.params[0] - 0.5).abs() < 1e-6);
        assert_eq!(r.params[1], 0.6);
        assert_eq!(r.params[2], 0.75);
        assert_eq!(r.params[3], 1.0, "default hair specular scale");
        assert_eq!(r.ext[0] & 0xffff, 5, "slot + 1");
        assert_eq!(r.ext[3] & 0xff, EXT_HAIR | EXT_ALPHA_MASK);
        assert_eq!((r.ext[3] >> 8) & 0xff, 128);
    }

    #[test]
    fn skin_draw_record_packs_scatter_lobe_and_orm_ao() {
        const ID: [f32; 16] = [1.0, 0.0, 0.0, 0.0, 0.0, 1.0, 0.0, 0.0, 0.0, 0.0, 1.0, 0.0, 0.0, 0.0, 0.0, 1.0];
        let slot = |id: TextureId| (id.0 < 10).then_some(id.0);
        let mut plain = DrawItem::new(MeshId(1), ID, [0.8, 0.6, 0.5, 1.0]);
        plain.skin = Some(3);
        let before = draw_record_with(&plain, &mut |c| c, &slot);
        // A swaying untextured skin draw: the wind bits are replaced, the scatter tint is color2.
        let mut d = plain;
        d.surface.wind = crate::Wind { amount: 0.5, height: 1.0, painted: true };
        d.skin = None;
        d.surface.ext = MaterialExt::Skin(crate::SkinStyle::default());
        let r = draw_record_with(&d, &mut |c| c, &slot);
        assert_eq!(r.ext[3] & 0xff, EXT_SKIN_SSS, "no wind, no ORM AO without a texture");
        assert_eq!((r.ext[3] >> 16) & 255, 115);
        assert_eq!(r.ext[3] >> 24, 89);
        assert_eq!(&r.color2[..3], &[0.92, 0.30, 0.16]);
        // Textured: ORM AO only with a metallic-roughness texture; emissive keeps its colour.
        d.surface.textures.metallic_roughness = Some(TextureId(2));
        let r = draw_record_with(&d, &mut |c| c, &slot);
        assert_eq!(r.ext[3] & 0xff, EXT_SKIN_SSS | EXT_ORM_AO);
        assert_eq!(r.ext[1] & 0xffff, 3);
        d.surface.textures.emissive_color = Some([0.0, 1.0, 0.0]);
        d.surface.emissive = 2.0;
        let r = draw_record_with(&d, &mut |c| c, &slot);
        assert_eq!(r.ext[3] & 0xff, EXT_SKIN_SSS | EXT_ORM_AO | EXT_EMISSIVE_COLOR);
        assert_eq!(&r.color2[..3], &[0.0, 2.0, 0.0]);
        d.surface.ext = MaterialExt::Skin(crate::SkinStyle { orm_ao: false, ..Default::default() });
        assert_eq!(draw_record_with(&d, &mut |c| c, &slot).ext[3] & EXT_ORM_AO, 0);
        // OrmAo alone: just the flag, the wind term is kept.
        let mut leaf = plain;
        leaf.skin = None;
        leaf.surface.wind = crate::Wind { amount: 0.5, height: 1.0, painted: false };
        leaf.surface.textures.metallic_roughness = Some(TextureId(2));
        let without = draw_record_with(&leaf, &mut |c| c, &slot);
        leaf.surface.ext = MaterialExt::OrmAo;
        let with = draw_record_with(&leaf, &mut |c| c, &slot);
        assert_eq!(with.ext[3], without.ext[3] | EXT_ORM_AO);
        // Non-skin draws are untouched.
        assert_eq!(before, draw_record_with(&plain, &mut |c| c, &slot));
        assert_eq!(before.ext[3], 0);
        let mut hair = plain;
        hair.material = Material::Glass;
        hair.surface.ext = MaterialExt::Skin(crate::SkinStyle::default());
        assert_eq!(draw_record_with(&hair, &mut |c| c, &slot).ext[3] & EXT_SKIN_SSS, 0, "only Lit draws are skin");
    }

    #[test]
    fn wind_terms_pack_into_frame_and_records() {
        let w = crate::WindSettings {
            direction: [3.0, 9.0, 4.0],
            strength: 2.0,
            frequency: 0.5,
            gust: 0.25,
            fade_start: 10.0,
            fade_end: 20.0,
            shadow_end: 0.0,
        };
        let d = wind_data(&w);
        assert!((d[0] - 1.2).abs() < 1e-6 && (d[1] - 1.6).abs() < 1e-6 && d[2] == 0.5 && d[3] == 0.25, "{d:?}");
        assert_eq!(foliage_data(&w), [10.0, 20.0, 0.0, 0.0]);
        for still in [
            crate::WindSettings { strength: 0.0, ..w },
            crate::WindSettings { direction: [0.0, 1.0, 0.0], ..w },
            crate::WindSettings { strength: f32::NAN, ..w },
        ] {
            assert_eq!(wind_data(&still), [0.0; 4]);
        }
        assert_eq!(wind_data(&crate::WindSettings { strength: 99.0, ..w })[0], 0.6 * crate::MAX_WIND_STRENGTH);
        assert_eq!(foliage_data(&crate::WindSettings { fade_start: 20.0, fade_end: 10.0, ..w }), [0.0; 4]);
        const ID: [f32; 16] = [1.0, 0.0, 0.0, 0.0, 0.0, 1.0, 0.0, 0.0, 0.0, 0.0, 1.0, 0.0, 0.0, 0.0, 0.0, 1.0];
        let mut grass = DrawItem::new(MeshId(1), ID, [1.0; 4]);
        assert_eq!(wind_bits(&grass), 0);
        grass.surface.wind = crate::Wind { amount: 0.07, height: 0.45, painted: false };
        let b = wind_bits(&grass);
        assert_eq!(b & 0xff, EXT_WIND);
        assert_eq!((b >> 16) & 255, 18);
        assert_eq!(b >> 24, 14);
        grass.surface.wind.painted = true;
        assert_eq!(wind_bits(&grass) & 0xff, EXT_WIND | EXT_WIND_PAINTED);
        grass.surface.wind.height = f32::INFINITY;
        assert_eq!(wind_bits(&grass) >> 24, 32);
        let mut skinned = grass;
        skinned.skin = Some(0);
        assert_eq!(wind_bits(&skinned), 0);
        let mut glass = grass;
        glass.material = Material::Glass;
        assert_eq!(wind_bits(&glass), 0);
        let mut cut = grass;
        cut.surface.wind = crate::Wind { amount: 0.07, height: 0.45, painted: false };
        cut.surface.textures = crate::MaterialTextures { base_color: Some(TextureId(3)), alpha_cutoff: 0.5, ..Default::default() };
        let r = draw_record_with(&cut, &mut |c| c, &|_| Some(2));
        assert_eq!(r.ext[3] & 0xff, EXT_WIND | EXT_ALPHA_MASK);
        assert_eq!((r.ext[3] >> 8) & 255, 128);
        assert_eq!(r.ext[3] >> 16, (14 << 8) | 18);
        assert!(crate::Wind { amount: 0.07, height: 0.45, painted: false }.reach() > 0.3);
        assert_eq!(crate::Wind::NONE.reach(), 0.0);
    }

    #[test]
    fn default_frame_data_reproduces_m0_lighting() {
        let frame = FrameDesc::default();
        let d = frame_data(&frame, Extent2D::new(4, 2), &ShadowData::default());
        assert!((d.ambient[0] - 0.25).abs() < 1e-6 && (d.sun_color[1] - 0.75).abs() < 1e-6);
        assert_eq!(d.ambient[3], 1.0);
        assert_eq!(d.sky[3], 0.0);
        let l = (0.4f32 * 0.4 + 0.8 * 0.8 + 0.45 * 0.45).sqrt();
        assert!((d.sun_dir[0] - 0.4 / l).abs() < 1e-6);
        assert_eq!(d.viewport, [4.0, 2.0, 0.0, 0.0]);
    }

    #[test]
    fn camera_position_comes_from_view_proj() {
        let mut vp = [1.0, 0.0, 0.0, 0.0, 0.0, -1.0, 0.0, 0.0, 0.0, 0.0, 0.0, -1.0, 0.0, 0.0, 0.05, 0.0];
        for r in 0..4 {
            vp[12 + r] += vp[8 + r] * -5.0;
        }
        let p = camera_position(&vp);
        assert!((p[0]).abs() < 1e-5 && (p[1]).abs() < 1e-5 && (p[2] - 5.0).abs() < 1e-5, "{p:?}");
        assert_eq!(camera_position(&[0.0; 16]), [0.0; 3]);
    }

    #[test]
    fn orthographic_frames_measure_from_the_near_plane() {
        let d = 100.0 - 0.05;
        let vp = [0.2, 0.0, 0.0, 0.0, 0.0, -0.2, 0.0, 0.0, 0.0, 0.0, 1.0 / d, 0.0, 0.0, 0.0, 100.0 / d - 20.0 / d, 1.0];
        let frame = FrameDesc { view_proj: vp, reverse_z: true, ..Default::default() };
        let c = frame_data(&frame, Extent2D::new(4, 4), &ShadowData::default()).camera_time;
        assert!(c[0].abs() < 1e-4 && c[1].abs() < 1e-4 && (c[2] - 19.95).abs() < 1e-3, "{c:?}");
    }

    #[test]
    fn records_follow_plan_order_and_convert_once_per_run() {
        let mut model = [0.0; 16];
        model[0] = 1.0;
        model[15] = 1.0;
        let mut a = DrawItem::new(MeshId(1), model, [0.5, 0.25, 1.0, 0.3]);
        a.surface = Surface { emissive: -1.0, metallic: 2.0, roughness: 0.4, specular: 0.5, color2: [1.0, 0.5, 0.0], seed: 7.0, ..Surface::default() };
        let mut b = a;
        b.model[12] = 3.0;
        b.skin = Some(40);
        let c = DrawItem::new(MeshId(1), model, [0.0, 0.0, 0.0, 1.0]);
        let draws = [a, b, c];
        let frame = FrameDesc { draws: &draws, ..Default::default() };
        let mut plan = Plan::default();
        plan.entries = vec![(2, 0), (1, 0), (0, 0), (0, 1)];
        let mut out = Vec::new();
        let textures: HashMap<u32, TextureMeta> = HashMap::new();
        build_records(&frame, &plan, &textures, &mut LinearCache::default(), &mut out);
        assert_eq!(out.len(), 4);
        assert_eq!(out[0], draw_record(&c));
        assert_eq!(out[1], draw_record(&b));
        assert_eq!(out[1].ext, [0, 0, 40, 0]);
        assert_eq!(out[2].ext, [0; 4]);
        assert_eq!(out[2], draw_record(&a));
        assert_eq!(out[3], draw_record(&a));
        assert_eq!(out[1].model[12], 3.0);
        let r = draw_record(&a);
        assert_eq!(r.params, [0.0, 1.0, 0.4, 0.5]);
        assert_eq!(r.color[3], 0.3);
        assert_eq!(r.color2[3], 7.0);
        assert!((r.color[0] - 0.214_041).abs() < 1e-5);
    }

    #[test]
    fn upload_sizing_grows_at_once_and_shrinks_with_hysteresis() {
        let mut s = UploadSizing::new(INITIAL_RECORDS);
        assert_eq!(s.next(100).unwrap(), None);
        assert_eq!(s.next(300).unwrap(), Some(512));
        s.capacity = 512;
        assert_eq!(s.next(5000).unwrap(), Some(5000));
        s.capacity = 5000;
        for _ in 0..UploadSizing::SHRINK_AFTER - 1 {
            assert_eq!(s.next(40).unwrap(), None);
        }
        assert_eq!(s.next(1300).unwrap(), None);
        for _ in 0..UploadSizing::SHRINK_AFTER - 1 {
            assert_eq!(s.next(300).unwrap(), None);
        }
        assert_eq!(s.next(600).unwrap(), Some(1200));
        s.capacity = 1200;
        let mut small = UploadSizing::new(INITIAL_RECORDS);
        for _ in 0..2 * UploadSizing::SHRINK_AFTER {
            assert_eq!(small.next(0).unwrap(), None);
        }
        let err = s.next(MAX_DRAW_RECORDS as usize + 1).unwrap_err();
        assert_eq!(
            err.limit,
            Some(crate::LimitExceeded { what: Limit::DrawRecords, requested: MAX_DRAW_RECORDS + 1, max: MAX_DRAW_RECORDS })
        );
    }

    #[test]
    fn shrink_target_respects_initial_size() {
        let mut s = UploadSizing::new(4096);
        for _ in 0..UploadSizing::SHRINK_AFTER - 1 {
            s.next(10).unwrap();
        }
        assert_eq!(s.next(10).unwrap(), Some(INITIAL_RECORDS));
    }

    #[test]
    fn too_many_lights_is_a_structured_error() {
        let lights = [crate::PointLight { position: [0.0; 3], color: [1.0; 3], intensity: 1.0, range: 1.0 }; MAX_POINT_LIGHTS + 1];
        let frame = FrameDesc { lights: &lights, ..Default::default() };
        let err = check_frame(&HashMap::<u32, MeshMeta>::new(), &HashMap::<u32, TextureMeta>::new(), &frame).unwrap_err();
        assert_eq!(
            err.limit,
            Some(crate::LimitExceeded { what: Limit::PointLights, requested: 17, max: MAX_POINT_LIGHTS as u64 })
        );
        assert!(err.message.contains("17"), "{err}");
    }

    #[test]
    fn linear_cache_is_bit_identical_and_bounded() {
        let mut cache = LinearCache::default();
        let mut x = 0x1234_5678u32;
        for _ in 0..3 {
            for i in 0..1000u32 {
                x = x.wrapping_mul(1_664_525).wrapping_add(1_013_904_223);
                let rgb = [(x >> 8) as f32 / 16_777_216.0, i as f32 / 999.0, f32::from_bits(x)];
                let want = rgb.map(srgb_to_linear);
                assert_eq!(cache.get(rgb).map(f32::to_bits), want.map(f32::to_bits), "{rgb:?}");
                assert_eq!(cache.get(rgb).map(f32::to_bits), want.map(f32::to_bits), "cached {rgb:?}");
            }
        }
        for i in 0..LinearCache::MAX_ENTRIES as u32 + 10 {
            cache.get([f32::from_bits(i), 0.0, 0.0]);
        }
        assert!(cache.map.len() <= LinearCache::MAX_ENTRIES);
    }

    #[test]
    fn srgb_conversion_endpoints() {
        assert_eq!(srgb_to_linear(0.0), 0.0);
        assert!((srgb_to_linear(1.0) - 1.0).abs() < 1e-6);
        assert!((srgb_to_linear(0.5) - 0.214_041).abs() < 1e-5);
        assert_eq!(srgb_to_linear(f32::NAN), 0.0);
    }

    #[test]
    fn custom_post_pass_formats_match_declare_frame_on_bgra_window() {
        let win_fmt = PixelFormat::Bgra8Srgb;
        let extent = Extent2D::new(64, 64);
        let modes = [
            PostMode::default(),
            PostMode { fxaa: true, ..Default::default() },
            PostMode { grading: true, ..Default::default() },
            PostMode { bloom_levels: 2, fxaa: true, grading: true, ssao: false },
        ];
        for mode in modes {
            let (scene_fmt, comp_fmt, fxaa_fmt) = frame_pass_formats(win_fmt, mode, true);
            let mut g = FrameGraph::new(1);
            let res = declare_frame(
                &mut g,
                &FrameShape {
                    out_name: "swapchain",
                    format: win_fmt,
                    extent,
                    prior: Prior::Discard { after: SyncStage::ColorAttachment },
                    fin: Final::Present,
                    mode,
                    shadow: None,
                    overlay: false,
                    two_d: false,
                    ssao: None,
                    decals: false,
                    particles: false,
                    water: false,
                    blended: false,
                    flash: false,
                    flash_reset: false,
                    custom_post: true,
                },
            );
            assert_eq!(scene_fmt, if mode.hdr() { HDR_FORMAT } else { LDR_FORMAT });
            if mode.hdr() && !mode.fxaa {
                assert_eq!(comp_fmt, LDR_FORMAT);
            }
            if mode.fxaa {
                assert_eq!(fxaa_fmt, LDR_FORMAT);
            }
            assert!(res.custom_post);
            assert_ne!(res.post_in, Res::default());
        }
        let direct = PostMode::default();
        assert_eq!(frame_pass_formats(win_fmt, direct, false), (win_fmt, win_fmt, win_fmt));
        let hdr_no_fxaa = PostMode { grading: true, ..Default::default() };
        assert_eq!(frame_pass_formats(win_fmt, hdr_no_fxaa, false), (HDR_FORMAT, win_fmt, win_fmt));
    }

    #[test]
    fn build_records_cache_preserves_ext_wind_across_skinned_unskinned_boundary() {
        let mut model = [0.0; 16];
        model[0] = 1.0;
        model[5] = 1.0;
        model[10] = 1.0;
        model[15] = 1.0;

        let mut unskinned = DrawItem::new(MeshId(1), model, [0.4, 0.7, 0.3, 1.0]);
        unskinned.surface = Surface {
            wind: crate::Wind { amount: 0.2, height: 1.5, painted: false },
            ..Surface::default()
        };
        let mut skinned = unskinned;
        skinned.skin = Some(12);

        let draws = [unskinned, skinned];
        let frame = FrameDesc { draws: &draws, ..Default::default() };
        let textures: HashMap<u32, TextureMeta> = HashMap::new();

        // Both orders: unskinned -> skinned AND skinned -> unskinned.
        let mut plan = Plan::default();
        plan.entries = vec![(0, 0), (1, 0), (0, 0)];
        let mut out = Vec::new();
        build_records(&frame, &plan, &textures, &mut LinearCache::default(), &mut out);

        assert_eq!(out.len(), 3);
        assert_ne!(out[0].ext[3] & EXT_WIND, 0, "unskinned draw must keep EXT_WIND");
        assert_eq!(out[1].ext[3] & EXT_WIND, 0, "skinned draw must clear EXT_WIND even after matching unskinned draw");
        assert_ne!(out[2].ext[3] & EXT_WIND, 0, "unskinned draw after skinned draw must restore EXT_WIND");
        assert_eq!(out[0], draw_record(&unskinned));
        assert_eq!(out[1], draw_record(&skinned));
        assert_eq!(out[2], draw_record(&unskinned));
    }

    #[test]
    fn lit_draw_record_sanitizes_non_finite_material_params() {
        let mut model = [0.0; 16];
        model[0] = 1.0;
        model[5] = 1.0;
        model[10] = 1.0;
        model[15] = 1.0;

        for bad in [f32::INFINITY, f32::NEG_INFINITY, f32::NAN] {
            let mut d = DrawItem::new(MeshId(1), model, [1.0, 1.0, 1.0, 1.0]);
            d.surface = Surface {
                emissive: bad,
                metallic: bad,
                roughness: bad,
                specular: bad,
                textures: crate::MaterialTextures {
                    emissive_color: Some([1.0, 0.5, 0.25]),
                    ..crate::MaterialTextures::NONE
                },
                ..Surface::default()
            };
            let r = draw_record(&d);
            assert!(r.params.iter().all(|v| v.is_finite()), "params not finite for {bad}: {:?}", r.params);
            assert_eq!(r.params, [0.0, 0.0, 0.5, 0.0], "unexpected fallback params for {bad}");
            assert!(r.color2.iter().all(|v| v.is_finite()), "color2 not finite for {bad}: {:?}", r.color2);
            assert_eq!([r.color2[0], r.color2[1], r.color2[2]], [0.0, 0.0, 0.0]);
        }
    }

    #[test]
    fn hair_shadow_records_tag_ext_hair_and_leave_lit_masks_unchanged() {
        const ID: [f32; 16] = [1.0, 0.0, 0.0, 0.0, 0.0, 1.0, 0.0, 0.0, 0.0, 0.0, 1.0, 0.0, 0.0, 0.0, 0.0, 1.0];
        let mut textures: HashMap<u32, TextureMeta> = HashMap::new();
        textures.insert(
            7,
            TextureMeta { slot: 3, extent: Extent2D::new(8, 8), format: TextureFormat::Rgba8Srgb, mip_levels: 1 },
        );

        let mut hair_card = DrawItem::new(MeshId(1), ID, [1.0; 4]);
        hair_card.material = Material::Hair;
        hair_card.surface.textures.base_color = Some(TextureId(7));
        hair_card.surface.ext = MaterialExt::Hair(HairStyle { alpha_cutoff: 0.35, ..HairStyle::default() });

        let mut foliage_card = DrawItem::new(MeshId(2), ID, [1.0; 4]);
        foliage_card.material = Material::Lit;
        foliage_card.surface.textures.base_color = Some(TextureId(7));
        foliage_card.surface.textures.alpha_cutoff = 0.5;

        let draws = [hair_card, foliage_card];
        let frame = FrameDesc { draws: &draws, ..Default::default() };
        let mut shadow = ShadowPlan::default();
        shadow.entries = vec![0, 1];
        let mut out = Vec::new();
        append_shadow_records(&frame, &shadow, &textures, &mut out);

        assert_eq!(out.len(), 2);
        assert_eq!(out[0].ext[0] & 0xffff, 4, "hair shadow slot + 1");
        assert_eq!(out[0].ext[3] & 0xff, EXT_HAIR | EXT_ALPHA_MASK, "masked hair shadow sets EXT_HAIR");
        assert_eq!((out[0].ext[3] >> 8) & 0xff, (0.35f32 * 255.0).round() as u32);
        assert_eq!(out[1].ext[0] & 0xffff, 4, "lit shadow slot + 1");
        assert_eq!(out[1].ext[3] & 0xff, EXT_ALPHA_MASK, "non-hair shadow must never set EXT_HAIR");
        assert_eq!((out[1].ext[3] >> 8) & 0xff, 128);
    }

    #[test]
    fn hair_fringe_detection_gates_masked_textured_hair_only() {
        const ID: [f32; 16] = [1.0, 0.0, 0.0, 0.0, 0.0, 1.0, 0.0, 0.0, 0.0, 0.0, 1.0, 0.0, 0.0, 0.0, 0.0, 1.0];
        let mut hair_card = DrawItem::new(MeshId(1), ID, [1.0; 4]);
        hair_card.material = Material::Hair;
        hair_card.surface.textures.base_color = Some(TextureId(1));
        hair_card.surface.ext = MaterialExt::Hair(HairStyle { alpha_cutoff: 0.35, ..HairStyle::default() });

        let mut hair_mass = DrawItem::new(MeshId(2), ID, [1.0; 4]);
        hair_mass.material = Material::Hair;
        hair_mass.surface.textures.base_color = Some(TextureId(1));
        hair_mass.surface.ext = MaterialExt::Hair(HairStyle { alpha_cutoff: 0.0, ..HairStyle::default() });

        let mut hair_plain = DrawItem::new(MeshId(3), ID, [1.0; 4]);
        hair_plain.material = Material::Hair;

        let check = |draws: &[DrawItem]| -> bool {
            let frame = FrameDesc { draws, ..Default::default() };
            let mut plan = Plan::default();
            crate::batch::plan_into(&frame, |_| None, &mut plan);
            has_scene_blended(&frame, &plan)
        };
        assert!(check(&[hair_card]), "masked textured hair card needs Pass 2 fringe");
        assert!(!check(&[hair_mass]), "opaque textured hair mass needs no Pass 2 fringe");
        assert!(!check(&[hair_plain]), "untextured hair needs no Pass 2 fringe");
    }
}
