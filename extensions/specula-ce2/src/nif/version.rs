//! Version-parameterized Bethesda `.nif` target abstraction (`NifTarget` & `NifVersionCodec`).
//!
//! Separating header version metadata, unit scaling, geometry block emission, and material
//! reference emission behind [`NifVersionCodec`] allows Starfield (`BSVersion 172+`, metres,
//! external `.mesh` + layered `.mat`), Fallout 4 (`BSVersion 130`, 69.99125 units/m, embedded
//! `BSTriShape` + `.bgsm`), and Skyrim SE (`BSVersion 100`, 69.99125 units/m, embedded
//! `BSTriShape` + `BSShaderTextureSet`) to share one [`crate::nif::scene`] container builder
//! with **zero changes to `AssetIR`**.

use specula_asset_ir::{AlphaModeIR, CodecError, CoordinateSystem, GeometryIR, MaterialSlotIR, SkeletonIR};
use specula_core::bytes::ByteWriter;
use specula_core::hash::StableHasher;

use crate::mat::sanitize_slug;
use crate::nif::scene::{NifLodMeshRef, NifStringTable};
use crate::space::{dir_to_ce2, point_to_ce2};

/// Gamebryo/Bethesda NIF header banner string (terminated by LF).
pub const NIF_HEADER_STRING: &str = "Gamebryo File Format, Version 20.2.0.7\n";

/// Binary NIF format version `20.2.0.7` (`0x14020007`).
pub const NIF_FORMAT_VERSION_20_2_0_7: u32 = 0x1402_0007;

/// Legacy Bethesda engine unit scale (units per metre) for Fallout 4 and Skyrim SE.
pub const BETHESDA_LEGACY_UNIT_SCALE: f32 = 69.991_25;

/// Fallout 4 `BSVersion` stream version (`130`).
pub const FO4_BS_VERSION: u32 = 130;

/// Skyrim Special Edition `BSVersion` stream version (`100`).
pub const SKYRIM_SE_BS_VERSION: u32 = 100;

/// Supported Bethesda `.nif` target dialects.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum NifTarget {
    /// Starfield (Creation Engine 2): `BSVersion 172`, 1.0 m/unit, `BSGeometry` + external `.mesh` + `.mat`.
    StarfieldCe2,
    /// Fallout 4 (Creation Engine 1): `BSVersion 130`, 69.99125 units/m, embedded `BSTriShape` + `.bgsm`.
    Fallout4,
    /// Skyrim Special Edition: `BSVersion 100`, 69.99125 units/m, embedded `BSTriShape` + `BSShaderTextureSet`.
    SkyrimSe,
}

/// Binary NIF header version tuple supplied by a [`NifVersionCodec`].
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct NifVersionHeader {
    pub header_string: &'static str,
    pub nif_version: u32,
    pub endian_type: u8,
    pub user_version: u32,
    pub bs_version: u32,
}

/// One serialized NIF block paired with its Gamebryo/Bethesda type name.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct EncodedBlock {
    pub block_type: &'static str,
    pub payload: Vec<u8>,
}

/// Inputs passed to [`NifVersionCodec::write_material_ref`].
pub struct MaterialBlockContext<'a> {
    pub asset_id: &'a str,
    pub slot_index: usize,
    pub slot: &'a MaterialSlotIR,
    /// Resolved material file path (e.g. `materials/<asset>/<mat>.mat` for Starfield).
    pub material_path: &'a str,
    pub strings: &'a mut NifStringTable,
}

/// Inputs passed to [`NifVersionCodec::write_geometry_node`].
pub struct GeometryBlockContext<'a> {
    pub node_name: &'a str,
    pub submesh_index: u32,
    pub first_index: u32,
    pub index_count: u32,
    pub bounding_sphere: [f32; 4],
    pub geometry: &'a GeometryIR,
    pub source_space: CoordinateSystem,
    pub lod_meshes: &'a [NifLodMeshRef],
    pub shader_property_ref: i32,
    /// Block index that will be assigned to the primary geometry block returned first.
    pub first_block_index: i32,
    pub skeleton: Option<&'a SkeletonIR>,
    pub bone_node_refs: &'a [i32],
    pub strings: &'a mut NifStringTable,
}

