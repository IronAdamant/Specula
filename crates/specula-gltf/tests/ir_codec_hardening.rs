use std::collections::BTreeMap;

use specula_asset_ir::codec::{CodecErrorCode, CodecRegistry, ImportOptions};
use specula_asset_ir::ir::SkinWeightsIR;
use specula_gltf::GlbCodec;

fn build_raw_glb(json_str: &str, bin: &[u8]) -> Vec<u8> {
    let mut jb = json_str.as_bytes().to_vec();
    while !jb.len().is_multiple_of(4) {
        jb.push(b' ');
    }
    let mut bb = bin.to_vec();
    while !bb.len().is_multiple_of(4) {
        bb.push(0);
    }
    let total = 12 + 8 + jb.len() + 8 + bb.len();
    let mut out = Vec::with_capacity(total);
    out.extend_from_slice(&0x4654_6C67u32.to_le_bytes()); // "glTF"
    out.extend_from_slice(&2u32.to_le_bytes());
    out.extend_from_slice(&(total as u32).to_le_bytes());
    out.extend_from_slice(&(jb.len() as u32).to_le_bytes());
    out.extend_from_slice(&0x4E4F_534Au32.to_le_bytes()); // "JSON"
    out.extend_from_slice(&jb);
    out.extend_from_slice(&(bb.len() as u32).to_le_bytes());
    out.extend_from_slice(&0x004E_4942u32.to_le_bytes()); // "BIN\0"
    out.extend_from_slice(&bb);
    out
}

fn registry() -> CodecRegistry {
    let mut reg = CodecRegistry::new();
    reg.register_importer(Box::new(GlbCodec)).unwrap();
    reg
}

#[test]
fn malformed_glb_huge_count_and_zero_stride_rejected_without_oom() {
    let reg = registry();
    // 1. Huge accessor count (1 billion) on a 12-byte buffer must fail fast without allocating.
    let huge_json = r#"{
        "asset": {"version": "2.0"},
        "buffers": [{"byteLength": 12}],
        "bufferViews": [{"buffer": 0, "byteOffset": 0, "byteLength": 12}],
        "accessors": [{"bufferView": 0, "componentType": 5126, "count": 1000000000, "type": "VEC3"}],
        "meshes": [{"primitives": [{"attributes": {"POSITION": 0}}]}]
    }"#;
    let glb = build_raw_glb(huge_json, &[0u8; 12]);
    let err = reg
        .import_checked("glb", &glb, &BTreeMap::new(), &ImportOptions::default())
        .unwrap_err();
    assert!(matches!(err.code, CodecErrorCode::LimitExceeded | CodecErrorCode::InvalidData));

    // 2. byteStride = 0 smaller than element size (12 bytes) with count = 1000 on 12-byte buffer.
    let stride_json = r#"{
        "asset": {"version": "2.0"},
        "buffers": [{"byteLength": 12}],
        "bufferViews": [{"buffer": 0, "byteOffset": 0, "byteLength": 12, "byteStride": 0}],
        "accessors": [{"bufferView": 0, "componentType": 5126, "count": 1000, "type": "VEC3"}],
        "meshes": [{"primitives": [{"attributes": {"POSITION": 0}}]}]
    }"#;
    let glb_stride = build_raw_glb(stride_json, &[0u8; 12]);
    let err = reg
        .import_checked("glb", &glb_stride, &BTreeMap::new(), &ImportOptions::default())
        .unwrap_err();
    assert_eq!(err.code, CodecErrorCode::InvalidData);
}

