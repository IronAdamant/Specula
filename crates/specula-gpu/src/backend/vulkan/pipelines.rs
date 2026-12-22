//! Vulkan shader modules, graphics pipeline creation, caching, background variant compilation,
//! built-in shader hot-reload, and custom surface/post shaders.

use super::device::Device;
use super::record::PUSH_STAGES;
use super::vk::*;
use super::{pixel_format_of, vk_format_of};
use crate::frame_plan::{
    frame_pass_formats as neutral_pass_formats, validate_builtin_shader_spv, validate_custom_shader_reflection,
    BackgroundFault, PipelineVariants, SurfaceVertex, VariantFailure, Variants, BUILTIN_SHADER_NAMES,
    COMPOSITE_GRADING, COMPOSITE_LUMA, COMPOSITE_SSAO, DEPTH_FORMAT as NEUTRAL_DEPTH_FORMAT, FEAT_BLENDED,
    FEAT_DECAL_MULTIPLY, FEAT_FOG, FEAT_FORM, FEAT_FORM_AOV, FEAT_GI, FEAT_GI_PIXEL, FEAT_HDR, FEAT_OPAQUE, FEAT_SHADOWS,
    FEAT_SKINNED, FEAT_SSAO, FLASH_STATE_FORMAT as NEUTRAL_FLASH_STATE_FORMAT, FXAA_LUMA_ALPHA,
    HDR_FORMAT as NEUTRAL_HDR_FORMAT, LDR_FORMAT as NEUTRAL_LDR_FORMAT, PUSH_BYTES,
};
use crate::post::PostMode;
use crate::sprite::{FEAT_CUTOUT, FEAT_GLYPH};
use crate::{CacheRejection, GpuError, PipelineCacheLoad, PipelineStats, SkinVertex, Vertex};
use specula_shader::ast::CustomShaderKind;
use specula_shader::ir::Reflection;
use std::collections::BTreeMap;
use std::ffi::c_void;
use std::mem::{offset_of, size_of};
use std::ptr;
use std::time::Instant;

pub const LDR_FORMAT: VkFormat = vk_format_of(NEUTRAL_LDR_FORMAT);
pub const HDR_FORMAT: VkFormat = vk_format_of(NEUTRAL_HDR_FORMAT);
pub const FLASH_STATE_FORMAT: VkFormat = vk_format_of(NEUTRAL_FLASH_STATE_FORMAT);
pub const DEPTH_FORMAT: VkFormat = vk_format_of(NEUTRAL_DEPTH_FORMAT);
const SHADOW_FORMAT: VkFormat = vk_format_of(crate::shadow::SHADOW_FORMAT);
const AO_FORMAT: VkFormat = vk_format_of(crate::ssao::AO_FORMAT);
const ID_FORMAT: VkFormat = vk_format_of(crate::idbuffer::ID_FORMAT);

/// Every built-in shader module, by name and compiled SPIR-V; [`Shader`] indexes this table.
static SHADERS: [(&str, &[u8]); 60] = [
    ("mesh.vert", include_bytes!("../../../shaders/mesh.vert.spv")),
    ("mesh.frag", include_bytes!("../../../shaders/mesh.frag.spv")),
    ("shadow.vert", include_bytes!("../../../shaders/shadow.vert.spv")),
    ("fullscreen.vert", include_bytes!("../../../shaders/fullscreen.vert.spv")),
    ("bloom_down.frag", include_bytes!("../../../shaders/bloom_down.frag.spv")),
    ("bloom_up.frag", include_bytes!("../../../shaders/bloom_up.frag.spv")),
    ("composite.frag", include_bytes!("../../../shaders/composite.frag.spv")),
    ("fxaa.frag", include_bytes!("../../../shaders/fxaa.frag.spv")),
    ("sky.vert", include_bytes!("../../../shaders/sky.vert.spv")),
    ("sky.frag", include_bytes!("../../../shaders/sky.frag.spv")),
    ("overlay.vert", include_bytes!("../../../shaders/overlay.vert.spv")),
    ("overlay.frag", include_bytes!("../../../shaders/overlay.frag.spv")),
    ("mesh_skin.vert", include_bytes!("../../../shaders/mesh_skin.vert.spv")),
    ("mesh_tex.vert", include_bytes!("../../../shaders/mesh_tex.vert.spv")),
    ("mesh_skin_tex.vert", include_bytes!("../../../shaders/mesh_skin_tex.vert.spv")),
    ("mesh_tex.frag", include_bytes!("../../../shaders/mesh_tex.frag.spv")),
    ("shadow_skin.vert", include_bytes!("../../../shaders/shadow_skin.vert.spv")),
    ("shadow_mask.vert", include_bytes!("../../../shaders/shadow_mask.vert.spv")),
    ("shadow_skin_mask.vert", include_bytes!("../../../shaders/shadow_skin_mask.vert.spv")),
    ("shadow_mask.frag", include_bytes!("../../../shaders/shadow_mask.frag.spv")),
    ("ssao.frag", include_bytes!("../../../shaders/ssao.frag.spv")),
    ("ssao_blur.frag", include_bytes!("../../../shaders/ssao_blur.frag.spv")),
    ("sprite.vert", include_bytes!("../../../shaders/sprite.vert.spv")),
    ("sprite.frag", include_bytes!("../../../shaders/sprite.frag.spv")),
    ("shape.vert", include_bytes!("../../../shaders/shape.vert.spv")),
    ("shape.frag", include_bytes!("../../../shaders/shape.frag.spv")),
    ("sprite_shadow.vert", include_bytes!("../../../shaders/sprite_shadow.vert.spv")),
    ("sprite_shadow.frag", include_bytes!("../../../shaders/sprite_shadow.frag.spv")),
    ("ids.vert", include_bytes!("../../../shaders/ids.vert.spv")),
    ("ids.frag", include_bytes!("../../../shaders/ids.frag.spv")),
    ("ids_count.frag", include_bytes!("../../../shaders/ids_count.frag.spv")),
    ("ids_resolve.frag", include_bytes!("../../../shaders/ids_resolve.frag.spv")),
    ("ids_skin.vert", include_bytes!("../../../shaders/ids_skin.vert.spv")),
    ("ids_tex.vert", include_bytes!("../../../shaders/ids_tex.vert.spv")),
    ("ids_skin_tex.vert", include_bytes!("../../../shaders/ids_skin_tex.vert.spv")),
    ("ids_tex.frag", include_bytes!("../../../shaders/ids_tex.frag.spv")),
    ("ids_count_tex.frag", include_bytes!("../../../shaders/ids_count_tex.frag.spv")),
    ("ids_sprite.vert", include_bytes!("../../../shaders/ids_sprite.vert.spv")),
    ("ids_sprite.frag", include_bytes!("../../../shaders/ids_sprite.frag.spv")),
    ("ids_shape.vert", include_bytes!("../../../shaders/ids_shape.vert.spv")),
    ("ids_shape.frag", include_bytes!("../../../shaders/ids_shape.frag.spv")),
    ("ids_sprite_count.frag", include_bytes!("../../../shaders/ids_sprite_count.frag.spv")),
    ("particle.vert", include_bytes!("../../../shaders/particle.vert.spv")),
    ("particle.frag", include_bytes!("../../../shaders/particle.frag.spv")),
    ("decal.vert", include_bytes!("../../../shaders/decal.vert.spv")),
    ("decal.frag", include_bytes!("../../../shaders/decal.frag.spv")),
    ("flash_state.frag", include_bytes!("../../../shaders/flash_state.frag.spv")),
    ("flash_cells.frag", include_bytes!("../../../shaders/flash_cells.frag.spv")),
    ("terrain.vert", include_bytes!("../../../shaders/terrain.vert.spv")),
    ("terrain.frag", include_bytes!("../../../shaders/terrain.frag.spv")),
    ("terrain_shadow.vert", include_bytes!("../../../shaders/terrain_shadow.vert.spv")),
    ("ids_terrain.vert", include_bytes!("../../../shaders/ids_terrain.vert.spv")),
    ("water.frag", include_bytes!("../../../shaders/water.frag.spv")),
    ("shadow_sway.vert", include_bytes!("../../../shaders/shadow_sway.vert.spv")),
    ("shadow_sway.frag", include_bytes!("../../../shaders/shadow_sway.frag.spv")),
    ("mesh_form.frag", include_bytes!("../../../shaders/mesh_form.frag.spv")),
    ("mesh_tex_form.frag", include_bytes!("../../../shaders/mesh_tex_form.frag.spv")),
    ("terrain_form.frag", include_bytes!("../../../shaders/terrain_form.frag.spv")),
    ("hair.frag", include_bytes!("../../../shaders/hair.frag.spv")),
    ("hair_tex.frag", include_bytes!("../../../shaders/hair_tex.frag.spv")),
];

const _: () = assert!(SHADERS.len() == BUILTIN_SHADER_NAMES.len());

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum Shader {
    MeshVert = 0,
    MeshFrag = 1,
    ShadowVert = 2,
    FullscreenVert = 3,
    BloomDownFrag = 4,
    BloomUpFrag = 5,
    CompositeFrag = 6,
    FxaaFrag = 7,
    SkyVert = 8,
    SkyFrag = 9,
    OverlayVert = 10,
    OverlayFrag = 11,
    MeshSkinVert = 12,
    MeshTexVert = 13,
    MeshSkinTexVert = 14,
    MeshTexFrag = 15,
    ShadowSkinVert = 16,
    ShadowMaskVert = 17,
    ShadowSkinMaskVert = 18,
    ShadowMaskFrag = 19,
    SsaoFrag = 20,
    SsaoBlurFrag = 21,
    SpriteVert = 22,
    SpriteFrag = 23,
    ShapeVert = 24,
    ShapeFrag = 25,
    SpriteShadowVert = 26,
    SpriteShadowFrag = 27,
    IdsVert = 28,
    IdsFrag = 29,
    IdsCountFrag = 30,
    IdsResolveFrag = 31,
    IdsSkinVert = 32,
    IdsTexVert = 33,
    IdsSkinTexVert = 34,
    IdsTexFrag = 35,
    IdsCountTexFrag = 36,
    IdsSpriteVert = 37,
    IdsSpriteFrag = 38,
    IdsShapeVert = 39,
    IdsShapeFrag = 40,
    IdsSpriteCountFrag = 41,
    ParticleVert = 42,
    ParticleFrag = 43,
    DecalVert = 44,
    DecalFrag = 45,
    FlashStateFrag = 46,
    FlashCellsFrag = 47,
    TerrainVert = 48,
    TerrainFrag = 49,
    TerrainShadowVert = 50,
    IdsTerrainVert = 51,
    WaterFrag = 52,
    ShadowSwayVert = 53,
    ShadowSwayFrag = 54,
    MeshFormFrag = 55,
    MeshTexFormFrag = 56,
    TerrainFormFrag = 57,
    HairFrag = 58,
    HairTexFrag = 59,
}

fn composite_features(mode: PostMode) -> u32 {
    (if mode.grading { COMPOSITE_GRADING } else { 0 })
        | (if mode.ssao { COMPOSITE_SSAO } else { 0 })
        | if mode.fxaa { COMPOSITE_LUMA } else { 0 }
}

const OPAQUE_VARIANTS: [(bool, bool); 4] = [(false, false), (true, false), (false, true), (true, true)];
const BLENDED_VARIANTS: [(bool, bool); 2] = [(false, false), (true, false)];
const FEATURE_SETS: [u32; 4] = [0, FEAT_SHADOWS, FEAT_FOG, FEAT_SHADOWS | FEAT_FOG];

fn feature_sets(v: Variants) -> impl Iterator<Item = u32> {
    let with = move |on: bool, extra: u32| FEATURE_SETS.into_iter().filter(move |_| on).map(move |f| f | extra);
    FEATURE_SETS.into_iter().chain(with(v.gi, FEAT_GI)).chain(with(v.gi_pixel, FEAT_GI | FEAT_GI_PIXEL))
}

fn scene_keys(format: VkFormat, include: impl Fn(bool, bool) -> bool, v: Variants) -> Vec<PipelineKey> {
    let mut keys = Vec::new();
    for blended in [false, true] {
        let variants: &[(bool, bool)] = if blended { &BLENDED_VARIANTS } else { &OPAQUE_VARIANTS };
        for features in feature_sets(v) {
            for &(skinned, textured) in variants.iter().filter(|(s, t)| include(*s, *t)) {
                keys.push(PipelineKey::Mesh { format, blended, features, skinned, textured });
                if !blended {
                    keys.push(PipelineKey::Hair { format, blended: false, features, skinned, textured });
                    if textured {
                        keys.push(PipelineKey::Hair { format, blended: true, features, skinned, textured: true });
                    }
                }
                if format == HDR_FORMAT {
                    keys.push(PipelineKey::Mesh { format, blended, features: features | FEAT_SSAO, skinned, textured });
                    if !blended {
                        keys.push(PipelineKey::Hair { format, blended: false, features: features | FEAT_SSAO, skinned, textured });
                        if textured {
                            keys.push(PipelineKey::Hair { format, blended: true, features: features | FEAT_SSAO, skinned, textured: true });
                        }
                    }
                }
            }
        }
    }
    keys
}

