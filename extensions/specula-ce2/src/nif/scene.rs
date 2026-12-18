//! Shared binary Bethesda `.nif` scene container writer (`BSFadeNode`, `NiNode` bone & socket
//! hierarchy, `BSConnectPoint::Parents` extra data, string table, block-size table, and footer).

use std::collections::BTreeMap;

use specula_asset_ir::{AssetIR, CodecError, GeometryIR, MaterialSlotIR, SocketIR};
use specula_core::bytes::ByteWriter;

use crate::nif::version::{
    EncodedBlock, GeometryBlockContext, MaterialBlockContext, NifVersionCodec,
};
use crate::space::{
    point_to_ce2, quat_to_ce2, quat_to_mat3_row_major, scale_to_ce2, socket_transform_to_ce2,
};

/// Deduplicated deterministic NIF string table.
#[derive(Clone, Debug, Default)]
pub struct NifStringTable {
    strings: Vec<String>,
    lookup: BTreeMap<String, i32>,
}

impl NifStringTable {
    pub fn new() -> Self {
        NifStringTable::default()
    }

    /// Interns `s` and returns its non-negative NIF string table index.
    pub fn intern(&mut self, s: &str) -> i32 {
        if let Some(&idx) = self.lookup.get(s) {
            return idx;
        }
        let idx = self.strings.len() as i32;
        self.strings.push(s.to_owned());
        self.lookup.insert(s.to_owned(), idx);
        idx
    }

    pub fn len(&self) -> usize {
        self.strings.len()
    }

    pub fn is_empty(&self) -> bool {
        self.strings.is_empty()
    }

    pub fn strings(&self) -> &[String] {
        &self.strings
    }

    pub fn max_len(&self) -> u32 {
        self.strings.iter().map(|s| s.len() as u32).max().unwrap_or(0)
    }
}

/// External `.mesh` reference descriptor for one LOD level of a `BSGeometry` node.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct NifLodMeshRef {
    pub mesh_path: String,
    pub mesh_hash: u64,
    pub vertex_count: u32,
    pub triangle_count: u32,
    pub meshlet_count: u32,
}

/// One geometry entry to attach under the NIF root `BSFadeNode`.
pub struct NifGeometryInput<'a> {
    pub node_name: String,
    pub submesh_index: u32,
    pub first_index: u32,
    pub index_count: u32,
    pub material_slot_index: usize,
    pub material_path: String,
    pub bounding_sphere: [f32; 4],
    pub geometry: &'a GeometryIR,
    pub lod_meshes: Vec<NifLodMeshRef>,
}

/// Result of serializing a complete `.nif` binary container.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct NifSceneOutput {
    pub bytes: Vec<u8>,
    pub block_count: u32,
    pub bs_version: u32,
}

fn write_short_string(w: &mut ByteWriter, s: &str) {
    let bytes = s.as_bytes();
    let len = bytes.len().min(255);
    w.u8(len as u8);
    for &b in &bytes[..len] {
        w.u8(b);
    }
}

fn write_sized_string(w: &mut ByteWriter, s: &str) {
    w.str(s);
}

fn encode_ni_node(
    name_idx: i32,
    extra_data_refs: &[i32],
    flags: u32,
    translation: [f32; 3],
    rotation_mat3: [[f32; 3]; 3],
    scale: f32,
    children: &[i32],
) -> Vec<u8> {
    let mut w = ByteWriter::new();
    w.i32(name_idx);
    w.u32(extra_data_refs.len() as u32);
    for &er in extra_data_refs {
        w.i32(er);
    }
    w.u32(flags);
    for &c in &translation {
        w.f32(c);
    }
    for row in &rotation_mat3 {
        for &c in row {
            w.f32(c);
        }
    }
    w.f32(scale);
    w.u32(children.len() as u32);
    for &ch in children {
        w.i32(ch);
    }
    w.into_bytes()
}

fn encode_connect_point_parents(
    strings: &mut NifStringTable,
    root_name: &str,
    sockets: &[SocketIR],
    asset: &AssetIR,
    unit_scale: f32,
) -> EncodedBlock {
    let extra_name = strings.intern("CPA");
    let mut w = ByteWriter::new();
    w.i32(extra_name);
    w.u32(sockets.len() as u32);
    for s in sockets {
        let parent_name = s.parent_joint.as_deref().unwrap_or(root_name);
        let (pos, rot, uniform_scale) = socket_transform_to_ce2(s, asset.coordinate_system, unit_scale);
        write_sized_string(&mut w, parent_name);
        write_sized_string(&mut w, &s.name);
        // Quaternion [x, y, z, w] in CE2 space
        for c in rot {
            w.f32(c);
        }
        // Translation [x, y, z] in CE2 space
        for c in pos {
            w.f32(c);
        }
        w.f32(uniform_scale);
        w.f32(s.radius_m * unit_scale);
        // Preserved socket tags
        w.u32(s.tags.len() as u32);
        for (k, v) in &s.tags {
            write_sized_string(&mut w, k);
            write_sized_string(&mut w, v);
        }
    }
    EncodedBlock { block_type: "BSConnectPoint::Parents", payload: w.into_bytes() }
}