#[test]
fn malformed_glb_truncated_chunk_and_oob_buffer_view_rejected() {
    let reg = registry();
    // 1. Truncated GLB chunk header declaring 99999 bytes on a tiny payload.
    let mut trunc = Vec::new();
    trunc.extend_from_slice(&0x4654_6C67u32.to_le_bytes());
    trunc.extend_from_slice(&2u32.to_le_bytes());
    trunc.extend_from_slice(&100u32.to_le_bytes());
    trunc.extend_from_slice(&99_999u32.to_le_bytes());
    trunc.extend_from_slice(&0x4E4F_534Au32.to_le_bytes());
    trunc.extend_from_slice(b"{}  ");
    let err = reg
        .import_checked("glb", &trunc, &BTreeMap::new(), &ImportOptions::default())
        .unwrap_err();
    assert_eq!(err.code, CodecErrorCode::InvalidData);

    // 2. Overflowing bufferView byteOffset + byteLength.
    let oob_json = r#"{
        "asset": {"version": "2.0"},
        "buffers": [{"byteLength": 16}],
        "bufferViews": [{"buffer": 0, "byteOffset": 9007199254740990, "byteLength": 16}],
        "accessors": [{"bufferView": 0, "componentType": 5126, "count": 1, "type": "VEC3"}],
        "meshes": [{"primitives": [{"attributes": {"POSITION": 0}}]}]
    }"#;
    let glb_oob = build_raw_glb(oob_json, &[0u8; 16]);
    let err = reg
        .import_checked("glb", &glb_oob, &BTreeMap::new(), &ImportOptions::default())
        .unwrap_err();
    assert_eq!(err.code, CodecErrorCode::InvalidData);
}

#[test]
fn malformed_glb_mismatched_joints_length_and_multi_prim_skinning() {
    let reg = registry();
    // 1. POSITION has 3 vertices (36 bytes), JOINTS_0 has only 1 entry (8 bytes) -> must return Err, not panic.
    let mut bin = Vec::new();
    for v in [[0.0f32, 0.0, 0.0], [1.0, 0.0, 0.0], [0.0, 1.0, 0.0]] {
        for c in v { bin.extend_from_slice(&c.to_le_bytes()); }
    }
    let j_off = bin.len();
    for u in [0u16, 0, 0, 0] { bin.extend_from_slice(&u.to_le_bytes()); }
    let w_off = bin.len();
    for f in [1.0f32, 0.0, 0.0, 0.0] { bin.extend_from_slice(&f.to_le_bytes()); }

    let mismatch_json = format!(
        r#"{{
            "asset": {{"version": "2.0"}},
            "buffers": [{{"byteLength": {}}}],
            "bufferViews": [
                {{"buffer": 0, "byteOffset": 0, "byteLength": 36}},
                {{"buffer": 0, "byteOffset": {j_off}, "byteLength": 8}},
                {{"buffer": 0, "byteOffset": {w_off}, "byteLength": 16}}
            ],
            "accessors": [
                {{"bufferView": 0, "componentType": 5126, "count": 3, "type": "VEC3"}},
                {{"bufferView": 1, "componentType": 5123, "count": 1, "type": "VEC4"}},
                {{"bufferView": 2, "componentType": 5126, "count": 1, "type": "VEC4"}}
            ],
            "meshes": [{{"primitives": [{{"attributes": {{"POSITION": 0, "JOINTS_0": 1, "WEIGHTS_0": 2}}}}]}}]
        }}"#,
        bin.len()
    );
    let glb_bad = build_raw_glb(&mismatch_json, &bin);
    let err = reg
        .import_checked("glb", &glb_bad, &BTreeMap::new(), &ImportOptions::default())
        .unwrap_err();
    assert_eq!(err.code, CodecErrorCode::InvalidData);

    // 2. Two primitives with distinct POSITION + JOINTS_0/WEIGHTS_0 accessors must concatenate, not overwrite.
    let mut mbin = Vec::new();
    // Prim 0: 3 positions (36B), 3 joints (24B), 3 weights (48B)
    for v in [[0.0f32, 0.0, 0.0], [1.0, 0.0, 0.0], [0.0, 1.0, 0.0]] {
        for c in v { mbin.extend_from_slice(&c.to_le_bytes()); }
    }
    let p0_j = mbin.len();
    for _ in 0..3 { for u in [0u16, 0, 0, 0] { mbin.extend_from_slice(&u.to_le_bytes()); } }
    let p0_w = mbin.len();
    for _ in 0..3 { for f in [1.0f32, 0.0, 0.0, 0.0] { mbin.extend_from_slice(&f.to_le_bytes()); } }
    // Prim 1: 3 positions (36B), 3 joints (24B), 3 weights (48B)
    let p1_p = mbin.len();
    for v in [[0.0f32, 0.0, 1.0], [1.0, 0.0, 1.0], [0.0, 1.0, 1.0]] {
        for c in v { mbin.extend_from_slice(&c.to_le_bytes()); }
    }
    let p1_j = mbin.len();
    for _ in 0..3 { for u in [1u16, 0, 0, 0] { mbin.extend_from_slice(&u.to_le_bytes()); } }
    let p1_w = mbin.len();
    for _ in 0..3 { for f in [1.0f32, 0.0, 0.0, 0.0] { mbin.extend_from_slice(&f.to_le_bytes()); } }

    let multi_json = format!(
        r#"{{
            "asset": {{"version": "2.0"}},
            "buffers": [{{"byteLength": {}}}],
            "bufferViews": [
                {{"buffer": 0, "byteOffset": 0, "byteLength": 36}},
                {{"buffer": 0, "byteOffset": {p0_j}, "byteLength": 24}},
                {{"buffer": 0, "byteOffset": {p0_w}, "byteLength": 48}},
                {{"buffer": 0, "byteOffset": {p1_p}, "byteLength": 36}},
                {{"buffer": 0, "byteOffset": {p1_j}, "byteLength": 24}},
                {{"buffer": 0, "byteOffset": {p1_w}, "byteLength": 48}}
            ],
            "accessors": [
                {{"bufferView": 0, "componentType": 5126, "count": 3, "type": "VEC3"}},
                {{"bufferView": 1, "componentType": 5123, "count": 3, "type": "VEC4"}},
                {{"bufferView": 2, "componentType": 5126, "count": 3, "type": "VEC4"}},
                {{"bufferView": 3, "componentType": 5126, "count": 3, "type": "VEC3"}},
                {{"bufferView": 4, "componentType": 5123, "count": 3, "type": "VEC4"}},
                {{"bufferView": 5, "componentType": 5126, "count": 3, "type": "VEC4"}}
            ],
            "meshes": [{{"primitives": [
                {{"attributes": {{"POSITION": 0, "JOINTS_0": 1, "WEIGHTS_0": 2}}}},
                {{"attributes": {{"POSITION": 3, "JOINTS_0": 4, "WEIGHTS_0": 5}}}}
            ]}}]
        }}"#,
        mbin.len()
    );
    let glb_multi = build_raw_glb(&multi_json, &mbin);
    let outcome = reg
        .import_checked("glb", &glb_multi, &BTreeMap::new(), &ImportOptions::default())
        .expect("multi-prim skinned GLB must import cleanly");
    assert_eq!(outcome.asset.geometry.positions.len(), 6);
    let Some(SkinWeightsIR::Four { joints, weights }) = outcome.asset.geometry.skin else {
        panic!("expected 4-influence skin");
    };
    assert_eq!(joints.len(), 6);
    assert_eq!(weights.len(), 6);
    assert_eq!(joints[0][0], 0);
    assert_eq!(joints[3][0], 1);
}