pub(crate) fn id_keys(include: impl Fn(bool, bool) -> bool, counting: bool) -> Vec<PipelineKey> {
    use crate::idbuffer::IdPass;
    let mut keys = Vec::new();
    for (skinned, textured) in OPAQUE_VARIANTS.into_iter().filter(|(s, t)| include(*s, *t)) {
        keys.push(PipelineKey::Ids { pass: IdPass::Opaque, skinned, textured });
        if counting {
            keys.push(PipelineKey::Ids { pass: IdPass::Raster, skinned, textured });
        }
    }
    if include(false, false) {
        keys.push(PipelineKey::Ids2d { pass: IdPass::Opaque, shape: false });
        if counting {
            for pass in [IdPass::Insert, IdPass::Raster] {
                keys.push(PipelineKey::Ids2d { pass, shape: false });
                keys.push(PipelineKey::Ids2d { pass, shape: true });
            }
        }
    }
    if counting {
        for (skinned, _) in BLENDED_VARIANTS.into_iter().filter(|(s, t)| include(*s, *t)) {
            keys.push(PipelineKey::Ids { pass: IdPass::Insert, skinned, textured: false });
        }
        if include(false, false) {
            keys.push(PipelineKey::Ids { pass: IdPass::Resolve, skinned: false, textured: false });
        }
    }
    keys
}

fn terrain_keys(formats: &[VkFormat], counting: bool, v: Variants) -> Vec<PipelineKey> {
    let mut keys = Vec::new();
    for &format in formats {
        for features in feature_sets(v) {
            let sets: &[u32] = if format == HDR_FORMAT { &[0, FEAT_SSAO] } else { &[0] };
            for &ssao in sets {
                keys.push(PipelineKey::Terrain { format, features: features | ssao });
                keys.push(PipelineKey::Water { format, features: features | ssao });
            }
        }
    }
    keys.push(PipelineKey::TerrainShadow);
    keys.push(PipelineKey::IdsTerrain { raster: false });
    if counting {
        keys.push(PipelineKey::IdsTerrain { raster: true });
    }
    keys
}

/// Identity of the device a pipeline cache blob must come from.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct CacheIdentity {
    pub vendor_id: u32,
    pub device_id: u32,
    pub uuid: [u8; VK_UUID_SIZE],
}

/// Check a `VkPipelineCacheHeaderVersionOne` against this device.
pub fn check_cache_header(blob: &[u8], id: &CacheIdentity) -> Result<(), CacheRejection> {
    if blob.len() < 32 {
        return Err(CacheRejection::TooShort { len: blob.len() });
    }
    let word = |i: usize| u32::from_le_bytes([blob[i], blob[i + 1], blob[i + 2], blob[i + 3]]);
    let (header_size, header_version) = (word(0), word(4));
    if header_version != VK_PIPELINE_CACHE_HEADER_VERSION_ONE || header_size < 32 || header_size as usize > blob.len() {
        return Err(CacheRejection::BadHeader { header_size, header_version });
    }
    if word(8) != id.vendor_id {
        return Err(CacheRejection::OtherVendor { vendor_id: word(8) });
    }
    if word(12) != id.device_id {
        return Err(CacheRejection::OtherDevice { device_id: word(12) });
    }
    if blob[16..32] != id.uuid {
        return Err(CacheRejection::OtherDriver);
    }
    Ok(())
}

/// One graphics pipeline.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum PipelineKey {
    Mesh { format: VkFormat, blended: bool, features: u32, skinned: bool, textured: bool },
    /// Built-in anisotropic hair/fur shader (`Material::Hair`, two-sided: Pass 1 opaque
    /// depth-writing core or Pass 2 depth-tested alpha-blended wisp fringe).
    Hair { format: VkFormat, blended: bool, features: u32, skinned: bool, textured: bool },
    Shadow { skinned: bool, masked: bool },
    ShadowSway,
    BloomDown,
    BloomUp,
    Composite { format: VkFormat, features: u32 },
    Fxaa { format: VkFormat, luma_alpha: bool },
    FlashState,
    FlashCells,
    Sky { format: VkFormat, fog: bool },
    Overlay { format: VkFormat, depth: bool },
    Sprite { format: VkFormat, cutout: bool, features: u32 },
    Shape { format: VkFormat, fog: bool, ssao: bool },
    SpriteShadow,
    Ssao,
    SsaoBlur,
    Ids { pass: crate::idbuffer::IdPass, skinned: bool, textured: bool },
    Ids2d { pass: crate::idbuffer::IdPass, shape: bool },
    Particle { format: VkFormat, features: u32 },
    Decal { format: VkFormat, features: u32, multiply: bool },
    Terrain { format: VkFormat, features: u32 },
    TerrainShadow,
    IdsTerrain { raster: bool },
    Water { format: VkFormat, features: u32 },
}

fn particle_key(format: VkFormat, features: u32) -> PipelineKey {
    PipelineKey::Particle { format, features: features & (FEAT_FOG | FEAT_SSAO | FEAT_GI) }
}