/// Version-parameterized `.nif` dialect codec.
pub trait NifVersionCodec: Send + Sync {
    fn target(&self) -> NifTarget;
    fn header_versions(&self) -> NifVersionHeader;
    /// Scale factor from metres to target NIF units (`1.0` for Starfield, `69.99125` for FO4/Skyrim).
    fn unit_scale(&self) -> f32;
    fn write_geometry_node(
        &self,
        ctx: &mut GeometryBlockContext<'_>,
    ) -> Result<Vec<EncodedBlock>, CodecError>;
    fn write_material_ref(
        &self,
        ctx: &mut MaterialBlockContext<'_>,
    ) -> Result<EncodedBlock, CodecError>;
}

// ── Sibling-target codecs proving zero-AssetIR-change extensibility ─────────────────────────

fn write_embedded_bstrishape(
    ctx: &mut GeometryBlockContext<'_>,
    unit_scale: f32,
    bs_version: u32,
) -> Result<Vec<EncodedBlock>, CodecError> {
    let vcount = ctx.geometry.positions.len();
    if vcount > 65_535 {
        return Err(CodecError::limit_exceeded(
            "geometry.positions",
            format!("BSTriShape vertex count {vcount} exceeds u16 cap 65535"),
        ));
    }
    let name_idx = ctx.strings.intern(ctx.node_name);
    let mut w = ByteWriter::new();
    w.i32(name_idx);
    w.u32(0); // extra_data_count
    w.u32(14); // standard NiAVObject flags
    // Identity local transform
    for _ in 0..3 {
        w.f32(0.0);
    }
    for row in [[1.0f32, 0.0, 0.0], [0.0, 1.0, 0.0], [0.0, 0.0, 1.0]] {
        for x in row {
            w.f32(x);
        }
    }
    w.f32(1.0);
    // Bounding sphere scaled into legacy Bethesda units
    for &c in &ctx.bounding_sphere {
        w.f32(c * unit_scale);
    }
    w.i32(-1); // skin ref (inline static BSTriShape)
    w.i32(ctx.shader_property_ref);
    w.i32(-1); // alpha property ref
    w.u32(bs_version);

    let start = ctx.first_index as usize;
    let end = start.checked_add(ctx.index_count as usize).ok_or_else(|| {
        CodecError::invalid_data("geometry.submeshes", "BSTriShape index range overflow")
    })?;
    if start > end || end > ctx.geometry.indices.len() {
        return Err(CodecError::invalid_data(
            "geometry.submeshes",
            format!(
                "BSTriShape index range {start}..{end} out of bounds ({})",
                ctx.geometry.indices.len()
            ),
        ));
    }
    let slice = &ctx.geometry.indices[start..end];
    let tri_count = slice.len() / 3;
    let tri_indices = &slice[..tri_count * 3];
    for &idx in tri_indices {
        if (idx as usize) >= vcount || u16::try_from(idx).is_err() {
            return Err(CodecError::invalid_data(
                "geometry.indices",
                format!("BSTriShape vertex index {idx} out of range for {vcount} vertices"),
            ));
        }
    }

    w.u32(vcount as u32);
    w.u32(tri_count as u32);
    let has_normals = ctx.geometry.normals.len() == vcount;
    let has_uv0 = ctx.geometry.uv_channels.first().is_some_and(|ch| ch.len() == vcount);
    w.u8(u8::from(has_normals));
    w.u8(u8::from(has_uv0));

    for i in 0..vcount {
        let p = point_to_ce2(ctx.geometry.positions[i], ctx.source_space, unit_scale);
        for c in p {
            w.f32(c);
        }
        if has_normals {
            let n = dir_to_ce2(ctx.geometry.normals[i], ctx.source_space);
            for c in n {
                w.f32(c);
            }
        }
        if has_uv0 {
            let uv = ctx.geometry.uv_channels[0][i];
            w.f32(uv[0]);
            w.f32(uv[1]);
        }
    }
    for &idx in tri_indices {
        w.u16(idx as u16);
    }

    Ok(vec![EncodedBlock { block_type: "BSTriShape", payload: w.into_bytes() }])
}

/// Fallout 4 sibling NIF dialect (`BSVersion 130`, `69.99125` units/m, embedded `BSTriShape`
/// and `.bgsm` material reference).
#[derive(Clone, Copy, Debug, Default)]
pub struct Fallout4NifCodec;