#[test]
fn ir_codec_bounds_finite_caching_limits_attr_padding_and_skeleton_checks() {
    use specula_asset_ir::codec::{AssetExporter, AssetImporter, ExportOptions};
    use specula_asset_ir::ir::{AssetIR, SubmeshIR};
    use specula_core::png;

    let mut bin = Vec::new();
    for v in [[0.0f32, 0.0, 0.0], [1.0, 0.0, 0.0], [0.0, 1.0, 0.0]] {
        for c in v { bin.extend_from_slice(&c.to_le_bytes()); }
    }
    let idx_off = bin.len();
    for u in [0u16, 1, 99] { bin.extend_from_slice(&u.to_le_bytes()); }

    // 1. Out-of-bounds primitive index (>= prim_vcount) must be rejected.
    let oob_idx_json = format!(
        r#"{{
            "asset": {{"version": "2.0"}},
            "buffers": [{{"byteLength": {}}}],
            "bufferViews": [
                {{"buffer": 0, "byteOffset": 0, "byteLength": 36}},
                {{"buffer": 0, "byteOffset": {idx_off}, "byteLength": 6}}
            ],
            "accessors": [
                {{"bufferView": 0, "componentType": 5126, "count": 3, "type": "VEC3"}},
                {{"bufferView": 1, "componentType": 5123, "count": 3, "type": "SCALAR"}}
            ],
            "meshes": [{{"primitives": [{{"attributes": {{"POSITION": 0}}, "indices": 1}}]}}]
        }}"#,
        bin.len()
    );
    let err = GlbCodec
        .import(&build_raw_glb(&oob_idx_json, &bin), &BTreeMap::new(), &ImportOptions::default())
        .unwrap_err();
    assert_eq!(err.code, CodecErrorCode::InvalidData);

    // 2. Non-finite POSITION float must be rejected.
    let mut nan_bin = bin.clone();
    nan_bin[0..4].copy_from_slice(&f32::NAN.to_le_bytes());
    let nan_json = r#"{
        "asset": {"version": "2.0"},
        "buffers": [{"byteLength": 36}],
        "bufferViews": [{"buffer": 0, "byteOffset": 0, "byteLength": 36}],
        "accessors": [{"bufferView": 0, "componentType": 5126, "count": 3, "type": "VEC3"}],
        "meshes": [{"primitives": [{"attributes": {"POSITION": 0}}]}]
    }"#;
    assert_eq!(
        GlbCodec
            .import(&build_raw_glb(nan_json, &nan_bin[..36]), &BTreeMap::new(), &ImportOptions::default())
            .unwrap_err()
            .code,
        CodecErrorCode::InvalidData
    );

    // 3. Shared image source caching + max_texture_bytes + max_submeshes + max_sockets + max_input_bytes.
    let png_bytes = png::encode_rgba8(16, 16, &vec![200u8; 16 * 16 * 4], specula_core::deflate::Level::Fastest);
    let mut img_bin = bin[..36].to_vec();
    let png_off = img_bin.len();
    img_bin.extend_from_slice(&png_bytes);
    let shared_img_json = format!(
        r#"{{
            "asset": {{"version": "2.0"}},
            "buffers": [{{"byteLength": {}}}],
            "bufferViews": [
                {{"buffer": 0, "byteOffset": 0, "byteLength": 36}},
                {{"buffer": 0, "byteOffset": {png_off}, "byteLength": {}}}
            ],
            "accessors": [{{"bufferView": 0, "componentType": 5126, "count": 3, "type": "VEC3"}}],
            "images": [{{"bufferView": 1, "mimeType": "image/png", "name": "shared"}}],
            "textures": [{{"source": 0}}, {{"source": 0}}, {{"source": 0}}, {{"source": 0}}],
            "nodes": [{{"name": "AP_One"}}, {{"name": "AP_Two"}}],
            "meshes": [{{"primitives": [{{"attributes": {{"POSITION": 0}}}}]}}]
        }}"#,
        img_bin.len(),
        png_bytes.len()
    );
    let shared_glb = build_raw_glb(&shared_img_json, &img_bin);
    let mut lim_ok = ImportOptions::default();
    lim_ok.limits.max_textures = 1; // 4 textures referencing 1 cached image -> passes!
    let imported = GlbCodec.import(&shared_glb, &BTreeMap::new(), &lim_ok).expect("cached image passes");
    assert_eq!(imported.asset.textures.len(), 1);

    let mut lim_tex_bytes = ImportOptions::default();
    lim_tex_bytes.limits.max_texture_bytes = 512; // 16x16x4 = 1024 > 512 -> rejected!
    assert_eq!(
        GlbCodec.import(&shared_glb, &BTreeMap::new(), &lim_tex_bytes).unwrap_err().code,
        CodecErrorCode::LimitExceeded
    );

    let mut lim_socks = ImportOptions::default();
    lim_socks.limits.max_sockets = 1;
    assert_eq!(
        GlbCodec.import(&shared_glb, &BTreeMap::new(), &lim_socks).unwrap_err().code,
        CodecErrorCode::LimitExceeded
    );

    let mut lim_bytes = ImportOptions::default();
    lim_bytes.limits.max_input_bytes = 16;
    assert_eq!(
        GlbCodec.import(&shared_glb, &BTreeMap::new(), &lim_bytes).unwrap_err().code,
        CodecErrorCode::LimitExceeded
    );

    // 4. Full attribute-accessor tuple dedup + per-primitive missing attribute padding.
    let mut pad_bin = bin[..36].to_vec();
    let uv0_off = pad_bin.len();
    for f in [0.0f32, 0.0, 1.0, 0.0, 0.0, 1.0] { pad_bin.extend_from_slice(&f.to_le_bytes()); }
    let uv1_off = pad_bin.len();
    for f in [0.5f32, 0.5, 0.6, 0.5, 0.5, 0.6] { pad_bin.extend_from_slice(&f.to_le_bytes()); }
    let n_off = pad_bin.len();
    for f in [0.0f32, 0.0, 1.0, 0.0, 0.0, 1.0, 0.0, 0.0, 1.0] { pad_bin.extend_from_slice(&f.to_le_bytes()); }
    let pad_json = format!(
        r#"{{
            "asset": {{"version": "2.0"}},
            "buffers": [{{"byteLength": {}}}],
            "bufferViews": [
                {{"buffer": 0, "byteOffset": 0, "byteLength": 36}},
                {{"buffer": 0, "byteOffset": {uv0_off}, "byteLength": 24}},
                {{"buffer": 0, "byteOffset": {uv1_off}, "byteLength": 24}},
                {{"buffer": 0, "byteOffset": {n_off}, "byteLength": 36}}
            ],
            "accessors": [
                {{"bufferView": 0, "componentType": 5126, "count": 3, "type": "VEC3"}},
                {{"bufferView": 1, "componentType": 5126, "count": 3, "type": "VEC2"}},
                {{"bufferView": 2, "componentType": 5126, "count": 3, "type": "VEC2"}},
                {{"bufferView": 3, "componentType": 5126, "count": 3, "type": "VEC3"}}
            ],
            "meshes": [{{"primitives": [
                {{"attributes": {{"POSITION": 0, "TEXCOORD_0": 1}}}},
                {{"attributes": {{"POSITION": 0, "TEXCOORD_0": 2, "NORMAL": 3}}}}
            ]}}]
        }}"#,
        pad_bin.len()
    );
    let pad_out = GlbCodec
        .import(&build_raw_glb(&pad_json, &pad_bin), &BTreeMap::new(), &ImportOptions::default())
        .expect("full-tuple dedup + normal padding");
    assert_eq!(pad_out.asset.geometry.positions.len(), 6, "different TEXCOORD_0 must not collapse");
    assert_eq!(pad_out.asset.geometry.normals.len(), 6, "missing NORMAL on prim 0 must be padded");
    assert_eq!(pad_out.asset.geometry.uv_channels[0][0], [0.0, 0.0]);
    assert_eq!(pad_out.asset.geometry.uv_channels[0][3], [0.5, 0.5]);

    // 5. Out-of-bounds joint index vs skeleton.joints.len() must fail validation.
    let mut skel_bin = bin[..36].to_vec();
    let j_off = skel_bin.len();
    for _ in 0..3 { for u in [5u16, 0, 0, 0] { skel_bin.extend_from_slice(&u.to_le_bytes()); } }
    let w_off = skel_bin.len();
    for _ in 0..3 { for f in [1.0f32, 0.0, 0.0, 0.0] { skel_bin.extend_from_slice(&f.to_le_bytes()); } }
    let bad_joint_json = format!(
        r#"{{
            "asset": {{"version": "2.0"}},
            "buffers": [{{"byteLength": {}}}],
            "bufferViews": [
                {{"buffer": 0, "byteOffset": 0, "byteLength": 36}},
                {{"buffer": 0, "byteOffset": {j_off}, "byteLength": 24}},
                {{"buffer": 0, "byteOffset": {w_off}, "byteLength": 48}}
            ],
            "accessors": [
                {{"bufferView": 0, "componentType": 5126, "count": 3, "type": "VEC3"}},
                {{"bufferView": 1, "componentType": 5123, "count": 3, "type": "VEC4"}},
                {{"bufferView": 2, "componentType": 5126, "count": 3, "type": "VEC4"}}
            ],
            "nodes": [{{"name": "root"}}],
            "skins": [{{"joints": [0]}}],
            "meshes": [{{"primitives": [{{"attributes": {{"POSITION": 0, "JOINTS_0": 1, "WEIGHTS_0": 2}}}}]}}]
        }}"#,
        skel_bin.len()
    );
    assert_eq!(
        GlbCodec
            .import(&build_raw_glb(&bad_joint_json, &skel_bin), &BTreeMap::new(), &ImportOptions::default())
            .unwrap_err()
            .code,
        CodecErrorCode::ValidationFailed
    );

    // 6. Export validates submesh start..end bounds without panicking.
    let mut bad_exp = AssetIR::new("bad_submesh");
    bad_exp.geometry.positions = vec![[0.0, 0.0, 0.0], [1.0, 0.0, 0.0], [0.0, 1.0, 0.0]];
    bad_exp.geometry.indices = vec![0, 1, 2];
    bad_exp.geometry.submeshes = vec![SubmeshIR {
        name: "oob".into(),
        material_index: 0,
        first_index: 10,
        index_count: 3,
        zone_bit: None,
    }];
    assert_eq!(
        GlbCodec.export(&bad_exp, &ExportOptions::default()).unwrap_err().code,
        CodecErrorCode::InvalidData
    );
}