fn decal_key(format: VkFormat, features: u32, multiply: bool) -> PipelineKey {
    let keep = if multiply { FEAT_FOG | FEAT_SSAO } else { FEAT_SHADOWS | FEAT_FOG | FEAT_SSAO | FEAT_GI };
    PipelineKey::Decal { format, features: features & keep, multiply }
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum VertexInput {
    None,
    Mesh { skinned: bool, textured: bool },
    Position { skinned: bool, uv: bool, color: bool },
    PositionNormal { skinned: bool, uv: bool },
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum Blend {
    Off,
    Premultiplied,
    PremultipliedKeepAlpha,
    Mask(VkFlags),
    Multiply,
}

#[derive(Clone, Copy, Debug)]
struct PipelineDesc {
    vert: Shader,
    frag: Option<Shader>,
    spec: u32,
    vertex: VertexInput,
    color: Option<VkFormat>,
    depth: Option<VkFormat>,
    depth_test: bool,
    depth_write: bool,
    compare: Option<i32>,
    blend: Blend,
    depth_bias: bool,
    cull_front: bool,
}

impl PipelineKey {
    fn of_form(self) -> bool {
        matches!(self, PipelineKey::Mesh { features, .. } | PipelineKey::Terrain { features, .. } if features & FEAT_FORM != 0)
    }

    fn desc(self) -> PipelineDesc {
        match self {
            PipelineKey::Mesh { format, blended, features, skinned, textured } => PipelineDesc {
                vert: match (skinned, textured) {
                    (false, false) => Shader::MeshVert,
                    (true, false) => Shader::MeshSkinVert,
                    (false, true) => Shader::MeshTexVert,
                    (true, true) => Shader::MeshSkinTexVert,
                },
                frag: Some(match (textured, features & FEAT_FORM != 0) {
                    (false, false) => Shader::MeshFrag,
                    (true, false) => Shader::MeshTexFrag,
                    (false, true) => Shader::MeshFormFrag,
                    (true, true) => Shader::MeshTexFormFrag,
                }),
                spec: features
                    | if format == HDR_FORMAT { FEAT_HDR } else { 0 }
                    | if blended { FEAT_BLENDED } else { FEAT_OPAQUE }
                    | if skinned { FEAT_SKINNED } else { 0 },
                vertex: VertexInput::Mesh { skinned, textured },
                color: Some(format),
                depth: Some(DEPTH_FORMAT),
                depth_test: true,
                depth_write: !blended,
                compare: None,
                blend: match (blended, features & FEAT_SSAO != 0) {
                    (false, _) => Blend::Off,
                    (true, false) => Blend::Premultiplied,
                    (true, true) => Blend::PremultipliedKeepAlpha,
                },
                depth_bias: false,
                cull_front: false,
            },
            PipelineKey::Hair { format, blended, features, skinned, textured } => PipelineDesc {
                vert: match (skinned, textured) {
                    (false, false) => Shader::MeshVert,
                    (true, false) => Shader::MeshSkinVert,
                    (false, true) => Shader::MeshTexVert,
                    (true, true) => Shader::MeshSkinTexVert,
                },
                frag: Some(if textured { Shader::HairTexFrag } else { Shader::HairFrag }),
                spec: features
                    | if format == HDR_FORMAT { FEAT_HDR } else { 0 }
                    | if blended { FEAT_BLENDED } else { FEAT_OPAQUE }
                    | if skinned { FEAT_SKINNED } else { 0 },
                vertex: VertexInput::Mesh { skinned, textured },
                color: Some(format),
                depth: Some(DEPTH_FORMAT),
                depth_test: true,
                depth_write: !blended,
                compare: None,
                blend: match (blended, features & FEAT_SSAO != 0) {
                    (false, _) => Blend::Off,
                    (true, false) => Blend::Premultiplied,
                    (true, true) => Blend::PremultipliedKeepAlpha,
                },
                depth_bias: false,
                cull_front: false,
            },
            PipelineKey::Shadow { skinned, masked } => PipelineDesc {
                vert: match (skinned, masked) {
                    (false, false) => Shader::ShadowVert,
                    (true, false) => Shader::ShadowSkinVert,
                    (false, true) => Shader::ShadowMaskVert,
                    (true, true) => Shader::ShadowSkinMaskVert,
                },
                frag: masked.then_some(Shader::ShadowMaskFrag),
                spec: 0,
                vertex: if masked {
                    VertexInput::PositionNormal { skinned, uv: true }
                } else {
                    VertexInput::Position { skinned, uv: false, color: true }
                },
                color: None,
                depth: Some(SHADOW_FORMAT),
                depth_test: true,
                depth_write: true,
                compare: Some(VK_COMPARE_OP_LESS),
                blend: Blend::Off,
                depth_bias: true,
                cull_front: false,
            },
            PipelineKey::ShadowSway => PipelineDesc {
                vert: Shader::ShadowSwayVert,
                frag: Some(Shader::ShadowSwayFrag),
                spec: 0,
                vertex: VertexInput::Position { skinned: false, uv: false, color: true },
                color: None,
                depth: Some(SHADOW_FORMAT),
                depth_test: true,
                depth_write: true,
                compare: Some(VK_COMPARE_OP_LESS),
                blend: Blend::Off,
                depth_bias: true,
                cull_front: false,
            },
            PipelineKey::BloomDown => fullscreen(Shader::BloomDownFrag, HDR_FORMAT, Blend::Off),
            PipelineKey::BloomUp => fullscreen(Shader::BloomUpFrag, HDR_FORMAT, Blend::Off),
            PipelineKey::Composite { format, features } => {
                PipelineDesc { spec: features, ..fullscreen(Shader::CompositeFrag, format, Blend::Off) }
            }
            PipelineKey::Fxaa { format, luma_alpha } => {
                PipelineDesc { spec: if luma_alpha { FXAA_LUMA_ALPHA } else { 0 }, ..fullscreen(Shader::FxaaFrag, format, Blend::Off) }
            }
            PipelineKey::FlashState => fullscreen(Shader::FlashStateFrag, FLASH_STATE_FORMAT, Blend::Off),
            PipelineKey::FlashCells => fullscreen(Shader::FlashCellsFrag, HDR_FORMAT, Blend::Off),
            PipelineKey::Sky { format, fog } => PipelineDesc {
                vert: Shader::SkyVert,
                frag: Some(Shader::SkyFrag),
                spec: if fog { FEAT_FOG } else { 0 } | if format == HDR_FORMAT { FEAT_HDR } else { 0 },
                vertex: VertexInput::None,
                color: Some(format),
                depth: Some(DEPTH_FORMAT),
                depth_test: true,
                depth_write: false,
                compare: Some(VK_COMPARE_OP_EQUAL),
                blend: Blend::Off,
                depth_bias: false,
                cull_front: false,
            },
            PipelineKey::Sprite { format, cutout, features } => PipelineDesc {
                vert: Shader::SpriteVert,
                frag: Some(Shader::SpriteFrag),
                spec: features | if format == HDR_FORMAT { FEAT_HDR } else { 0 } | if cutout { FEAT_CUTOUT } else { 0 },
                vertex: VertexInput::None,
                color: Some(format),
                depth: Some(DEPTH_FORMAT),
                depth_test: true,
                depth_write: cutout,
                compare: None,
                blend: match (cutout, features & FEAT_SSAO != 0) {
                    (true, _) => Blend::Off,
                    (false, false) => Blend::Premultiplied,
                    (false, true) => Blend::PremultipliedKeepAlpha,
                },
                depth_bias: false,
                cull_front: false,
            },
            PipelineKey::Shape { format, fog, ssao } => PipelineDesc {
                vert: Shader::ShapeVert,
                frag: Some(Shader::ShapeFrag),
                spec: if fog { FEAT_FOG } else { 0 } | if format == HDR_FORMAT { FEAT_HDR } else { 0 },
                vertex: VertexInput::Mesh { skinned: false, textured: false },
                color: Some(format),
                depth: Some(DEPTH_FORMAT),
                depth_test: true,
                depth_write: false,
                compare: None,
                blend: if ssao { Blend::PremultipliedKeepAlpha } else { Blend::Premultiplied },
                depth_bias: false,
                cull_front: false,
            },
            PipelineKey::SpriteShadow => PipelineDesc {
                vert: Shader::SpriteShadowVert,
                frag: Some(Shader::SpriteShadowFrag),
                spec: 0,
                vertex: VertexInput::None,
                color: None,
                depth: Some(SHADOW_FORMAT),
                depth_test: true,
                depth_write: true,
                compare: Some(VK_COMPARE_OP_LESS),
                blend: Blend::Off,
                depth_bias: true,
                cull_front: false,
            },
            PipelineKey::Overlay { format, depth } => PipelineDesc {
                vert: Shader::OverlayVert,
                frag: Some(Shader::OverlayFrag),
                spec: 0,
                vertex: VertexInput::None,
                color: Some(format),
                depth: depth.then_some(DEPTH_FORMAT),
                depth_test: false,
                depth_write: false,
                compare: Some(VK_COMPARE_OP_LESS),
                blend: Blend::Premultiplied,
                depth_bias: false,
                cull_front: false,
            },
            PipelineKey::Ssao => fullscreen(Shader::SsaoFrag, AO_FORMAT, Blend::Off),
            PipelineKey::SsaoBlur => fullscreen(Shader::SsaoBlurFrag, AO_FORMAT, Blend::Off),
            PipelineKey::Ids2d { pass, shape } => {
                use crate::idbuffer::IdPass;
                PipelineDesc {
                    vert: if shape { Shader::IdsShapeVert } else { Shader::IdsSpriteVert },
                    frag: Some(match (shape, pass) {
                        (true, _) => Shader::IdsShapeFrag,
                        (false, IdPass::Opaque) => Shader::IdsSpriteFrag,
                        (false, _) => Shader::IdsSpriteCountFrag,
                    }),
                    spec: match pass {
                        IdPass::Opaque => 0,
                        IdPass::Insert => 1,
                        _ => 2,
                    },
                    vertex: if shape { VertexInput::Mesh { skinned: false, textured: false } } else { VertexInput::None },
                    color: Some(ID_FORMAT),
                    depth: Some(DEPTH_FORMAT),
                    depth_test: pass != IdPass::Raster,
                    depth_write: pass == IdPass::Opaque,
                    compare: if pass == IdPass::Raster { Some(VK_COMPARE_OP_LESS) } else { None },
                    blend: Blend::Mask(if pass == IdPass::Opaque { VK_COLOR_COMPONENT_RGBA } else { 0 }),
                    depth_bias: false,
                    cull_front: false,
                }
            }
            PipelineKey::Ids { pass, skinned, textured } => {
                use crate::idbuffer::IdPass;
                let in_id_buffer = matches!(pass, IdPass::Opaque | IdPass::Insert | IdPass::Raster);
                PipelineDesc {
                    vert: match (pass, skinned, textured) {
                        (IdPass::Resolve, ..) => Shader::FullscreenVert,
                        (_, false, false) => Shader::IdsVert,
                        (_, true, false) => Shader::IdsSkinVert,
                        (_, false, true) => Shader::IdsTexVert,
                        (_, true, true) => Shader::IdsSkinTexVert,
                    },
                    frag: Some(match (pass, textured) {
                        (IdPass::Opaque, false) => Shader::IdsFrag,
                        (IdPass::Opaque, true) => Shader::IdsTexFrag,
                        (IdPass::Resolve, _) => Shader::IdsResolveFrag,
                        (_, false) => Shader::IdsCountFrag,
                        (_, true) => Shader::IdsCountTexFrag,
                    }),
                    spec: (pass == IdPass::Raster) as u32,
                    vertex: if pass == IdPass::Resolve {
                        VertexInput::None
                    } else {
                        VertexInput::PositionNormal { skinned, uv: textured }
                    },
                    color: in_id_buffer.then_some(ID_FORMAT),
                    depth: Some(DEPTH_FORMAT),
                    depth_test: matches!(pass, IdPass::Opaque | IdPass::Insert),
                    depth_write: pass == IdPass::Opaque,
                    compare: if matches!(pass, IdPass::Raster | IdPass::Resolve) { Some(VK_COMPARE_OP_LESS) } else { None },
                    blend: Blend::Mask(if pass == IdPass::Opaque { VK_COLOR_COMPONENT_RGBA } else { 0 }),
                    depth_bias: false,
                    cull_front: false,
                }
            }
            PipelineKey::Particle { format, features } => PipelineDesc {
                vert: Shader::ParticleVert,
                frag: Some(Shader::ParticleFrag),
                spec: features | if format == HDR_FORMAT { FEAT_HDR } else { 0 },
                vertex: VertexInput::None,
                color: Some(format),
                depth: None,
                depth_test: false,
                depth_write: false,
                compare: Some(VK_COMPARE_OP_LESS),
                blend: if features & FEAT_SSAO != 0 { Blend::PremultipliedKeepAlpha } else { Blend::Premultiplied },
                depth_bias: false,
                cull_front: false,
            },
            PipelineKey::Decal { format, features, multiply } => PipelineDesc {
                vert: Shader::DecalVert,
                frag: Some(Shader::DecalFrag),
                spec: features
                    | if format == HDR_FORMAT { FEAT_HDR } else { 0 }
                    | if multiply { FEAT_DECAL_MULTIPLY } else { 0 },
                vertex: VertexInput::None,
                color: Some(format),
                depth: None,
                depth_test: false,
                depth_write: false,
                compare: Some(VK_COMPARE_OP_LESS),
                blend: match (multiply, features & FEAT_SSAO != 0) {
                    (true, _) => Blend::Multiply,
                    (false, false) => Blend::Premultiplied,
                    (false, true) => Blend::PremultipliedKeepAlpha,
                },
                depth_bias: false,
                cull_front: true,
            },
            PipelineKey::Terrain { format, features } => PipelineDesc {
                vert: Shader::TerrainVert,
                frag: Some(if features & FEAT_FORM != 0 { Shader::TerrainFormFrag } else { Shader::TerrainFrag }),
                spec: features | if format == HDR_FORMAT { FEAT_HDR } else { 0 } | FEAT_OPAQUE,
                vertex: VertexInput::Position { skinned: false, uv: false, color: false },
                color: Some(format),
                depth: Some(DEPTH_FORMAT),
                depth_test: true,
                depth_write: true,
                compare: None,
                blend: Blend::Off,
                depth_bias: false,
                cull_front: false,
            },
            PipelineKey::TerrainShadow => PipelineDesc {
                vert: Shader::TerrainShadowVert,
                frag: None,
                spec: 0,
                vertex: VertexInput::Position { skinned: false, uv: false, color: false },
                color: None,
                depth: Some(SHADOW_FORMAT),
                depth_test: true,
                depth_write: true,
                compare: Some(VK_COMPARE_OP_LESS),
                blend: Blend::Off,
                depth_bias: true,
                cull_front: false,
            },
            PipelineKey::IdsTerrain { raster } => PipelineDesc {
                vert: Shader::IdsTerrainVert,
                frag: Some(if raster { Shader::IdsCountFrag } else { Shader::IdsFrag }),
                spec: raster as u32,
                vertex: VertexInput::Position { skinned: false, uv: false, color: false },
                color: Some(ID_FORMAT),
                depth: Some(DEPTH_FORMAT),
                depth_test: !raster,
                depth_write: !raster,
                compare: if raster { Some(VK_COMPARE_OP_LESS) } else { None },
                blend: Blend::Mask(if raster { 0 } else { VK_COLOR_COMPONENT_RGBA }),
                depth_bias: false,
                cull_front: false,
            },
            PipelineKey::Water { format, features } => PipelineDesc {
                vert: Shader::MeshVert,
                frag: Some(Shader::WaterFrag),
                spec: features | if format == HDR_FORMAT { FEAT_HDR } else { 0 },
                vertex: VertexInput::Mesh { skinned: false, textured: false },
                color: Some(format),
                depth: None,
                depth_test: false,
                depth_write: false,
                compare: Some(VK_COMPARE_OP_LESS),
                blend: if features & FEAT_SSAO != 0 { Blend::PremultipliedKeepAlpha } else { Blend::Premultiplied },
                depth_bias: false,
                cull_front: false,
            },
        }
    }
}

fn fullscreen(frag: Shader, format: VkFormat, blend: Blend) -> PipelineDesc {
    PipelineDesc {
        vert: Shader::FullscreenVert,
        frag: Some(frag),
        spec: 0,
        vertex: VertexInput::None,
        color: Some(format),
        depth: None,
        depth_test: false,
        depth_write: false,
        compare: Some(VK_COMPARE_OP_LESS),
        blend,
        depth_bias: false,
        cull_front: false,
    }
}

pub struct Pipelines {
    modules: Vec<VkShaderModule>,
    pub layout: VkPipelineLayout,
    cache: VkPipelineCache,
    by_key: Vec<(PipelineKey, VkPipeline)>,
    created: u32,
    warm_at: Option<u32>,
    create_ms: f64,
    cache_load: PipelineCacheLoad,
    pub variants: Variants,
    ids_counting: bool,
    background: Background,
    builtin_overrides: BTreeMap<String, usize>,
    custom_shaders: BTreeMap<String, CustomShaderEntry>,
    active_custom_surface: Option<String>,
    active_custom_post: Option<String>,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, PartialOrd, Ord)]
struct CustomSurfaceKey {
    format: VkFormat,
    blended: bool,
    features: u32,
    skinned: bool,
    textured: bool,
}

enum CustomPipelines {
    Surface {
        untextured_module: Option<VkShaderModule>,
        textured_module: Option<VkShaderModule>,
        variants: BTreeMap<CustomSurfaceKey, VkPipeline>,
    },
    Post {
        module: VkShaderModule,
        formats: BTreeMap<VkFormat, VkPipeline>,
    },
}

struct CustomShaderEntry {
    kind: CustomShaderKind,
    pipelines: CustomPipelines,
}

enum CustomShaderRebuild {
    Surface(Vec<(CustomSurfaceKey, VkPipeline)>),
    Post(Vec<(VkFormat, VkPipeline)>),
}

#[derive(Clone)]
struct CreateCtx {
    device: VkDevice,
    create: unsafe extern "system" fn(
        VkDevice,
        u64,
        u32,
        *const VkGraphicsPipelineCreateInfo,
        *const c_void,
        *mut VkPipeline,
    ) -> VkResult,
    modules: Vec<VkShaderModule>,
    layout: VkPipelineLayout,
    cache: VkPipelineCache,
}

// SAFETY: a VkDevice may be used from any thread; vkCreateGraphicsPipelines externally
// synchronizes none of its parameters here (the pipeline cache was created without
// VK_PIPELINE_CACHE_CREATE_EXTERNALLY_SYNCHRONIZED_BIT, so the driver synchronizes it), and the
// shader modules and layout are only read. `Pipelines` joins the worker before destroying any
// of them (`destroy` -> `poll_background(true)`).
unsafe impl Send for CreateCtx {}

type BuildResults = std::sync::Arc<std::sync::Mutex<Vec<(PipelineKey, Result<VkPipeline, GpuError>)>>>;

struct BackgroundBuild {
    want: Variants,
    formats: Vec<VkFormat>,
    results: BuildResults,
    job: std::thread::JoinHandle<()>,
    started: Instant,
}

#[derive(Default)]
struct Background {
    pending: Option<BackgroundBuild>,
    queued: Variants,
    requeue: Option<(Variants, Vec<VkFormat>)>,
    failure: Option<VariantFailure>,
    inject: Option<BackgroundFault>,
    created: u32,
    failed: u32,
    ms: f64,
}

/// The Vulkan pipelines one frame uses; `VK_NULL_HANDLE` for passes the frame doesn't run.
#[derive(Clone, Copy)]
pub struct FramePipelines {
    pub layout: VkPipelineLayout,
    pub opaque: [VkPipeline; 4],
    /// Built-in anisotropic hair/fur pipelines by `skinned | (textured << 1)` (Pass 1 opaque core).
    pub hair: [VkPipeline; 4],
    /// Built-in anisotropic hair/fur alpha-blended wisp fringe pipelines (Pass 2, textured,
    /// depth-write off) by `skinned as usize`.
    pub hair_blended: [VkPipeline; 2],
    pub blended: [VkPipeline; 2],
    pub shadow: [VkPipeline; 5],
    pub sky: VkPipeline,
    pub bloom_down: VkPipeline,
    pub bloom_up: VkPipeline,
    pub composite: VkPipeline,
    pub fxaa: VkPipeline,
    pub flash_state: VkPipeline,
    pub flash_cells: VkPipeline,
    pub overlay: VkPipeline,
    pub sprite_cutout: VkPipeline,
    pub sprite_blended: VkPipeline,
    pub glyph: VkPipeline,
    pub shape: VkPipeline,
    pub sprite_shadow: VkPipeline,
    pub ssao: VkPipeline,
    pub ssao_blur: VkPipeline,
    pub particle: VkPipeline,
    pub decal_lit: VkPipeline,
    pub decal_multiply: VkPipeline,
    pub terrain: VkPipeline,
    pub terrain_shadow: VkPipeline,
    pub water: VkPipeline,
    pub overlay_flat: VkPipeline,
    pub custom_post: VkPipeline,
    pub custom_blended: [VkPipeline; 4],
}

fn spirv_words(bytes: &[u8]) -> Vec<u32> {
    bytes.as_chunks::<4>().0.iter().map(|c| u32::from_le_bytes([c[0], c[1], c[2], c[3]])).collect()
}

fn create_shader(dev: &Device, spv: &[u8], what: &str) -> Result<VkShaderModule, GpuError> {
    let words = spirv_words(spv);
    let info = VkShaderModuleCreateInfo {
        s_type: ST_SHADER_MODULE_CREATE_INFO,
        p_next: ptr::null(),
        flags: 0,
        code_size: words.len() * 4,
        p_code: words.as_ptr(),
    };
    let mut module = VK_NULL_HANDLE;
    // SAFETY: `words` is 4-byte aligned SPIR-V that outlives the call.
    let r = unsafe { (dev.fns.create_shader_module)(dev.handle, &info, ptr::null(), &mut module) };
    if r != VK_SUCCESS {
        return Err(GpuError::vk(&format!("vkCreateShaderModule ({what})"), r));
    }
    Ok(module)
}

fn create_cache(dev: &Device, data: &[u8]) -> Result<VkPipelineCache, VkResult> {
    let info = VkPipelineCacheCreateInfo {
        s_type: ST_PIPELINE_CACHE_CREATE_INFO,
        p_next: ptr::null(),
        flags: 0,
        initial_data_size: data.len(),
        p_initial_data: if data.is_empty() { ptr::null() } else { data.as_ptr() as *const c_void },
    };
    let mut cache = VK_NULL_HANDLE;
    // SAFETY: valid device; `data` outlives the call.
    let r = unsafe { (dev.fns.create_pipeline_cache)(dev.handle, &info, ptr::null(), &mut cache) };
    if r == VK_SUCCESS {
        Ok(cache)
    } else {
        Err(r)
    }
}

impl Pipelines {
    pub fn new(
        dev: &Device,
        set_layout: VkDescriptorSetLayout,
        cache_blob: Option<&[u8]>,
        id: &CacheIdentity,
    ) -> Result<Pipelines, GpuError> {
        let mut p = Pipelines {
            modules: Vec::new(),
            layout: VK_NULL_HANDLE,
            cache: VK_NULL_HANDLE,
            by_key: Vec::new(),
            created: 0,
            warm_at: None,
            create_ms: 0.0,
            cache_load: PipelineCacheLoad::NotProvided,
            variants: Variants::default(),
            ids_counting: false,
            background: Background::default(),
            builtin_overrides: BTreeMap::new(),
            custom_shaders: BTreeMap::new(),
            active_custom_surface: None,
            active_custom_post: None,
        };
        let result = (|| {
            for (name, spv) in SHADERS {
                p.modules.push(create_shader(dev, spv, name)?);
            }
            let range = VkPushConstantRange { stage_flags: PUSH_STAGES, offset: 0, size: PUSH_BYTES };
            let info = VkPipelineLayoutCreateInfo {
                s_type: ST_PIPELINE_LAYOUT_CREATE_INFO,
                p_next: ptr::null(),
                flags: 0,
                set_layout_count: 1,
                p_set_layouts: &set_layout,
                push_constant_range_count: 1,
                p_push_constant_ranges: &range,
            };
            // SAFETY: valid device and create info.
            let r = unsafe { (dev.fns.create_pipeline_layout)(dev.handle, &info, ptr::null(), &mut p.layout) };
            if r != VK_SUCCESS {
                return Err(GpuError::vk("vkCreatePipelineLayout", r));
            }
            let seeded = match cache_blob {
                None => None,
                Some(blob) => match check_cache_header(blob, id) {
                    Err(why) => {
                        p.cache_load = PipelineCacheLoad::Rejected(why);
                        None
                    }
                    Ok(()) => match create_cache(dev, blob) {
                        Ok(cache) => {
                            p.cache_load = PipelineCacheLoad::Loaded { bytes: blob.len() };
                            Some(cache)
                        }
                        Err(r) => {
                            p.cache_load = PipelineCacheLoad::Rejected(CacheRejection::Driver { vk_result: r });
                            None
                        }
                    },
                },
            };
            p.cache = match seeded {
                Some(cache) => cache,
                None => create_cache(dev, &[]).map_err(|r| GpuError::vk("vkCreatePipelineCache", r))?,
            };
            Ok(())
        })();
        match result {
            Ok(()) => Ok(p),
            Err(e) => {
                p.destroy(dev);
                Err(e)
            }
        }
    }

    pub fn prebuild(&mut self, dev: &Device, color_format: VkFormat) -> Result<(), GpuError> {
        self.prebuild_scene(dev, color_format)?;
        for features in 0..COMPOSITE_LUMA {
            self.get(dev, PipelineKey::Composite { format: color_format, features })?;
            self.get(dev, PipelineKey::Composite { format: LDR_FORMAT, features: features | COMPOSITE_LUMA })?;
        }
        for luma_alpha in [false, true] {
            self.get(dev, PipelineKey::Fxaa { format: color_format, luma_alpha })?;
        }
        self.get(dev, PipelineKey::FlashState)?;
        self.get(dev, PipelineKey::FlashCells)?;
        for depth in [false, true] {
            self.get(dev, PipelineKey::Overlay { format: color_format, depth })?;
        }
        Ok(())
    }

    fn prebuild_scene(&mut self, dev: &Device, color_format: VkFormat) -> Result<(), GpuError> {
        let built = self.variants;
        for key in scene_keys(color_format, |s, t| built.has(s, t), built) {
            self.get(dev, key)?;
        }
        let ssao: &[bool] = if color_format == HDR_FORMAT { &[false, true] } else { &[false] };
        for fog in [false, true] {
            self.get(dev, PipelineKey::Sky { format: color_format, fog })?;
            for &ssao in ssao {
                self.get(dev, PipelineKey::Shape { format: color_format, fog, ssao })?;
            }
        }
        for cutout in [false, true] {
            for features in FEATURE_SETS {
                for &ssao in ssao {
                    let features = features | if ssao { FEAT_SSAO } else { 0 };
                    self.get(dev, PipelineKey::Sprite { format: color_format, cutout, features })?;
                    if !cutout {
                        self.get(dev, PipelineKey::Sprite { format: color_format, cutout, features: features | FEAT_GLYPH })?;
                    }
                }
            }
        }
        for features in feature_sets(Variants { gi: built.any_gi(), gi_pixel: false, ..built }) {
            for &ssao in ssao {
                let features = features | if ssao { FEAT_SSAO } else { 0 };
                self.get(dev, particle_key(color_format, features))?;
                for multiply in [false, true] {
                    self.get(dev, decal_key(color_format, features, multiply))?;
                }
            }
        }
        Ok(())
    }

    pub fn prebuild_common(&mut self, dev: &Device) -> Result<(), GpuError> {
        let built = self.variants;
        for (skinned, masked) in OPAQUE_VARIANTS.into_iter().filter(|(s, m)| built.has(*s, *m)) {
            self.get(dev, PipelineKey::Shadow { skinned, masked })?;
        }
        self.get(dev, PipelineKey::ShadowSway)?;
        self.get(dev, PipelineKey::SpriteShadow)?;
        self.prebuild_scene(dev, HDR_FORMAT)?;
        self.get(dev, PipelineKey::BloomDown)?;
        self.get(dev, PipelineKey::BloomUp)?;
        self.get(dev, PipelineKey::Ssao)?;
        self.get(dev, PipelineKey::SsaoBlur)?;
        self.ids_counting = dev.fragment_atomics;
        for key in id_keys(|s, t| built.has(s, t), self.ids_counting) {
            self.get(dev, key)?;
        }
        Ok(())
    }

    #[allow(clippy::too_many_arguments)]
    pub fn frame(
        &mut self,
        dev: &Device,
        final_format: VkFormat,
        features: u32,
        mode: PostMode,
        sky: bool,
        overlay: bool,
        effects: (bool, bool),
        flash: bool,
    ) -> Result<FramePipelines, GpuError> {
        let custom_post_pipe = self
            .active_custom_post
            .as_ref()
            .and_then(|n| self.custom_shaders.get(n))
            .and_then(|e| match &e.pipelines {
                CustomPipelines::Post { formats, .. } => formats.get(&final_format).copied(),
                CustomPipelines::Surface { .. } => None,
            })
            .unwrap_or(VK_NULL_HANDLE);
        let custom_post_on = custom_post_pipe != VK_NULL_HANDLE;
        let (sf, cf, ff) = neutral_pass_formats(pixel_format_of(final_format), mode, custom_post_on);
        let (scene_format, composite_format, fxaa_format) = (vk_format_of(sf), vk_format_of(cf), vk_format_of(ff));
        let layout = self.layout;
        let built = self.variants;
        let form_frame = features & FEAT_FORM != 0;
        let form_aov = features & FEAT_FORM_AOV != 0;
        let features = features & !FEAT_FORM_AOV;
        let mut custom_opaque = [None; 4];
        let mut custom_blended_map = [None; 4];
        if !form_frame {
            if let Some(CustomShaderEntry { pipelines: CustomPipelines::Surface { variants, .. }, .. }) =
                self.active_custom_surface.as_ref().and_then(|n| self.custom_shaders.get(n))
            {
                for (a, b) in OPAQUE_VARIANTS {
                    let idx = a as usize | (b as usize) << 1;
                    custom_opaque[idx] = variants
                        .get(&CustomSurfaceKey {
                            format: scene_format,
                            blended: false,
                            features,
                            skinned: a,
                            textured: b,
                        })
                        .copied();
                    custom_blended_map[idx] = variants
                        .get(&CustomSurfaceKey {
                            format: scene_format,
                            blended: true,
                            features,
                            skinned: a,
                            textured: b,
                        })
                        .copied();
                }
            }
        }
        let looked: Vec<(PipelineKey, VkPipeline)> =
            if form_frame { self.by_key.iter().filter(|(k, _)| k.of_form()).copied().collect() } else { Vec::new() };
        let mut get = |want: bool, key: PipelineKey| {
            if !want {
                Ok(VK_NULL_HANDLE)
            } else if form_frame && key.of_form() {
                Ok(looked.iter().find(|(k, _)| *k == key).map_or(VK_NULL_HANDLE, |(_, p)| *p))
            } else {
                self.get(dev, key)
            }
        };
        let shadows = features & FEAT_SHADOWS != 0;
        let formed = features & FEAT_FORM == 0 || built.form;
        let mut opaque = [VK_NULL_HANDLE; 4];
        let mut hair = [VK_NULL_HANDLE; 4];
        let mut hair_blended = [VK_NULL_HANDLE; 2];
        let mut shadow = [VK_NULL_HANDLE; 5];
        shadow[4] = get(shadows, PipelineKey::ShadowSway)?;
        for (a, b) in OPAQUE_VARIANTS {
            let have = built.has(a, b) && formed;
            let key = PipelineKey::Mesh { format: scene_format, blended: false, features, skinned: a, textured: b };
            let idx = a as usize | (b as usize) << 1;
            let mut pipe = get(have, key)?;
            let form_pipe = pipe;
            if have {
                if let Some(cp) = custom_opaque[idx] {
                    pipe = cp;
                }
            }
            opaque[idx] = pipe;
            hair[idx] = if form_frame && !form_aov {
                form_pipe
            } else {
                get(
                    have,
                    PipelineKey::Hair { format: scene_format, blended: false, features: features & !FEAT_FORM, skinned: a, textured: b },
                )?
            };
            if b {
                hair_blended[a as usize] = get(
                    have && (!form_frame || form_aov),
                    PipelineKey::Hair { format: scene_format, blended: true, features: features & !FEAT_FORM, skinned: a, textured: true },
                )?;
            }
            shadow[idx] = get(have && shadows, PipelineKey::Shadow { skinned: a, masked: b })?;
        }
        let mut blended = [VK_NULL_HANDLE; 2];
        for (skinned, _) in BLENDED_VARIANTS {
            let have = built.has(skinned, false) && formed;
            let key = PipelineKey::Mesh { format: scene_format, blended: true, features, skinned, textured: false };
            let mut pipe = get(have, key)?;
            if have {
                if let Some(cp) = custom_blended_map[skinned as usize] {
                    pipe = cp;
                }
            }
            blended[skinned as usize] = pipe;
        }
        let mut custom_blended = [VK_NULL_HANDLE; 4];
        for (a, b) in OPAQUE_VARIANTS {
            let idx = a as usize | (b as usize) << 1;
            if built.has(a, b) && formed {
                if let Some(cp) = custom_blended_map[idx] {
                    custom_blended[idx] = cp;
                }
            }
        }
        Ok(FramePipelines {
            layout,
            opaque,
            hair,
            hair_blended,
            blended,
            shadow,
            sky: get(sky, PipelineKey::Sky { format: scene_format, fog: features & FEAT_FOG != 0 })?,
            bloom_down: get(mode.bloom(), PipelineKey::BloomDown)?,
            bloom_up: get(mode.bloom(), PipelineKey::BloomUp)?,
            composite: get(mode.hdr(), PipelineKey::Composite { format: composite_format, features: composite_features(mode) })?,
            fxaa: get(mode.fxaa, PipelineKey::Fxaa { format: fxaa_format, luma_alpha: mode.hdr() })?,
            flash_state: get(flash, PipelineKey::FlashState)?,
            flash_cells: get(flash, PipelineKey::FlashCells)?,
            overlay: get(overlay, PipelineKey::Overlay { format: final_format, depth: mode.direct() && !custom_post_on })?,
            sprite_cutout: get(true, PipelineKey::Sprite { format: scene_format, cutout: true, features: features & !(FEAT_GI | FEAT_GI_PIXEL | FEAT_FORM) })?,
            sprite_blended: get(true, PipelineKey::Sprite { format: scene_format, cutout: false, features: features & !(FEAT_GI | FEAT_GI_PIXEL | FEAT_FORM) })?,
            glyph: get(true, PipelineKey::Sprite { format: scene_format, cutout: false, features: (features & !(FEAT_GI | FEAT_GI_PIXEL | FEAT_FORM)) | FEAT_GLYPH })?,
            shape: get(true, PipelineKey::Shape { format: scene_format, fog: features & FEAT_FOG != 0, ssao: features & FEAT_SSAO != 0 })?,
            sprite_shadow: get(features & FEAT_SHADOWS != 0, PipelineKey::SpriteShadow)?,
            ssao: get(features & FEAT_SSAO != 0, PipelineKey::Ssao)?,
            ssao_blur: get(features & FEAT_SSAO != 0, PipelineKey::SsaoBlur)?,
            particle: get(effects.0, particle_key(scene_format, features))?,
            decal_lit: get(effects.1, decal_key(scene_format, features, false))?,
            decal_multiply: get(effects.1, decal_key(scene_format, features, true))?,
            overlay_flat: get(
                overlay && mode.direct() && !custom_post_on && (effects.0 || effects.1 || built.terrain),
                PipelineKey::Overlay { format: final_format, depth: false },
            )?,
            terrain: get(built.terrain && formed, PipelineKey::Terrain { format: scene_format, features })?,
            terrain_shadow: get(built.terrain && shadows, PipelineKey::TerrainShadow)?,
            water: get(built.terrain, PipelineKey::Water { format: scene_format, features: features & !FEAT_FORM })?,
            custom_post: custom_post_pipe,
            custom_blended,
        })
    }

    pub fn built(&self, key: PipelineKey) -> Option<VkPipeline> {
        self.by_key.iter().find(|(k, _)| *k == key).map(|&(_, p)| p)
    }

    pub fn get(&mut self, dev: &Device, key: PipelineKey) -> Result<VkPipeline, GpuError> {
        if let Some(&(_, p)) = self.by_key.iter().find(|(k, _)| *k == key) {
            return Ok(p);
        }
        let start = Instant::now();
        let p = self.create(dev, key)?;
        self.create_ms += start.elapsed().as_secs_f64() * 1e3;
        self.created += 1;
        self.by_key.push((key, p));
        Ok(p)
    }

    pub fn mark_warm(&mut self) {
        self.warm_at = Some(self.created);
    }

    pub fn stats(&self) -> PipelineStats {
        PipelineStats {
            created: self.created,
            created_after_warm: self.warm_at.map_or(0, |w| self.created - w),
            warm: self.warm_at.is_some(),
            create_ms: self.create_ms,
            cache: self.cache_load,
            created_background: self.background.created,
            background_ms: self.background.ms,
            background_pending: self.background.pending.is_some(),
            background_failed: self.background.failed,
        }
    }

    fn variant_keys(&self, want: Variants, formats: &[VkFormat]) -> Vec<PipelineKey> {
        let new = |s: bool, t: bool| want.has(s, t);
        let mut keys: Vec<PipelineKey> = formats.iter().flat_map(|&f| scene_keys(f, new, want)).collect();
        if want.any_gi() {
            for &format in formats {
                let ssao: &[bool] = if format == HDR_FORMAT { &[false, true] } else { &[false] };
                for features in feature_sets(Variants { gi: true, ..Variants::default() }).filter(|f| f & FEAT_GI != 0) {
                    for &ssao in ssao {
                        let features = features | if ssao { FEAT_SSAO } else { 0 };
                        keys.push(particle_key(format, features));
                        keys.push(decal_key(format, features, false));
                    }
                }
            }
        }
        for (skinned, masked) in OPAQUE_VARIANTS.into_iter().filter(|(s, m)| new(*s, *m)) {
            keys.push(PipelineKey::Shadow { skinned, masked });
        }
        keys.extend(id_keys(new, self.ids_counting));
        if want.terrain {
            keys.extend(terrain_keys(formats, self.ids_counting, want));
        }
        if want.form {
            for &format in formats.iter().filter(|&&f| f == LDR_FORMAT || f == HDR_FORMAT) {
                let ssao_bits: &[u32] = if format == HDR_FORMAT { &[0, FEAT_SSAO] } else { &[0] };
                for &ssao in ssao_bits {
                    for base in [FEAT_FORM, FEAT_FORM | FEAT_SHADOWS] {
                        let features = base | ssao;
                        for blended in [false, true] {
                            let variants: &[(bool, bool)] = if blended { &BLENDED_VARIANTS } else { &OPAQUE_VARIANTS };
                            for &(skinned, textured) in variants.iter().filter(|(s, t)| new(*s, *t)) {
                                keys.push(PipelineKey::Mesh { format, blended, features, skinned, textured });
                            }
                        }
                        if want.terrain {
                            keys.push(PipelineKey::Terrain { format, features });
                        }
                    }
                }
            }
        }
        keys.retain(|k| !self.by_key.iter().any(|(b, _)| b == k));
        keys
    }

    pub fn build_variants(&mut self, dev: &Device, want: Variants, formats: &[VkFormat]) -> Result<(), GpuError> {
        self.poll_background(true);
        let want = want.or(self.variants);
        for key in self.variant_keys(want, formats) {
            self.get(dev, key)?;
        }
        self.variants = want;
        if self.background.failure.as_ref().is_some_and(|f| {
            (!f.skinned || want.skinned)
                && (!f.textured || want.textured)
                && (!f.terrain || want.terrain)
                && (!f.gi || want.gi)
                && (!f.gi_pixel || want.gi_pixel)
                && (!f.form || want.form)
        }) {
            self.background.failure = None;
        }
        Ok(())
    }

    pub fn request_variants(&mut self, dev: &Device, want: Variants, formats: &[VkFormat]) {
        let mut want = want.or(self.variants);
        if want == self.variants {
            return;
        }
        if let Some(p) = &self.background.pending {
            let q = &mut self.background.queued;
            q.skinned |= want.skinned && !p.want.skinned;
            q.textured |= want.textured && !p.want.textured;
            q.gi |= want.gi && !p.want.gi;
            q.gi_pixel |= want.gi_pixel && !p.want.gi_pixel;
            q.terrain |= want.terrain && !p.want.terrain;
            q.form |= want.form && !p.want.form;
            return;
        }
        if let Some(f) = self.background.failure.take() {
            want.skinned |= f.skinned;
            want.textured |= f.textured;
            want.gi |= f.gi;
            want.gi_pixel |= f.gi_pixel;
            want.terrain |= f.terrain;
            want.form |= f.form;
        }
        let keys = self.variant_keys(want, formats);
        if keys.is_empty() {
            self.variants = want;
            return;
        }
        let ctx = self.ctx(dev);
        let started = Instant::now();
        let results: BuildResults = Default::default();
        let out = std::sync::Arc::clone(&results);
        let fault = self.background.inject.take();
        let spawned = std::thread::Builder::new().name("specula-pipelines".into()).spawn(move || {
            let mut form_failed = false;
            for (n, k) in keys.into_iter().enumerate() {
                let r = match fault {
                    Some(BackgroundFault::Error) if n == 0 => {
                        Err(GpuError::vk(&format!("vkCreateGraphicsPipelines ({k:?})"), VK_ERROR_OUT_OF_DEVICE_MEMORY))
                    }
                    Some(BackgroundFault::Panic) if n == 1 => panic!("injected background pipeline build panic"),
                    Some(BackgroundFault::FormError) if !form_failed && k.of_form() => {
                        form_failed = true;
                        Err(GpuError::vk(&format!("vkCreateGraphicsPipelines ({k:?})"), VK_ERROR_OUT_OF_DEVICE_MEMORY))
                    }
                    _ => Pipelines::create_with(&ctx, k),
                };
                out.lock().unwrap_or_else(|e| e.into_inner()).push((k, r));
            }
        });
        match spawned {
            Ok(job) => self.background.pending = Some(BackgroundBuild { want, formats: formats.to_vec(), results, job, started }),
            Err(_) => {
                if self.build_variants(dev, want, formats).is_err() {
                    self.background.failed += 1;
                }
            }
        }
    }

    pub fn poll_background(&mut self, wait: bool) -> bool {
        let Some(p) = self.background.pending.take() else { return false };
        if !wait && !p.job.is_finished() {
            self.background.pending = Some(p);
            return false;
        }
        let panicked = p.job.join().is_err();
        let results = std::mem::take(&mut *p.results.lock().unwrap_or_else(|e| e.into_inner()));
        let new = Variants {
            skinned: p.want.skinned && !self.variants.skinned,
            textured: p.want.textured && !self.variants.textured,
            gi: p.want.gi && !self.variants.gi,
            gi_pixel: p.want.gi_pixel && !self.variants.gi_pixel,
            terrain: p.want.terrain && !self.variants.terrain,
            form: p.want.form && !self.variants.form,
        };
        let mut lost = if panicked { new } else { Variants::default() };
        lost.form |= panicked && p.want.form;
        let mut failure = panicked.then(|| {
            (String::from("worker thread panicked"), GpuError::new("background pipeline build: the worker thread panicked"))
        });
        for (key, r) in results {
            match r {
                Ok(pipeline) => {
                    self.by_key.push((key, pipeline));
                    self.background.created += 1;
                }
                Err(e) => {
                    self.background.failed += 1;
                    let form = key.of_form();
                    lost.form |= form && p.want.form;
                    lost.form |= new.form
                        && (form
                            || !matches!(
                                key,
                                PipelineKey::Mesh { .. }
                                    | PipelineKey::Hair { .. }
                                    | PipelineKey::Shadow { .. }
                                    | PipelineKey::Ids { .. }
                                    | PipelineKey::Particle { .. }
                                    | PipelineKey::Decal { .. }
                                    | PipelineKey::Terrain { .. }
                                    | PipelineKey::TerrainShadow
                                    | PipelineKey::IdsTerrain { .. }
                                    | PipelineKey::Water { .. }
                            ));
                    let (skinned, textured, gi, gi_pixel, terrain) = match key {
                        _ if form => (false, false, false, false, false),
                        PipelineKey::Mesh { skinned, textured, features, .. }
                        | PipelineKey::Hair { skinned, textured, features, .. } => (
                            skinned,
                            textured,
                            features & FEAT_GI != 0 && features & FEAT_GI_PIXEL == 0,
                            features & FEAT_GI_PIXEL != 0,
                            false,
                        ),
                        PipelineKey::Shadow { skinned, masked } => (skinned, masked, false, false, false),
                        PipelineKey::Ids { skinned, textured, .. } => (skinned, textured, false, false, false),
                        PipelineKey::Particle { features, .. } | PipelineKey::Decal { features, .. } if features & FEAT_GI != 0 => {
                            (false, false, true, true, false)
                        }
                        PipelineKey::Terrain { .. }
                        | PipelineKey::TerrainShadow
                        | PipelineKey::IdsTerrain { .. }
                        | PipelineKey::Water { .. } => (false, false, false, false, true),
                        _ => (new.skinned, new.textured, new.gi, new.gi_pixel, new.terrain),
                    };
                    lost.skinned |= skinned && new.skinned;
                    lost.textured |= textured && new.textured;
                    lost.gi |= gi && new.gi;
                    lost.gi_pixel |= gi_pixel && new.gi_pixel;
                    lost.terrain |= terrain && new.terrain;
                    failure.get_or_insert((format!("{key:?}"), e));
                }
            }
        }
        if panicked {
            self.background.failed += 1;
        }
        self.background.ms += p.started.elapsed().as_secs_f64() * 1e3;
        let ok = failure.is_none();
        self.variants = Variants {
            skinned: p.want.skinned && !lost.skinned,
            textured: p.want.textured && !lost.textured,
            gi: p.want.gi && !lost.gi,
            gi_pixel: p.want.gi_pixel && !lost.gi_pixel,
            terrain: p.want.terrain && !lost.terrain,
            form: p.want.form && !lost.form,
        };
        if let Some((pipeline, error)) = failure {
            self.background.failure = Some(VariantFailure {
                skinned: lost.skinned,
                textured: lost.textured,
                gi: lost.gi,
                gi_pixel: lost.gi_pixel,
                terrain: lost.terrain,
                form: lost.form,
                pipeline,
                error,
            });
        }
        let queued = std::mem::take(&mut self.background.queued);
        if queued != Variants::default() {
            self.background.requeue = Some((queued, p.formats));
        }
        ok
    }

    pub fn take_requeue(&mut self) -> Option<(Variants, Vec<VkFormat>)> {
        self.background.requeue.take()
    }

    pub fn building(&self) -> bool {
        self.background.pending.is_some()
    }

    pub fn gi_asked(&self, per_pixel: bool) -> bool {
        let has = |v: Variants| if per_pixel { v.gi_pixel } else { v.gi };
        has(self.variants)
            || self.background.pending.as_ref().is_some_and(|p| has(p.want))
            || has(self.background.queued)
            || self.background.failure.as_ref().is_some_and(|f| if per_pixel { f.gi_pixel } else { f.gi })
    }

    pub fn ready(&self) -> PipelineVariants {
        PipelineVariants {
            skinned: self.variants.skinned,
            textured: self.variants.textured,
            gi: self.variants.gi,
            gi_pixel: self.variants.gi_pixel,
            terrain: self.variants.terrain,
            form: self.variants.form,
            failed: self.background.failure.clone(),
        }
    }

    pub fn inject_background_fault(&mut self, fault: BackgroundFault) {
        self.background.inject = Some(fault);
    }

    pub fn cache_data(&self, dev: &Device) -> Result<Vec<u8>, GpuError> {
        loop {
            let mut size = 0usize;
            // SAFETY: valid device and cache; size query with a null buffer.
            let r = unsafe { (dev.fns.get_pipeline_cache_data)(dev.handle, self.cache, &mut size, ptr::null_mut()) };
            if r != VK_SUCCESS {
                return Err(GpuError::vk("vkGetPipelineCacheData", r));
            }
            let mut data = vec![0u8; size];
            // SAFETY: `data` holds `size` bytes.
            let r = unsafe {
                (dev.fns.get_pipeline_cache_data)(dev.handle, self.cache, &mut size, data.as_mut_ptr() as *mut c_void)
            };
            match r {
                VK_SUCCESS => {
                    data.truncate(size);
                    return Ok(data);
                }
                VK_INCOMPLETE => continue,
                _ => return Err(GpuError::vk("vkGetPipelineCacheData", r)),
            }
        }
    }

    fn create(&self, dev: &Device, key: PipelineKey) -> Result<VkPipeline, GpuError> {
        Pipelines::create_with(&self.ctx(dev), key)
    }

    fn ctx(&self, dev: &Device) -> CreateCtx {
        CreateCtx {
            device: dev.handle,
            create: dev.fns.create_graphics_pipelines,
            modules: self.modules.clone(),
            layout: self.layout,
            cache: self.cache,
        }
    }

    fn create_with(ctx: &CreateCtx, key: PipelineKey) -> Result<VkPipeline, GpuError> {
        let d = key.desc();
        let vert_mod = ctx.modules[d.vert as usize];
        let frag_mod = d.frag.map(|f| ctx.modules[f as usize]);
        create_pipeline_with_modules(
            ctx.device,
            ctx.create,
            ctx.layout,
            ctx.cache,
            vert_mod,
            frag_mod,
            &d,
            &format!("{key:?}"),
        )
    }

    pub fn builtin_shader_overrides(&self) -> BTreeMap<String, usize> {
        self.builtin_overrides.clone()
    }

    fn resolve_builtin_index(name: &str) -> Result<usize, GpuError> {
        SHADERS
            .iter()
            .position(|&(n, _)| n == name)
            .ok_or_else(|| GpuError::new(format!("unknown built-in shader: {name}")))
    }

    fn settle_background_for_swap(&mut self, dev: &Device, formats: &[VkFormat]) {
        loop {
            self.poll_background(true);
            if let Some((want, req_formats)) = self.take_requeue() {
                let target_formats = if req_formats.is_empty() { formats } else { &req_formats };
                self.request_variants(dev, want, target_formats);
            } else if !self.building() {
                break;
            }
        }
    }

    fn destroy_custom_rebuild(dev: &Device, rebuilt: Vec<(String, CustomShaderRebuild)>) {
        // SAFETY: newly created pipelines were never submitted.
        unsafe {
            for (_, item) in rebuilt {
                match item {
                    CustomShaderRebuild::Surface(list) => {
                        for (_, p) in list {
                            (dev.fns.destroy_pipeline)(dev.handle, p, ptr::null());
                        }
                    }
                    CustomShaderRebuild::Post(list) => {
                        for (_, p) in list {
                            (dev.fns.destroy_pipeline)(dev.handle, p, ptr::null());
                        }
                    }
                }
            }
        }
    }

    fn swap_builtin_module(
        &mut self,
        dev: &Device,
        formats: &[VkFormat],
        idx: usize,
        spv: &[u8],
        label: &str,
    ) -> Result<(), GpuError> {
        self.settle_background_for_swap(dev, formats);
        dev.wait_idle();
        let new_module = create_shader(dev, spv, label)?;
        let mut rebuilt: Vec<(usize, VkPipeline)> = Vec::new();
        for (i, (key, _)) in self.by_key.iter().enumerate() {
            let d = key.desc();
            if d.vert as usize != idx && d.frag.is_none_or(|f| f as usize != idx) {
                continue;
            }
            let vert_mod = if d.vert as usize == idx { new_module } else { self.modules[d.vert as usize] };
            let frag_mod = d.frag.map(|f| if f as usize == idx { new_module } else { self.modules[f as usize] });
            match create_pipeline_with_modules(
                dev.handle,
                dev.fns.create_graphics_pipelines,
                self.layout,
                self.cache,
                vert_mod,
                frag_mod,
                &d,
                &format!("reload({label}): {key:?}"),
            ) {
                Ok(p) => rebuilt.push((i, p)),
                Err(e) => {
                    // SAFETY: all newly built pipelines and `new_module` were never submitted.
                    unsafe {
                        for (_, p) in rebuilt {
                            (dev.fns.destroy_pipeline)(dev.handle, p, ptr::null());
                        }
                        (dev.fns.destroy_shader_module)(dev.handle, new_module, ptr::null());
                    }
                    return Err(e);
                }
            }
        }

        let mut rebuilt_custom: Vec<(String, CustomShaderRebuild)> = Vec::new();
        let custom_err: Option<GpuError> = 'custom: {
            for (cname, entry) in &self.custom_shaders {
                match &entry.pipelines {
                    CustomPipelines::Surface { untextured_module, textured_module, variants } => {
                        let mut list = Vec::new();
                        for &k in variants.keys() {
                            let d = PipelineKey::Mesh {
                                format: k.format,
                                blended: k.blended,
                                features: k.features,
                                skinned: k.skinned,
                                textured: k.textured,
                            }
                            .desc();
                            if d.vert as usize != idx {
                                continue;
                            }
                            let Some(frag_mod) = (if k.textured {
                                textured_module.or(*untextured_module)
                            } else {
                                *untextured_module
                            }) else {
                                continue;
                            };
                            match create_pipeline_with_modules(
                                dev.handle,
                                dev.fns.create_graphics_pipelines,
                                self.layout,
                                self.cache,
                                new_module,
                                Some(frag_mod),
                                &d,
                                &format!("reload_custom_surface({label}, {cname}, {k:?})"),
                            ) {
                                Ok(p) => list.push((k, p)),
                                Err(e) => {
                                    // SAFETY: partial pipelines never submitted.
                                    unsafe {
                                        for (_, p) in list {
                                            (dev.fns.destroy_pipeline)(dev.handle, p, ptr::null());
                                        }
                                    }
                                    break 'custom Some(e);
                                }
                            }
                        }
                        if !list.is_empty() {
                            rebuilt_custom.push((cname.clone(), CustomShaderRebuild::Surface(list)));
                        }
                    }
                    CustomPipelines::Post { module, formats } => {
                        if Shader::FullscreenVert as usize != idx {
                            continue;
                        }
                        let d_base = fullscreen(Shader::FxaaFrag, LDR_FORMAT, Blend::Off);
                        let mut list = Vec::new();
                        for &fmt in formats.keys() {
                            let d = PipelineDesc { color: Some(fmt), ..d_base };
                            match create_pipeline_with_modules(
                                dev.handle,
                                dev.fns.create_graphics_pipelines,
                                self.layout,
                                self.cache,
                                new_module,
                                Some(*module),
                                &d,
                                &format!("reload_custom_post({label}, {cname}, {fmt})"),
                            ) {
                                Ok(p) => list.push((fmt, p)),
                                Err(e) => {
                                    // SAFETY: partial pipelines never submitted.
                                    unsafe {
                                        for (_, p) in list {
                                            (dev.fns.destroy_pipeline)(dev.handle, p, ptr::null());
                                        }
                                    }
                                    break 'custom Some(e);
                                }
                            }
                        }
                        if !list.is_empty() {
                            rebuilt_custom.push((cname.clone(), CustomShaderRebuild::Post(list)));
                        }
                    }
                }
            }
            None
        };
        if let Some(e) = custom_err {
            Self::destroy_custom_rebuild(dev, rebuilt_custom);
            // SAFETY: all newly built pipelines and `new_module` were never submitted.
            unsafe {
                for (_, p) in rebuilt {
                    (dev.fns.destroy_pipeline)(dev.handle, p, ptr::null());
                }
                (dev.fns.destroy_shader_module)(dev.handle, new_module, ptr::null());
            }
            return Err(e);
        }

        let old_module = std::mem::replace(&mut self.modules[idx], new_module);
        // SAFETY: `wait_idle` finished; every old pipeline and `old_module` is no longer used.
        unsafe {
            for (i, new_p) in rebuilt {
                let old_p = std::mem::replace(&mut self.by_key[i].1, new_p);
                (dev.fns.destroy_pipeline)(dev.handle, old_p, ptr::null());
            }
            for (cname, item) in rebuilt_custom {
                let Some(entry) = self.custom_shaders.get_mut(&cname) else { continue };
                match (&mut entry.pipelines, item) {
                    (CustomPipelines::Surface { variants, .. }, CustomShaderRebuild::Surface(list)) => {
                        for (k, new_p) in list {
                            if let Some(old_p) = variants.insert(k, new_p) {
                                (dev.fns.destroy_pipeline)(dev.handle, old_p, ptr::null());
                            }
                        }
                    }
                    (CustomPipelines::Post { formats, .. }, CustomShaderRebuild::Post(list)) => {
                        for (fmt, new_p) in list {
                            if let Some(old_p) = formats.insert(fmt, new_p) {
                                (dev.fns.destroy_pipeline)(dev.handle, old_p, ptr::null());
                            }
                        }
                    }
                    _ => {}
                }
            }
            (dev.fns.destroy_shader_module)(dev.handle, old_module, ptr::null());
        }
        Ok(())
    }

    pub fn reload_builtin_shader(
        &mut self,
        dev: &Device,
        formats: &[VkFormat],
        name: &str,
        spv: &[u8],
    ) -> Result<(), GpuError> {
        let idx = Self::resolve_builtin_index(name)?;
        validate_builtin_shader_spv(name, spv)?;
        self.swap_builtin_module(dev, formats, idx, spv, name)?;
        self.builtin_overrides.insert(name.to_string(), spv.len());
        Ok(())
    }

    pub fn reset_builtin_shader(&mut self, dev: &Device, formats: &[VkFormat], name: &str) -> Result<(), GpuError> {
        let idx = Self::resolve_builtin_index(name)?;
        self.swap_builtin_module(dev, formats, idx, SHADERS[idx].1, name)?;
        self.builtin_overrides.remove(name);
        Ok(())
    }

    fn destroy_custom_entry(dev: &Device, entry: CustomShaderEntry) {
        // SAFETY: caller ensured the device is idle; handles belong to `dev` and are destroyed once.
        unsafe {
            match entry.pipelines {
                CustomPipelines::Surface { untextured_module, textured_module, variants } => {
                    for (_, p) in variants {
                        (dev.fns.destroy_pipeline)(dev.handle, p, ptr::null());
                    }
                    if let Some(m) = untextured_module {
                        (dev.fns.destroy_shader_module)(dev.handle, m, ptr::null());
                    }
                    if let Some(m) = textured_module {
                        (dev.fns.destroy_shader_module)(dev.handle, m, ptr::null());
                    }
                }
                CustomPipelines::Post { module, formats } => {
                    for (_, p) in formats {
                        (dev.fns.destroy_pipeline)(dev.handle, p, ptr::null());
                    }
                    (dev.fns.destroy_shader_module)(dev.handle, module, ptr::null());
                }
            }
        }
    }

    #[allow(clippy::too_many_arguments)]
    fn build_surface_variants_for_formats(
        &self,
        dev: &Device,
        formats: &[VkFormat],
        name: &str,
        untextured_mod: Option<VkShaderModule>,
        textured_mod: Option<VkShaderModule>,
        skip: Option<&BTreeMap<CustomSurfaceKey, VkPipeline>>,
    ) -> Result<BTreeMap<CustomSurfaceKey, VkPipeline>, GpuError> {
        let mut built = BTreeMap::new();
        let mut err = None;
        let all_features: Vec<u32> = feature_sets(Variants { gi: true, gi_pixel: true, ..self.variants }).collect();
        'outer: for &format in formats {
            let ssao_bits: &[u32] = if format == HDR_FORMAT { &[0, FEAT_SSAO] } else { &[0] };
            for blended in [false, true] {
                let stream_variants: &[(bool, bool)] = if blended { &BLENDED_VARIANTS } else { &OPAQUE_VARIANTS };
                for &base_feat in &all_features {
                    for &ssao in ssao_bits {
                        let features = base_feat | ssao;
                        for &(skinned, textured) in stream_variants {
                            let key = CustomSurfaceKey { format, blended, features, skinned, textured };
                            if built.contains_key(&key) || skip.is_some_and(|m| m.contains_key(&key)) {
                                continue;
                            }
                            let Some(frag_mod) = (if textured {
                                textured_mod.or(untextured_mod)
                            } else {
                                untextured_mod
                            }) else {
                                continue;
                            };
                            let d = PipelineKey::Mesh { format, blended, features, skinned, textured }.desc();
                            let vert_mod = self.modules[d.vert as usize];
                            match create_pipeline_with_modules(
                                dev.handle,
                                dev.fns.create_graphics_pipelines,
                                self.layout,
                                self.cache,
                                vert_mod,
                                Some(frag_mod),
                                &d,
                                &format!("custom_surface({name}, {format}, {blended}, {features}, {skinned}, {textured})"),
                            ) {
                                Ok(p) => {
                                    built.insert(key, p);
                                }
                                Err(e) => {
                                    err = Some(e);
                                    break 'outer;
                                }
                            }
                        }
                    }
                }
            }
        }
        if let Some(e) = err {
            // SAFETY: newly created pipelines were never submitted.
            unsafe {
                for (_, p) in built {
                    (dev.fns.destroy_pipeline)(dev.handle, p, ptr::null());
                }
            }
            return Err(e);
        }
        Ok(built)
    }

    fn build_post_formats(
        &self,
        dev: &Device,
        formats: &[VkFormat],
        name: &str,
        frag_mod: VkShaderModule,
        skip: Option<&BTreeMap<VkFormat, VkPipeline>>,
    ) -> Result<BTreeMap<VkFormat, VkPipeline>, GpuError> {
        let mut built = BTreeMap::new();
        let mut err = None;
        let d_base = fullscreen(Shader::FxaaFrag, LDR_FORMAT, Blend::Off);
        let vert_mod = self.modules[d_base.vert as usize];
        for &format in formats {
            if built.contains_key(&format) || skip.is_some_and(|m| m.contains_key(&format)) {
                continue;
            }
            let d = PipelineDesc { color: Some(format), ..d_base };
            match create_pipeline_with_modules(
                dev.handle,
                dev.fns.create_graphics_pipelines,
                self.layout,
                self.cache,
                vert_mod,
                Some(frag_mod),
                &d,
                &format!("custom_post({name}, {format})"),
            ) {
                Ok(p) => {
                    built.insert(format, p);
                }
                Err(e) => {
                    err = Some(e);
                    break;
                }
            }
        }
        if let Some(e) = err {
            // SAFETY: newly created pipelines were never submitted.
            unsafe {
                for (_, p) in built {
                    (dev.fns.destroy_pipeline)(dev.handle, p, ptr::null());
                }
            }
            return Err(e);
        }
        Ok(built)
    }

    fn install_custom_entry(&mut self, dev: &Device, name: &str, new_entry: CustomShaderEntry) {
        let kind = new_entry.kind;
        if let Some(old_entry) = self.custom_shaders.insert(name.to_string(), new_entry) {
            dev.wait_idle();
            Self::destroy_custom_entry(dev, old_entry);
            if self.active_custom_surface.as_deref() == Some(name) && kind != CustomShaderKind::Surface {
                self.active_custom_surface = None;
            }
            if self.active_custom_post.as_deref() == Some(name) && kind != CustomShaderKind::Post {
                self.active_custom_post = None;
            }
        }
    }

    pub fn register_custom_shader(
        &mut self,
        dev: &Device,
        formats: &[VkFormat],
        name: &str,
        kind: CustomShaderKind,
        spv: &[u8],
        reflection: &Reflection,
    ) -> Result<(), GpuError> {
        let requires_uvs = validate_custom_shader_reflection(kind, name, spv, reflection)?;
        self.settle_background_for_swap(dev, formats);
        dev.wait_idle();
        let new_module = create_shader(dev, spv, name)?;
        let built_pipelines = match kind {
            CustomShaderKind::Surface => {
                let (untextured_module, textured_module) =
                    if requires_uvs { (None, Some(new_module)) } else { (Some(new_module), None) };
                match self.build_surface_variants_for_formats(dev, formats, name, untextured_module, textured_module, None)
                {
                    Ok(variants) => CustomPipelines::Surface { untextured_module, textured_module, variants },
                    Err(e) => {
                        // SAFETY: `new_module` was never submitted.
                        unsafe { (dev.fns.destroy_shader_module)(dev.handle, new_module, ptr::null()) };
                        return Err(e);
                    }
                }
            }
            CustomShaderKind::Post => match self.build_post_formats(dev, formats, name, new_module, None) {
                Ok(post_formats) => CustomPipelines::Post { module: new_module, formats: post_formats },
                Err(e) => {
                    // SAFETY: `new_module` was never submitted.
                    unsafe { (dev.fns.destroy_shader_module)(dev.handle, new_module, ptr::null()) };
                    return Err(e);
                }
            },
        };
        self.install_custom_entry(dev, name, CustomShaderEntry { kind, pipelines: built_pipelines });
        Ok(())
    }

    #[allow(clippy::too_many_arguments)]
    pub fn register_custom_surface(
        &mut self,
        dev: &Device,
        formats: &[VkFormat],
        name: &str,
        untextured_spv: &[u8],
        untextured_refl: &Reflection,
        textured_spv: &[u8],
        textured_refl: &Reflection,
    ) -> Result<(), GpuError> {
        let untextured_needs_uvs =
            validate_custom_shader_reflection(CustomShaderKind::Surface, name, untextured_spv, untextured_refl)?;
        if untextured_needs_uvs {
            return Err(GpuError::new(format!(
                "custom surface '{name}' untextured variant must not require UV/tangent inputs (loc 5/6)"
            )));
        }
        let _ = validate_custom_shader_reflection(CustomShaderKind::Surface, name, textured_spv, textured_refl)?;
        self.settle_background_for_swap(dev, formats);
        dev.wait_idle();
        let untextured_module = create_shader(dev, untextured_spv, &format!("{name}[untextured]"))?;
        let textured_module = match create_shader(dev, textured_spv, &format!("{name}[textured]")) {
            Ok(m) => m,
            Err(e) => {
                // SAFETY: `untextured_module` was never submitted.
                unsafe { (dev.fns.destroy_shader_module)(dev.handle, untextured_module, ptr::null()) };
                return Err(e);
            }
        };
        let variants = match self.build_surface_variants_for_formats(
            dev,
            formats,
            name,
            Some(untextured_module),
            Some(textured_module),
            None,
        ) {
            Ok(v) => v,
            Err(e) => {
                // SAFETY: newly created modules were never submitted.
                unsafe {
                    (dev.fns.destroy_shader_module)(dev.handle, untextured_module, ptr::null());
                    (dev.fns.destroy_shader_module)(dev.handle, textured_module, ptr::null());
                }
                return Err(e);
            }
        };
        self.install_custom_entry(
            dev,
            name,
            CustomShaderEntry {
                kind: CustomShaderKind::Surface,
                pipelines: CustomPipelines::Surface {
                    untextured_module: Some(untextured_module),
                    textured_module: Some(textured_module),
                    variants,
                },
            },
        );
        Ok(())
    }

    pub fn prebuild_custom_for_format(&mut self, dev: &Device, format: VkFormat) -> Result<(), GpuError> {
        let mut pending: Vec<(String, CustomShaderRebuild)> = Vec::new();
        for (name, entry) in &self.custom_shaders {
            match &entry.pipelines {
                CustomPipelines::Surface { untextured_module, textured_module, variants } => {
                    match self.build_surface_variants_for_formats(
                        dev,
                        &[format],
                        name,
                        *untextured_module,
                        *textured_module,
                        Some(variants),
                    ) {
                        Ok(new_vars) if !new_vars.is_empty() => {
                            pending.push((name.clone(), CustomShaderRebuild::Surface(new_vars.into_iter().collect())));
                        }
                        Ok(_) => {}
                        Err(e) => {
                            Self::destroy_custom_rebuild(dev, pending);
                            return Err(e);
                        }
                    }
                }
                CustomPipelines::Post { module, formats } => {
                    match self.build_post_formats(dev, &[format], name, *module, Some(formats)) {
                        Ok(new_fmts) if !new_fmts.is_empty() => {
                            pending.push((name.clone(), CustomShaderRebuild::Post(new_fmts.into_iter().collect())));
                        }
                        Ok(_) => {}
                        Err(e) => {
                            Self::destroy_custom_rebuild(dev, pending);
                            return Err(e);
                        }
                    }
                }
            }
        }
        for (name, item) in pending {
            let Some(entry) = self.custom_shaders.get_mut(&name) else { continue };
            match (&mut entry.pipelines, item) {
                (CustomPipelines::Surface { variants, .. }, CustomShaderRebuild::Surface(list)) => {
                    for (k, p) in list {
                        variants.insert(k, p);
                    }
                }
                (CustomPipelines::Post { formats, .. }, CustomShaderRebuild::Post(list)) => {
                    for (fmt, p) in list {
                        formats.insert(fmt, p);
                    }
                }
                _ => {}
            }
        }
        Ok(())
    }

    pub fn unregister_custom_shader(&mut self, dev: &Device, name: &str) {
        if self.active_custom_surface.as_deref() == Some(name) {
            self.active_custom_surface = None;
        }
        if self.active_custom_post.as_deref() == Some(name) {
            self.active_custom_post = None;
        }
        if let Some(entry) = self.custom_shaders.remove(name) {
            dev.wait_idle();
            Self::destroy_custom_entry(dev, entry);
        }
    }

    pub fn custom_shaders(&self) -> Vec<(String, CustomShaderKind)> {
        self.custom_shaders.iter().map(|(n, e)| (n.clone(), e.kind)).collect()
    }

    pub fn set_active_custom_surface(&mut self, name: Option<&str>) -> Result<(), GpuError> {
        match name {
            None => {
                self.active_custom_surface = None;
                Ok(())
            }
            Some(n) => match self.custom_shaders.get(n) {
                Some(e) if e.kind == CustomShaderKind::Surface => {
                    self.active_custom_surface = Some(n.to_string());
                    Ok(())
                }
                Some(_) => Err(GpuError::new(format!("custom shader '{n}' is not a surface shader"))),
                None => Err(GpuError::new(format!("unknown custom shader '{n}'"))),
            },
        }
    }

    pub fn set_active_custom_post(&mut self, name: Option<&str>) -> Result<(), GpuError> {
        match name {
            None => {
                self.active_custom_post = None;
                Ok(())
            }
            Some(n) => match self.custom_shaders.get(n) {
                Some(e) if e.kind == CustomShaderKind::Post => {
                    self.active_custom_post = Some(n.to_string());
                    Ok(())
                }
                Some(_) => Err(GpuError::new(format!("custom shader '{n}' is not a post shader"))),
                None => Err(GpuError::new(format!("unknown custom shader '{n}'"))),
            },
        }
    }

    pub fn has_active_custom_post(&self) -> bool {
        self.active_custom_post.is_some()
    }

    pub fn destroy(&mut self, dev: &Device) {
        self.poll_background(true);
        // SAFETY: the device is idle; every object is destroyed once.
        unsafe {
            for (_, p) in self.by_key.drain(..) {
                (dev.fns.destroy_pipeline)(dev.handle, p, ptr::null());
            }
            (dev.fns.destroy_pipeline_cache)(dev.handle, self.cache, ptr::null());
            (dev.fns.destroy_pipeline_layout)(dev.handle, self.layout, ptr::null());
            for m in self.modules.drain(..) {
                (dev.fns.destroy_shader_module)(dev.handle, m, ptr::null());
            }
        }
        for (_, entry) in std::mem::take(&mut self.custom_shaders) {
            Self::destroy_custom_entry(dev, entry);
        }
        self.active_custom_surface = None;
        self.active_custom_post = None;
        self.cache = VK_NULL_HANDLE;
        self.layout = VK_NULL_HANDLE;
    }
}

