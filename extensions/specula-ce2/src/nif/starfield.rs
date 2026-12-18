//! Starfield (Creation Engine 2) `.nif` dialect codec (`BSVersion 172`).
//!
//! Emits:
//! - `BSGeometry` referencing external `.mesh` paths & deterministic hashes (with LOD array),
//! - `SkinAttach` + `BSSkin::BoneData` referencing bone `NiNode` indices and CE2 inverse-bind
//!   transforms when `AssetIR::skeleton` is present, and
//! - `BSLightingShaderProperty` referencing layered `.mat` sidecar paths.

use specula_asset_ir::{AlphaModeIR, CodecError};
use specula_core::bytes::ByteWriter;
use specula_core::hash::StableHasher;

use crate::nif::version::{
    EncodedBlock, GeometryBlockContext, MaterialBlockContext, NifTarget, NifVersionCodec,
    NifVersionHeader, NIF_FORMAT_VERSION_20_2_0_7, NIF_HEADER_STRING,
};
use crate::space::mat4_to_ce2;

/// Starfield Creation Engine 2 `BSVersion` stream version (`172`).
pub const STARFIELD_BS_VERSION: u32 = 172;

/// External mesh flag on `BSGeometry` indicating external `.mesh` binary geometry storage.
pub const BSGEOMETRY_FLAG_EXTERNAL_MESH: u32 = 1 << 0;

/// Starfield Creation Engine 2 [`NifVersionCodec`] implementation (`BSVersion 172`, metres).
#[derive(Clone, Copy, Debug, Default)]
pub struct StarfieldNifCodec;

impl NifVersionCodec for StarfieldNifCodec {
    fn target(&self) -> NifTarget {
        NifTarget::StarfieldCe2
    }

    fn header_versions(&self) -> NifVersionHeader {
        NifVersionHeader {
            header_string: NIF_HEADER_STRING,
            nif_version: NIF_FORMAT_VERSION_20_2_0_7,
            endian_type: 1,
            user_version: 12,
            bs_version: STARFIELD_BS_VERSION,
        }
    }

    fn unit_scale(&self) -> f32 {
        1.0
    }

    fn write_geometry_node(
        &self,
        ctx: &mut GeometryBlockContext<'_>,
    ) -> Result<Vec<EncodedBlock>, CodecError> {
        let name_idx = ctx.strings.intern(ctx.node_name);
        let is_skinned = ctx.geometry.skin.is_some()
            && ctx.skeleton.is_some_and(|s| !s.is_empty())
            && !ctx.bone_node_refs.is_empty();

        let skin_attach_ref: i32 = if is_skinned { ctx.first_block_index + 1 } else { -1 };
        let bone_data_ref: i32 = if is_skinned { ctx.first_block_index + 2 } else { -1 };

        let mut w = ByteWriter::new();
        w.i32(name_idx);
        w.u32(0); // extra_data_count
        w.u32(14); // NiAVObject flags
        // Identity local transform (geometry lives in model space)
        for _ in 0..3 {
            w.f32(0.0);
        }
        for row in [[1.0f32, 0.0, 0.0], [0.0, 1.0, 0.0], [0.0, 0.0, 1.0]] {
            for c in row {
                w.f32(c);
            }
        }
        w.f32(1.0);

        // Bounding sphere [cx, cy, cz, r] in CE2 space
        for &c in &ctx.bounding_sphere {
            w.f32(c);
        }
        w.i32(skin_attach_ref);
        w.i32(ctx.shader_property_ref);
        w.i32(-1); // alpha_property_ref
        w.u32(ctx.submesh_index);
        w.u32(ctx.first_index);
        w.u32(ctx.index_count);

        // External `.mesh` LOD descriptors
        w.u32(ctx.lod_meshes.len() as u32);
        for lod in ctx.lod_meshes {
            let path_idx = ctx.strings.intern(&lod.mesh_path);
            w.u32(BSGEOMETRY_FLAG_EXTERNAL_MESH);
            w.i32(path_idx);
            w.u64(lod.mesh_hash);
            w.u32(lod.vertex_count);
            w.u32(lod.triangle_count);
            w.u32(lod.meshlet_count);
        }

        let mut out = vec![EncodedBlock { block_type: "BSGeometry", payload: w.into_bytes() }];

        if is_skinned {
            // SkinAttach block referencing BSSkin::BoneData + ordered bone NiNode indices.
            let mut sa = ByteWriter::new();
            sa.i32(bone_data_ref);
            sa.u32(ctx.bone_node_refs.len() as u32);
            for &bref in ctx.bone_node_refs {
                sa.i32(bref);
            }
            out.push(EncodedBlock { block_type: "SkinAttach", payload: sa.into_bytes() });

            // BSSkin::BoneData block carrying per-bone CE2 inverse-bind transforms.
            let skel = ctx.skeleton.expect("checked is_some above");
            let mut bd = ByteWriter::new();
            bd.u32(skel.joints.len() as u32);
            for joint in &skel.joints {
                let ibm_ce2 = mat4_to_ce2(joint.inverse_bind_matrix, ctx.source_space, 1.0);
                // Bounding sphere placeholder around bone origin in CE2 space
                let r = ctx.bounding_sphere[3].max(0.05);
                bd.f32(0.0);
                bd.f32(0.0);
                bd.f32(0.0);
                bd.f32(r);
                // 3x3 row-major upper-left rotation from column-major IBM
                for row in 0..3 {
                    for col in 0..3 {
                        bd.f32(ibm_ce2[col * 4 + row]);
                    }
                }
                // Translation from column 3 of IBM
                bd.f32(ibm_ce2[12]);
                bd.f32(ibm_ce2[13]);
                bd.f32(ibm_ce2[14]);
                bd.f32(1.0); // scale
                // Full column-major 4x4 CE2 inverse-bind matrix for exact fidelity
                for &v in &ibm_ce2 {
                    bd.f32(v);
                }
            }
            out.push(EncodedBlock { block_type: "BSSkin::BoneData", payload: bd.into_bytes() });
        }

        Ok(out)
    }

    fn write_material_ref(
        &self,
        ctx: &mut MaterialBlockContext<'_>,
    ) -> Result<EncodedBlock, CodecError> {
        let path_idx = ctx.strings.intern(ctx.material_path);
        let mut h = StableHasher::with_seed(0x5346_4D41_5452_4546); // "SFMATREF"
        h.write_str(ctx.material_path);

        let (alpha_bits, cutoff) = match ctx.slot.alpha_mode {
            AlphaModeIR::Opaque => (0u32, 0.0f32),
            AlphaModeIR::Mask { cutoff } => (1u32, cutoff),
            AlphaModeIR::Blend => (2u32, 0.0f32),
        };
        let flags = u32::from(ctx.slot.double_sided) | (alpha_bits << 1);

        let mut w = ByteWriter::new();
        w.i32(path_idx);
        w.u64(h.finish());
        w.u32(ctx.slot_index as u32);
        w.u32(flags);
        w.f32(cutoff);

        Ok(EncodedBlock {
            block_type: "BSLightingShaderProperty",
            payload: w.into_bytes(),
        })
    }
}