#[test]
fn gltf_sidecar_amplification_capped_by_max_input_bytes_and_reserved_stem_prefixed() {
    use specula_asset_ir::codec::{AssetImporter, ExportOptions};
    use specula_asset_ir::ir::AssetIR;
    use specula_gltf::GltfCodec;

    // 1. Pass 4 #11: A tiny .gltf referencing one sidecar buffer many times must be charged
    //    against max_input_bytes so it cannot OOM-amplify.
    let sidecar_bytes = vec![0u8; 4096];
    let mut sidecars = BTreeMap::new();
    sidecars.insert("shared.bin".to_owned(), sidecar_bytes);
    let repeated_bufs = vec![r#"{"uri":"shared.bin","byteLength":4096}"#; 32].join(",");
    let gltf_json = format!(
        r#"{{"asset":{{"version":"2.0"}},"buffers":[{repeated_bufs}],"bufferViews":[],"accessors":[],"meshes":[]}}"#
    );
    let mut opts = ImportOptions::default();
    opts.limits.max_input_bytes = 32 * 1024; // 32 * 4096 = 128 KiB > 32 KiB
    let err = GltfCodec
        .import(gltf_json.as_bytes(), &sidecars, &opts)
        .unwrap_err();
    assert_eq!(err.code, CodecErrorCode::LimitExceeded, "{err}");

    // 2. Pass 4 #18: Exporting AssetIR with Windows reserved DOS device stems produces safe
    //    sidecar filenames accepted by CodecRegistry::export_checked / validate_sidecar_path.
    let mut reg = CodecRegistry::new();
    reg.register_exporter(Box::new(GltfCodec)).unwrap();
    reg.register_importer(Box::new(GltfCodec)).unwrap();
    for reserved in ["con", "NUL", "aux", "prn", "com1", "LPT9"] {
        let mut ir = AssetIR::new(reserved);
        ir.geometry.positions = vec![[0.0, 0.0, 0.0], [1.0, 0.0, 0.0], [0.0, 1.0, 0.0]];
        ir.geometry.indices = vec![0, 1, 2];
        let art = reg
            .export_checked("gltf", &ir, &ExportOptions::default())
            .unwrap_or_else(|e| panic!("reserved id '{reserved}' must export cleanly: {e}"));
        let expected_bin = format!("_{reserved}.bin");
        assert!(
            art.sidecars.contains_key(&expected_bin),
            "expected sidecar '{expected_bin}', got {:?}",
            art.sidecars.keys().collect::<Vec<_>>()
        );
        let imp = reg
            .import_checked("gltf", &art.primary_bytes, &art.sidecars, &ImportOptions::default())
            .unwrap_or_else(|e| panic!("reserved id '{reserved}' must roundtrip: {e}"));
        assert_eq!(imp.asset.id, reserved);
    }
}