#[allow(clippy::too_many_arguments)]
fn create_pipeline_with_modules(
    device: VkDevice,
    create: unsafe extern "system" fn(
        VkDevice,
        u64,
        u32,
        *const VkGraphicsPipelineCreateInfo,
        *const c_void,
        *mut VkPipeline,
    ) -> VkResult,
    layout: VkPipelineLayout,
    cache: VkPipelineCache,
    vert_mod: VkShaderModule,
    frag_mod: Option<VkShaderModule>,
    d: &PipelineDesc,
    label: &str,
) -> Result<VkPipeline, GpuError> {
    let entry = c"main";
    let spec_entry = VkSpecializationMapEntry { constant_id: 0, offset: 0, size: size_of::<u32>() };
    let spec = VkSpecializationInfo {
        map_entry_count: 1,
        p_map_entries: &spec_entry,
        data_size: size_of::<u32>(),
        p_data: &d.spec as *const u32 as *const c_void,
    };
    let stage = |stage: VkFlags, module: VkShaderModule| VkPipelineShaderStageCreateInfo {
        s_type: ST_PIPELINE_SHADER_STAGE_CREATE_INFO,
        p_next: ptr::null(),
        flags: 0,
        stage,
        module,
        p_name: entry.as_ptr(),
        p_specialization_info: &spec as *const VkSpecializationInfo as *const c_void,
    };
    let mut stages = vec![stage(VK_SHADER_STAGE_VERTEX_BIT, vert_mod)];
    if let Some(frag) = frag_mod {
        stages.push(stage(VK_SHADER_STAGE_FRAGMENT_BIT, frag));
    }
    let binding = |binding: u32, stride: usize| VkVertexInputBindingDescription {
        binding,
        stride: stride as u32,
        input_rate: VK_VERTEX_INPUT_RATE_VERTEX,
    };
    let attribute = |location: u32, binding: u32, format: VkFormat, offset: usize| VkVertexInputAttributeDescription {
        location,
        binding,
        format,
        offset: offset as u32,
    };
    let mut bindings = Vec::new();
    let mut attributes = Vec::new();
    let (skinned, textured, full) = match d.vertex {
        VertexInput::None => (false, false, None),
        VertexInput::Mesh { skinned, textured } => (skinned, textured, Some(true)),
        VertexInput::Position { skinned, .. } => (skinned, false, Some(false)),
        VertexInput::PositionNormal { skinned, .. } => (skinned, false, Some(false)),
    };
    let uv_only = matches!(d.vertex, VertexInput::Position { uv: true, .. } | VertexInput::PositionNormal { uv: true, .. });
    if let Some(full) = full {
        bindings.push(binding(0, size_of::<Vertex>()));
        attributes.push(attribute(0, 0, VK_FORMAT_R32G32B32_SFLOAT, offset_of!(Vertex, position)));
        if full || matches!(d.vertex, VertexInput::PositionNormal { .. }) {
            attributes.push(attribute(1, 0, VK_FORMAT_R32G32B32_SFLOAT, offset_of!(Vertex, normal)));
        }
        if full
            || matches!(
                d.vertex,
                VertexInput::PositionNormal { skinned: false, .. } | VertexInput::Position { color: true, skinned: false, .. }
            )
        {
            attributes.push(attribute(2, 0, VK_FORMAT_R8G8B8A8_UNORM, offset_of!(Vertex, color)));
        }
    }
    if skinned {
        bindings.push(binding(1, size_of::<SkinVertex>()));
        attributes.push(attribute(3, 1, VK_FORMAT_R8G8B8A8_UINT, offset_of!(SkinVertex, joints)));
        attributes.push(attribute(4, 1, VK_FORMAT_R8G8B8A8_UNORM, offset_of!(SkinVertex, weights)));
    }
    if textured || uv_only {
        bindings.push(binding(2, size_of::<SurfaceVertex>()));
        attributes.push(attribute(5, 2, VK_FORMAT_R32G32_SFLOAT, offset_of!(SurfaceVertex, uv)));
    }
    if textured {
        attributes.push(attribute(6, 2, VK_FORMAT_R16G16B16A16_SNORM, offset_of!(SurfaceVertex, tangent)));
    }
    let vertex_input = VkPipelineVertexInputStateCreateInfo {
        s_type: ST_PIPELINE_VERTEX_INPUT_STATE_CREATE_INFO,
        p_next: ptr::null(),
        flags: 0,
        vertex_binding_description_count: bindings.len() as u32,
        p_vertex_binding_descriptions: bindings.as_ptr(),
        vertex_attribute_description_count: attributes.len() as u32,
        p_vertex_attribute_descriptions: attributes.as_ptr(),
    };
    let input_assembly = VkPipelineInputAssemblyStateCreateInfo {
        s_type: ST_PIPELINE_INPUT_ASSEMBLY_STATE_CREATE_INFO,
        p_next: ptr::null(),
        flags: 0,
        topology: VK_PRIMITIVE_TOPOLOGY_TRIANGLE_LIST,
        primitive_restart_enable: VK_FALSE,
    };
    let viewport = VkPipelineViewportStateCreateInfo {
        s_type: ST_PIPELINE_VIEWPORT_STATE_CREATE_INFO,
        p_next: ptr::null(),
        flags: 0,
        viewport_count: 1,
        p_viewports: ptr::null(),
        scissor_count: 1,
        p_scissors: ptr::null(),
    };
    let raster = VkPipelineRasterizationStateCreateInfo {
        s_type: ST_PIPELINE_RASTERIZATION_STATE_CREATE_INFO,
        p_next: ptr::null(),
        flags: 0,
        depth_clamp_enable: VK_FALSE,
        rasterizer_discard_enable: VK_FALSE,
        polygon_mode: VK_POLYGON_MODE_FILL,
        cull_mode: if d.cull_front { VK_CULL_MODE_FRONT_BIT } else { VK_CULL_MODE_NONE },
        front_face: VK_FRONT_FACE_COUNTER_CLOCKWISE,
        depth_bias_enable: d.depth_bias as VkBool32,
        depth_bias_constant_factor: 0.0,
        depth_bias_clamp: 0.0,
        depth_bias_slope_factor: 0.0,
        line_width: 1.0,
    };
    let multisample = VkPipelineMultisampleStateCreateInfo {
        s_type: ST_PIPELINE_MULTISAMPLE_STATE_CREATE_INFO,
        p_next: ptr::null(),
        flags: 0,
        rasterization_samples: VK_SAMPLE_COUNT_1_BIT,
        sample_shading_enable: VK_FALSE,
        min_sample_shading: 0.0,
        p_sample_mask: ptr::null(),
        alpha_to_coverage_enable: VK_FALSE,
        alpha_to_one_enable: VK_FALSE,
    };
    let depth_stencil = VkPipelineDepthStencilStateCreateInfo {
        s_type: ST_PIPELINE_DEPTH_STENCIL_STATE_CREATE_INFO,
        p_next: ptr::null(),
        flags: 0,
        depth_test_enable: d.depth_test as VkBool32,
        depth_write_enable: d.depth_write as VkBool32,
        depth_compare_op: d.compare.unwrap_or(VK_COMPARE_OP_LESS),
        depth_bounds_test_enable: VK_FALSE,
        stencil_test_enable: VK_FALSE,
        front: VkStencilOpState::default(),
        back: VkStencilOpState::default(),
        min_depth_bounds: 0.0,
        max_depth_bounds: 1.0,
    };
    let blend_attachment = match d.blend {
        Blend::Off => VkPipelineColorBlendAttachmentState {
            blend_enable: VK_FALSE,
            color_write_mask: VK_COLOR_COMPONENT_RGBA,
            ..Default::default()
        },
        Blend::PremultipliedKeepAlpha => VkPipelineColorBlendAttachmentState {
            blend_enable: VK_TRUE,
            src_color_blend_factor: VK_BLEND_FACTOR_ONE,
            dst_color_blend_factor: VK_BLEND_FACTOR_ONE_MINUS_SRC_ALPHA,
            color_blend_op: VK_BLEND_OP_ADD,
            src_alpha_blend_factor: VK_BLEND_FACTOR_ZERO,
            dst_alpha_blend_factor: VK_BLEND_FACTOR_ONE_MINUS_SRC_ALPHA,
            alpha_blend_op: VK_BLEND_OP_ADD,
            color_write_mask: VK_COLOR_COMPONENT_RGBA,
        },
        Blend::Premultiplied => VkPipelineColorBlendAttachmentState {
            blend_enable: VK_TRUE,
            src_color_blend_factor: VK_BLEND_FACTOR_ONE,
            dst_color_blend_factor: VK_BLEND_FACTOR_ONE_MINUS_SRC_ALPHA,
            color_blend_op: VK_BLEND_OP_ADD,
            src_alpha_blend_factor: VK_BLEND_FACTOR_ONE,
            dst_alpha_blend_factor: VK_BLEND_FACTOR_ONE_MINUS_SRC_ALPHA,
            alpha_blend_op: VK_BLEND_OP_ADD,
            color_write_mask: VK_COLOR_COMPONENT_RGBA,
        },
        Blend::Mask(mask) => VkPipelineColorBlendAttachmentState {
            blend_enable: VK_FALSE,
            color_write_mask: mask,
            ..Default::default()
        },
        Blend::Multiply => VkPipelineColorBlendAttachmentState {
            blend_enable: VK_TRUE,
            src_color_blend_factor: VK_BLEND_FACTOR_DST_COLOR,
            dst_color_blend_factor: VK_BLEND_FACTOR_ZERO,
            color_blend_op: VK_BLEND_OP_ADD,
            src_alpha_blend_factor: VK_BLEND_FACTOR_DST_ALPHA,
            dst_alpha_blend_factor: VK_BLEND_FACTOR_ZERO,
            alpha_blend_op: VK_BLEND_OP_ADD,
            color_write_mask: VK_COLOR_COMPONENT_RGBA,
        },
    };
    let blend = VkPipelineColorBlendStateCreateInfo {
        s_type: ST_PIPELINE_COLOR_BLEND_STATE_CREATE_INFO,
        p_next: ptr::null(),
        flags: 0,
        logic_op_enable: VK_FALSE,
        logic_op: 0,
        attachment_count: d.color.is_some() as u32,
        p_attachments: &blend_attachment,
        blend_constants: [0.0; 4],
    };
    let mut dynamic_states = vec![VK_DYNAMIC_STATE_VIEWPORT, VK_DYNAMIC_STATE_SCISSOR];
    if d.compare.is_none() && d.depth_test {
        dynamic_states.push(VK_DYNAMIC_STATE_DEPTH_COMPARE_OP);
    }
    if d.depth_bias {
        dynamic_states.push(VK_DYNAMIC_STATE_DEPTH_BIAS);
    }
    let dynamic = VkPipelineDynamicStateCreateInfo {
        s_type: ST_PIPELINE_DYNAMIC_STATE_CREATE_INFO,
        p_next: ptr::null(),
        flags: 0,
        dynamic_state_count: dynamic_states.len() as u32,
        p_dynamic_states: dynamic_states.as_ptr(),
    };
    let color_format = d.color.unwrap_or(0);
    let rendering = VkPipelineRenderingCreateInfo {
        s_type: ST_PIPELINE_RENDERING_CREATE_INFO,
        p_next: ptr::null(),
        view_mask: 0,
        color_attachment_count: d.color.is_some() as u32,
        p_color_attachment_formats: &color_format,
        depth_attachment_format: d.depth.unwrap_or(0),
        stencil_attachment_format: 0,
    };
    let info = VkGraphicsPipelineCreateInfo {
        s_type: ST_GRAPHICS_PIPELINE_CREATE_INFO,
        p_next: &rendering as *const _ as *const c_void,
        flags: 0,
        stage_count: stages.len() as u32,
        p_stages: stages.as_ptr(),
        p_vertex_input_state: &vertex_input,
        p_input_assembly_state: &input_assembly,
        p_tessellation_state: ptr::null(),
        p_viewport_state: &viewport,
        p_rasterization_state: &raster,
        p_multisample_state: &multisample,
        p_depth_stencil_state: if d.depth.is_some() { &depth_stencil } else { ptr::null() },
        p_color_blend_state: if d.color.is_some() { &blend } else { ptr::null() },
        p_dynamic_state: &dynamic,
        layout,
        render_pass: VK_NULL_HANDLE,
        subpass: 0,
        base_pipeline_handle: VK_NULL_HANDLE,
        base_pipeline_index: -1,
    };
    let mut pipeline = VK_NULL_HANDLE;
    // SAFETY: every state struct referenced by `info` is a local alive for the call; `cache` is
    // internally synchronized by the driver.
    let r = unsafe { (create)(device, cache, 1, &info, ptr::null(), &mut pipeline) };
    if r != VK_SUCCESS {
        return Err(GpuError::vk(&format!("vkCreateGraphicsPipelines ({label})"), r));
    }
    Ok(pipeline)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn cache_header_checks_identity() {
        let id = CacheIdentity { vendor_id: 0x10de, device_id: 0x2717, uuid: [7; 16] };
        let mut blob = Vec::new();
        for w in [32u32, 1, 0x10de, 0x2717] {
            blob.extend_from_slice(&w.to_le_bytes());
        }
        blob.extend_from_slice(&[7; 16]);
        blob.extend_from_slice(b"driver data");
        assert_eq!(check_cache_header(&blob, &id), Ok(()));
        assert_eq!(check_cache_header(&blob[..20], &id), Err(CacheRejection::TooShort { len: 20 }));
        let mut bad = blob.clone();
        bad[4] = 2;
        assert_eq!(check_cache_header(&bad, &id), Err(CacheRejection::BadHeader { header_size: 32, header_version: 2 }));
        let mut bad = blob.clone();
        bad[0] = 200;
        assert!(matches!(check_cache_header(&bad, &id), Err(CacheRejection::BadHeader { .. })));
        let mut bad = blob.clone();
        bad[8] = 0x86;
        bad[9] = 0x80;
        assert_eq!(check_cache_header(&bad, &id), Err(CacheRejection::OtherVendor { vendor_id: 0x8086 }));
        let mut bad = blob.clone();
        bad[12] = 0;
        assert_eq!(check_cache_header(&bad, &id), Err(CacheRejection::OtherDevice { device_id: 0x2700 }));
        let mut bad = blob.clone();
        bad[31] = 8;
        assert_eq!(check_cache_header(&bad, &id), Err(CacheRejection::OtherDriver));
    }

    #[test]
    fn embedded_spirv_matches_builtin_names_and_is_valid_shape() {
        assert_eq!(SHADERS.len(), BUILTIN_SHADER_NAMES.len());
        for (i, (name, spv)) in SHADERS.iter().enumerate() {
            assert_eq!(*name, BUILTIN_SHADER_NAMES[i], "shader index {i}");
            assert_eq!(spv.len() % 4, 0, "{name}");
            assert_eq!(spirv_words(spv)[0], 0x0723_0203, "SPIR-V magic for {name}");
        }
    }

    #[test]
    fn hair_two_pass_pipeline_descs_match_opaque_core_and_blended_fringe_contract() {
        let core = PipelineKey::Hair {
            format: HDR_FORMAT,
            blended: false,
            features: FEAT_SHADOWS | FEAT_SSAO,
            skinned: true,
            textured: true,
        }
        .desc();
        assert!(core.depth_test && core.depth_write);
        assert_eq!(core.blend, Blend::Off);
        assert_ne!(core.spec & FEAT_OPAQUE, 0);
        assert_eq!(core.spec & FEAT_BLENDED, 0);

        let fringe_ssao = PipelineKey::Hair {
            format: HDR_FORMAT,
            blended: true,
            features: FEAT_SHADOWS | FEAT_SSAO,
            skinned: true,
            textured: true,
        }
        .desc();
        assert!(fringe_ssao.depth_test && !fringe_ssao.depth_write);
        assert_eq!(fringe_ssao.blend, Blend::PremultipliedKeepAlpha);
        assert_ne!(fringe_ssao.spec & FEAT_BLENDED, 0);
        assert_eq!(fringe_ssao.spec & FEAT_OPAQUE, 0);

        let fringe_ldr = PipelineKey::Hair {
            format: LDR_FORMAT,
            blended: true,
            features: FEAT_SHADOWS,
            skinned: false,
            textured: true,
        }
        .desc();
        assert!(fringe_ldr.depth_test && !fringe_ldr.depth_write);
        assert_eq!(fringe_ldr.blend, Blend::Premultiplied);
    }
}