impl NifVersionCodec for Fallout4NifCodec {
    fn target(&self) -> NifTarget {
        NifTarget::Fallout4
    }

    fn header_versions(&self) -> NifVersionHeader {
        NifVersionHeader {
            header_string: NIF_HEADER_STRING,
            nif_version: NIF_FORMAT_VERSION_20_2_0_7,
            endian_type: 1,
            user_version: 12,
            bs_version: FO4_BS_VERSION,
        }
    }

    fn unit_scale(&self) -> f32 {
        BETHESDA_LEGACY_UNIT_SCALE
    }

    fn write_geometry_node(
        &self,
        ctx: &mut GeometryBlockContext<'_>,
    ) -> Result<Vec<EncodedBlock>, CodecError> {
        write_embedded_bstrishape(ctx, self.unit_scale(), FO4_BS_VERSION)
    }

    fn write_material_ref(
        &self,
        ctx: &mut MaterialBlockContext<'_>,
    ) -> Result<EncodedBlock, CodecError> {
        let asset_slug = sanitize_slug(ctx.asset_id, "asset");
        let mat_slug = sanitize_slug(&ctx.slot.name, &format!("mat_{}", ctx.slot_index));
        let bgsm_path = format!("materials/{asset_slug}/{mat_slug}.bgsm");
        let name_idx = ctx.strings.intern(&bgsm_path);
        let mut h = StableHasher::with_seed(0x464F_3442_4753_4D31); // "FO4BGSM1"
        h.write_str(&bgsm_path);

        let mut w = ByteWriter::new();
        w.i32(name_idx);
        w.u64(h.finish());
        w.u32(ctx.slot_index as u32);
        w.bool(ctx.slot.double_sided);
        w.u8(match ctx.slot.alpha_mode {
            AlphaModeIR::Opaque => 0,
            AlphaModeIR::Mask { .. } => 1,
            AlphaModeIR::Blend => 2,
        });
        Ok(EncodedBlock { block_type: "BSLightingShaderProperty", payload: w.into_bytes() })
    }
}

/// Skyrim Special Edition sibling NIF dialect (`BSVersion 100`, `69.99125` units/m, embedded
/// `BSTriShape` and `BSLightingShaderProperty` with legacy DDS texture paths).
#[derive(Clone, Copy, Debug, Default)]
pub struct SkyrimSeNifCodec;

impl NifVersionCodec for SkyrimSeNifCodec {
    fn target(&self) -> NifTarget {
        NifTarget::SkyrimSe
    }

    fn header_versions(&self) -> NifVersionHeader {
        NifVersionHeader {
            header_string: NIF_HEADER_STRING,
            nif_version: NIF_FORMAT_VERSION_20_2_0_7,
            endian_type: 1,
            user_version: 12,
            bs_version: SKYRIM_SE_BS_VERSION,
        }
    }

    fn unit_scale(&self) -> f32 {
        BETHESDA_LEGACY_UNIT_SCALE
    }

    fn write_geometry_node(
        &self,
        ctx: &mut GeometryBlockContext<'_>,
    ) -> Result<Vec<EncodedBlock>, CodecError> {
        write_embedded_bstrishape(ctx, self.unit_scale(), SKYRIM_SE_BS_VERSION)
    }

    fn write_material_ref(
        &self,
        ctx: &mut MaterialBlockContext<'_>,
    ) -> Result<EncodedBlock, CodecError> {
        let asset_slug = sanitize_slug(ctx.asset_id, "asset");
        let mat_slug = sanitize_slug(&ctx.slot.name, &format!("mat_{}", ctx.slot_index));
        let name_idx = ctx.strings.intern(&ctx.slot.name);
        let diffuse = format!("textures/{asset_slug}/{mat_slug}_d.dds");
        let normal = format!("textures/{asset_slug}/{mat_slug}_n.dds");
        let glow = format!("textures/{asset_slug}/{mat_slug}_g.dds");

        let mut w = ByteWriter::new();
        w.i32(name_idx);
        w.u32(ctx.slot_index as u32);
        w.u32(3); // inline BSShaderTextureSet count
        w.str(&diffuse);
        w.str(&normal);
        w.str(&glow);
        Ok(EncodedBlock { block_type: "BSLightingShaderProperty", payload: w.into_bytes() })
    }
}