struct NodeSpec {
    block_idx: i32,
    name_idx: i32,
    translation: [f32; 3],
    rotation: [[f32; 3]; 3],
    scale: f32,
}

/// Serializes `asset` into a complete Bethesda `.nif` binary container using `codec`.
pub fn write_nif_scene(
    asset: &AssetIR,
    geometries: &[NifGeometryInput<'_>],
    codec: &dyn NifVersionCodec,
) -> Result<NifSceneOutput, CodecError> {
    let hdr = codec.header_versions();
    let unit_scale = codec.unit_scale();
    let mut strings = NifStringTable::new();

    let root_name = if asset.id.is_empty() { "SceneRoot" } else { asset.id.as_str() };
    let root_name_idx = strings.intern(root_name);

    let has_sockets = !asset.sockets.is_empty();
    let cpa_block_idx: Option<i32> = has_sockets.then_some(1);
    let mut next_block: i32 = if has_sockets { 2 } else { 1 };

    let mut root_extra: Vec<i32> = Vec::new();
    if let Some(cpa) = cpa_block_idx {
        root_extra.push(cpa);
    }

    // Node child adjacency lists keyed by block index (0 = root BSFadeNode).
    let mut node_children: BTreeMap<i32, Vec<i32>> = BTreeMap::new();
    node_children.insert(0, Vec::new());

    // 1. Allocate bone NiNodes (parents-first).
    let mut bone_block_refs: Vec<i32> = Vec::new();
    let mut bone_name_to_block: BTreeMap<String, i32> = BTreeMap::new();
    let mut bone_specs: Vec<NodeSpec> = Vec::new();

    if let Some(skel) = &asset.skeleton {
        for (bi, joint) in skel.joints.iter().enumerate() {
            let b_idx = next_block;
            next_block += 1;
            bone_block_refs.push(b_idx);
            bone_name_to_block.insert(joint.name.clone(), b_idx);
            node_children.insert(b_idx, Vec::new());

            let parent_block = match joint.parent {
                Some(p) if (p as usize) < bi => bone_block_refs[p as usize],
                _ => 0,
            };
            node_children.entry(parent_block).or_default().push(b_idx);

            let name_i = strings.intern(&joint.name);
            let t = point_to_ce2(joint.bind_translation, asset.coordinate_system, unit_scale);
            let r = quat_to_mat3_row_major(quat_to_ce2(joint.bind_rotation, asset.coordinate_system));
            let sc = scale_to_ce2(joint.bind_scale, asset.coordinate_system);
            let uniform_s = (sc[0] + sc[1] + sc[2]) / 3.0;
            bone_specs.push(NodeSpec {
                block_idx: b_idx,
                name_idx: name_i,
                translation: t,
                rotation: r,
                scale: uniform_s,
            });
        }
    }

    // 2. Allocate socket NiNodes (AP_DORSAL_PACK, AP_WEAPON_L, AP_WEAPON_R, AP_STARBORN_SOCKET,
    //    Bone_Chassis_Core, etc.) under their parent joint NiNode or BSFadeNode root.
    let mut socket_specs: Vec<NodeSpec> = Vec::new();
    for sock in &asset.sockets {
        let s_idx = next_block;
        next_block += 1;
        node_children.insert(s_idx, Vec::new());

        let parent_block = sock
            .parent_joint
            .as_deref()
            .and_then(|pname| bone_name_to_block.get(pname).copied())
            .unwrap_or(0);
        node_children.entry(parent_block).or_default().push(s_idx);

        let name_i = strings.intern(&sock.name);
        let (pos, rot, uniform_s) = socket_transform_to_ce2(sock, asset.coordinate_system, unit_scale);
        let r = quat_to_mat3_row_major(rot);
        socket_specs.push(NodeSpec {
            block_idx: s_idx,
            name_idx: name_i,
            translation: pos,
            rotation: r,
            scale: uniform_s,
        });
    }

    // 3. Emit material and geometry blocks via version-parameterized NifVersionCodec.
    let default_slot = MaterialSlotIR { name: "default".to_owned(), ..MaterialSlotIR::default() };
    let mut geom_and_mat_blocks: Vec<EncodedBlock> = Vec::new();

    for entry in geometries {
        let shader_block_idx = next_block;
        next_block += 1;

        let slot = asset.materials.get(entry.material_slot_index).unwrap_or(&default_slot);
        let mut mat_ctx = MaterialBlockContext {
            asset_id: &asset.id,
            slot_index: entry.material_slot_index,
            slot,
            material_path: &entry.material_path,
            strings: &mut strings,
        };
        let mat_block = codec.write_material_ref(&mut mat_ctx)?;
        geom_and_mat_blocks.push(mat_block);

        let geom_block_idx = next_block;
        let mut geom_ctx = GeometryBlockContext {
            node_name: &entry.node_name,
            submesh_index: entry.submesh_index,
            first_index: entry.first_index,
            index_count: entry.index_count,
            bounding_sphere: entry.bounding_sphere,
            geometry: entry.geometry,
            source_space: asset.coordinate_system,
            lod_meshes: &entry.lod_meshes,
            shader_property_ref: shader_block_idx,
            first_block_index: geom_block_idx,
            skeleton: asset.skeleton.as_ref(),
            bone_node_refs: &bone_block_refs,
            strings: &mut strings,
        };
        let emitted = codec.write_geometry_node(&mut geom_ctx)?;
        if emitted.is_empty() {
            return Err(CodecError::invalid_data(
                "nif.geometry",
                "NifVersionCodec::write_geometry_node returned zero blocks",
            ));
        }
        next_block += emitted.len() as i32;
        node_children.entry(0).or_default().push(geom_block_idx);
        geom_and_mat_blocks.extend(emitted);
    }

    // 4. Assemble final ordered block array matching all allocated indices.
    let mut blocks: Vec<EncodedBlock> = Vec::with_capacity(next_block as usize);

    // Block 0: BSFadeNode root
    let root_children = node_children.get(&0).map(Vec::as_slice).unwrap_or(&[]);
    let root_payload = encode_ni_node(
        root_name_idx,
        &root_extra,
        14,
        [0.0, 0.0, 0.0],
        [[1.0, 0.0, 0.0], [0.0, 1.0, 0.0], [0.0, 0.0, 1.0]],
        1.0,
        root_children,
    );
    blocks.push(EncodedBlock { block_type: "BSFadeNode", payload: root_payload });

    // Optional Block 1: BSConnectPoint::Parents
    if has_sockets {
        blocks.push(encode_connect_point_parents(
            &mut strings,
            root_name,
            &asset.sockets,
            asset,
            unit_scale,
        ));
    }

    // Bone NiNodes
    for spec in &bone_specs {
        let ch = node_children.get(&spec.block_idx).map(Vec::as_slice).unwrap_or(&[]);
        blocks.push(EncodedBlock {
            block_type: "NiNode",
            payload: encode_ni_node(spec.name_idx, &[], 14, spec.translation, spec.rotation, spec.scale, ch),
        });
    }

    // Socket NiNodes
    for spec in &socket_specs {
        let ch = node_children.get(&spec.block_idx).map(Vec::as_slice).unwrap_or(&[]);
        blocks.push(EncodedBlock {
            block_type: "NiNode",
            payload: encode_ni_node(spec.name_idx, &[], 14, spec.translation, spec.rotation, spec.scale, ch),
        });
    }

    // Material & geometry blocks
    blocks.extend(geom_and_mat_blocks);

    // 5. Build deduplicated block_types table.
    let mut block_types: Vec<&'static str> = Vec::new();
    let mut type_lookup: BTreeMap<&'static str, u16> = BTreeMap::new();
    let mut block_type_indices: Vec<u16> = Vec::with_capacity(blocks.len());
    for b in &blocks {
        let ti = match type_lookup.get(b.block_type) {
            Some(&id) => id,
            None => {
                let id = block_types.len() as u16;
                block_types.push(b.block_type);
                type_lookup.insert(b.block_type, id);
                id
            }
        };
        block_type_indices.push(ti);
    }

    // 6. Write binary NIF header + blocks + footer.
    let mut w = ByteWriter::new();
    for &b in hdr.header_string.as_bytes() {
        w.u8(b);
    }
    w.u32(hdr.nif_version);
    w.u8(hdr.endian_type);
    w.u32(hdr.user_version);
    w.u32(blocks.len() as u32);
    w.u32(hdr.bs_version);
    write_short_string(&mut w, "Specula");
    write_short_string(&mut w, "specula-ce2");
    write_short_string(&mut w, "specula.mod_manifest.v1");

    w.u16(block_types.len() as u16);
    for bt in &block_types {
        write_sized_string(&mut w, bt);
    }
    for &ti in &block_type_indices {
        w.u16(ti);
    }
    for b in &blocks {
        w.u32(b.payload.len() as u32);
    }

    w.u32(strings.len() as u32);
    w.u32(strings.max_len());
    for s in strings.strings() {
        write_sized_string(&mut w, s);
    }
    w.u32(0); // num_groups

    for b in &blocks {
        for &byte in &b.payload {
            w.u8(byte);
        }
    }

    // Footer: single root (Block 0 BSFadeNode)
    w.u32(1);
    w.u32(0);

    Ok(NifSceneOutput {
        bytes: w.into_bytes(),
        block_count: blocks.len() as u32,
        bs_version: hdr.bs_version,
    })
}
