//! `std430` ABI verification tests comparing Rust `#[repr(C)]` GPU structs against
//! `.spesh` shader `Reflection` and `IrModule` `std430` layouts.

use crate::effects::{DecalPush, DecalRecord, MaterialRecord, ParticlePush, ParticleRecord};
use crate::idbuffer::{IdParams2d, IdPush};
use crate::overlay::OverlayRecord;
use crate::post::{PostPush, TonemapPush};
use crate::frame_plan::{DrawRecord, FrameData, GpuPointLight, PushConstants};
use crate::sprite::{ItemRecord, SpritePush};
use crate::terrain::{LayerRecord, TerrainRecord};
use specula_shader::ir::{IrBuffer, IrStruct, Reflection};
use specula_shader::resolve::DirLoader;
use specula_shader::{compile_source, CompileOptions, CompiledShader};
use std::collections::BTreeSet;
use std::mem::{offset_of, size_of};
use std::path::PathBuf;

fn shaders_dir() -> PathBuf {
    PathBuf::from(env!("CARGO_MANIFEST_DIR")).join("shaders")
}

fn compile_stage(file_name: &str) -> CompiledShader {
    let dir = shaders_dir();
    let path = dir.join(file_name);
    let src = std::fs::read_to_string(&path)
        .unwrap_or_else(|e| panic!("failed to read {}: {e}", path.display()));
    let loader = DirLoader::new(&dir);
    let opts = CompileOptions {
        features: BTreeSet::new(),
        emit_msl: false,
        validate_spirv: true,
    };
    compile_source(file_name, &src, &opts, &loader)
        .unwrap_or_else(|e| panic!("failed to compile {file_name}: {e}"))
}

fn find_struct<'a>(compiled: &'a CompiledShader, name: &str) -> &'a IrStruct {
    compiled
        .ir
        .structs
        .iter()
        .find(|s| s.name == name)
        .unwrap_or_else(|| panic!("struct `{name}` not found in {}", compiled.ir.file))
}

fn find_buffer<'a>(compiled: &'a CompiledShader, name: &str) -> &'a IrBuffer {
    compiled
        .ir
        .buffers
        .iter()
        .find(|b| b.name == name)
        .unwrap_or_else(|| panic!("buffer `{name}` not found in {}", compiled.ir.file))
}

fn assert_push_fields(refl: &Reflection, expected_size: usize, fields: &[(&str, usize)]) {
    assert_eq!(
        refl.push_size as usize, expected_size,
        "push size mismatch in {}",
        refl.file
    );
    for &(name, rust_offset) in fields {
        let f = refl
            .push_fields
            .iter()
            .find(|f| f.name == name)
            .unwrap_or_else(|| panic!("push field `{name}` not found in {}", refl.file));
        assert_eq!(
            f.offset as usize, rust_offset,
            "push field `{name}` offset mismatch in {}",
            refl.file
        );
    }
}

fn assert_struct_fields(s: &IrStruct, expected_size: usize, fields: &[(&str, usize)]) {
    let layout = s
        .layout
        .as_ref()
        .unwrap_or_else(|| panic!("struct `{}` has no std430 layout", s.name));
    assert_eq!(
        layout.size as usize, expected_size,
        "struct `{}` size mismatch",
        s.name
    );
    for &(name, rust_offset) in fields {
        let f = s
            .fields
            .iter()
            .find(|f| f.name == name)
            .unwrap_or_else(|| panic!("struct `{}` field `{name}` not found", s.name));
        assert_eq!(
            f.offset as usize, rust_offset,
            "struct `{}.{name}` offset mismatch",
            s.name
        );
    }
}

fn assert_buffer_fields(b: &IrBuffer, expected_size: usize, fields: &[(&str, usize)]) {
    assert!(!b.layout.has_runtime_array, "buffer `{}` has unsized tail", b.name);
    assert_eq!(
        b.layout.size as usize, expected_size,
        "buffer `{}` size mismatch",
        b.name
    );
    for &(name, rust_offset) in fields {
        let f = b
            .fields
            .iter()
            .find(|f| f.name == name)
            .unwrap_or_else(|| panic!("buffer `{}` field `{name}` not found", b.name));
        assert_eq!(
            f.offset as usize, rust_offset,
            "buffer `{}.{name}` offset mismatch",
            b.name
        );
    }
}

#[test]
fn render_structs_match_spesh_std430_abi() {
    let vert = compile_stage("mesh.vert.spesh");
    assert_push_fields(
        &vert.reflection,
        size_of::<PushConstants>(),
        &[
            ("frame", offset_of!(PushConstants, frame)),
            ("draws", offset_of!(PushConstants, draws)),
            ("material", offset_of!(PushConstants, material)),
            ("pass", offset_of!(PushConstants, pass)),
            ("bones", offset_of!(PushConstants, bones)),
        ],
    );

    let frag = compile_stage("mesh.frag.spesh");
    assert_push_fields(
        &frag.reflection,
        size_of::<PushConstants>(),
        &[
            ("frame", offset_of!(PushConstants, frame)),
            ("draws", offset_of!(PushConstants, draws)),
            ("material", offset_of!(PushConstants, material)),
            ("pass", offset_of!(PushConstants, pass)),
            ("bones", offset_of!(PushConstants, bones)),
        ],
    );

    let draw_s = find_struct(&frag, "Draw");
    assert_struct_fields(
        draw_s,
        size_of::<DrawRecord>(),
        &[
            ("model", offset_of!(DrawRecord, model)),
            ("color", offset_of!(DrawRecord, color)),
            ("color2", offset_of!(DrawRecord, color2)),
            ("params", offset_of!(DrawRecord, params)),
            ("ext", offset_of!(DrawRecord, ext)),
        ],
    );

    let light_s = find_struct(&frag, "PointLight");
    assert_struct_fields(
        light_s,
        size_of::<GpuPointLight>(),
        &[
            ("pos_range", offset_of!(GpuPointLight, pos_range)),
            ("color", offset_of!(GpuPointLight, color)),
        ],
    );

    let frame_b = find_buffer(&frag, "Frame");
    assert_buffer_fields(
        frame_b,
        size_of::<FrameData>(),
        &[
            ("view_proj", offset_of!(FrameData, view_proj)),
            ("camera_time", offset_of!(FrameData, camera_time)),
            ("sun_dir", offset_of!(FrameData, sun_dir)),
            ("sun_color", offset_of!(FrameData, sun_color)),
            ("ambient", offset_of!(FrameData, ambient)),
            ("sky", offset_of!(FrameData, sky)),
            ("viewport", offset_of!(FrameData, viewport)),
            ("lights", offset_of!(FrameData, lights)),
            ("inv_view_proj", offset_of!(FrameData, inv_view_proj)),
            ("shadow_mats", offset_of!(FrameData, shadow_mats)),
            ("shadow_params", offset_of!(FrameData, shadow_params)),
            ("shadow_texel", offset_of!(FrameData, shadow_texel)),
            ("shadow_axis", offset_of!(FrameData, shadow_axis)),
            ("shadow_fade", offset_of!(FrameData, shadow_fade)),
            ("fog_color", offset_of!(FrameData, fog_color)),
            ("fog_params", offset_of!(FrameData, fog_params)),
            ("sky_zenith", offset_of!(FrameData, sky_zenith)),
            ("sky_horizon", offset_of!(FrameData, sky_horizon)),
            ("sky_ground", offset_of!(FrameData, sky_ground)),
            ("sky_params", offset_of!(FrameData, sky_params)),
            ("wind", offset_of!(FrameData, wind)),
            ("foliage", offset_of!(FrameData, foliage)),
            ("gi_params", offset_of!(FrameData, gi_params)),
            ("gi_data", offset_of!(FrameData, gi_address)),
            ("gi_draws", offset_of!(FrameData, gi_draws)),
        ],
    );
}

#[test]
fn post_structs_match_spesh_std430_abi() {
    let fxaa = compile_stage("fxaa.frag.spesh");
    assert_push_fields(
        &fxaa.reflection,
        size_of::<PostPush>(),
        &[
            ("frame", offset_of!(PostPush, frame)),
            ("src", offset_of!(PostPush, src)),
            ("src2", offset_of!(PostPush, src2)),
            ("texel", offset_of!(PostPush, texel)),
            ("mode", offset_of!(PostPush, mode)),
            ("pad", offset_of!(PostPush, pad)),
            ("params", offset_of!(PostPush, params)),
        ],
    );

    let comp = compile_stage("composite.frag.spesh");
    let grade_base = offset_of!(TonemapPush, grade);
    let pad_base = offset_of!(TonemapPush, pad);
    assert_push_fields(
        &comp.reflection,
        size_of::<TonemapPush>(),
        &[
            ("frame", offset_of!(TonemapPush, frame)),
            ("src", offset_of!(TonemapPush, src)),
            ("src2", offset_of!(TonemapPush, src2)),
            ("texel", offset_of!(TonemapPush, texel)),
            ("steps", offset_of!(TonemapPush, steps)),
            ("lut", offset_of!(TonemapPush, lut)),
            ("ao", offset_of!(TonemapPush, ao)),
            ("bloom", offset_of!(TonemapPush, bloom_intensity)),
            ("pad0", pad_base),
            ("pad1", pad_base + 4),
            ("balance", grade_base),
            ("lift", grade_base + 16),
            ("gamma", grade_base + 32),
            ("gain", grade_base + 48),
            ("fx", grade_base + 64),
        ],
    );
}

#[test]
fn sprite_structs_match_spesh_std430_abi() {
    let sprite = compile_stage("sprite.vert.spesh");
    assert_push_fields(
        &sprite.reflection,
        size_of::<SpritePush>(),
        &[
            ("frame", offset_of!(SpritePush, frame)),
            ("items", offset_of!(SpritePush, items)),
            ("pass", offset_of!(SpritePush, pass)),
            ("mode", offset_of!(SpritePush, mode)),
            ("cam_pos", offset_of!(SpritePush, cam_pos)),
            ("cam_right", offset_of!(SpritePush, cam_right)),
            ("cam_up", offset_of!(SpritePush, cam_up)),
            ("cam_forward", offset_of!(SpritePush, cam_forward)),
        ],
    );

    let item_s = find_struct(&sprite, "Item");
    assert_struct_fields(
        item_s,
        size_of::<ItemRecord>(),
        &[
            ("tint", offset_of!(ItemRecord, tint)),
            ("v1", offset_of!(ItemRecord, v1)),
            ("v2", offset_of!(ItemRecord, v2)),
            ("v3", offset_of!(ItemRecord, v3)),
            ("v4", offset_of!(ItemRecord, v4)),
            ("v5", offset_of!(ItemRecord, v5)),
            ("info", offset_of!(ItemRecord, info)),
        ],
    );
}

#[test]
fn overlay_structs_match_spesh_std430_abi() {
    let overlay = compile_stage("overlay.vert.spesh");
    // Overlay pass reuses `render::PushConstants` (quads in `draws`'s slot, without `bones`).
    assert!(
        overlay.reflection.push_size as usize <= size_of::<PushConstants>(),
        "overlay push size {} exceeds PushConstants {}",
        overlay.reflection.push_size,
        size_of::<PushConstants>()
    );
    assert_push_fields(
        &overlay.reflection,
        overlay.reflection.push_size as usize,
        &[
            ("frame", offset_of!(PushConstants, frame)),
            ("quads", offset_of!(PushConstants, draws)),
            ("material", offset_of!(PushConstants, material)),
            ("pass", offset_of!(PushConstants, pass)),
        ],
    );

    let quad_s = find_struct(&overlay, "Quad");
    assert_struct_fields(
        quad_s,
        size_of::<OverlayRecord>(),
        &[
            ("rect", offset_of!(OverlayRecord, rect)),
            ("uv", offset_of!(OverlayRecord, uv)),
            ("color", offset_of!(OverlayRecord, color)),
            ("color2", offset_of!(OverlayRecord, color2)),
            ("border0", offset_of!(OverlayRecord, border0)),
            ("border1", offset_of!(OverlayRecord, border1)),
            ("params", offset_of!(OverlayRecord, params)),
            ("clip", offset_of!(OverlayRecord, clip)),
            ("info", offset_of!(OverlayRecord, info)),
        ],
    );
}

#[test]
fn idbuffer_structs_match_spesh_std430_abi() {
    let ids = compile_stage("ids.vert.spesh");
    assert_push_fields(
        &ids.reflection,
        size_of::<IdPush>(),
        &[
            ("frame", offset_of!(IdPush, frame)),
            ("draws", offset_of!(IdPush, draws)),
            ("ids", offset_of!(IdPush, ids)),
            ("stats", offset_of!(IdPush, stats)),
            ("seen", offset_of!(IdPush, seen)),
            ("faces", offset_of!(IdPush, faces)),
            ("width", offset_of!(IdPush, width)),
            ("epoch", offset_of!(IdPush, epoch)),
            ("height", offset_of!(IdPush, height)),
            ("bones", offset_of!(IdPush, bones)),
            ("seq_at", offset_of!(IdPush, seq_at)),
            ("cover", offset_of!(IdPush, cover)),
        ],
    );

    let ids_sprite = compile_stage("ids_sprite.vert.spesh");
    assert_push_fields(
        &ids_sprite.reflection,
        size_of::<SpritePush>(),
        &[
            ("frame", offset_of!(SpritePush, frame)),
            ("items", offset_of!(SpritePush, items)),
            ("pass", offset_of!(SpritePush, pass)),
            ("mode", offset_of!(SpritePush, mode)),
            ("idp", offset_of!(SpritePush, pad)),
            ("cam_pos", offset_of!(SpritePush, cam_pos)),
            ("cam_right", offset_of!(SpritePush, cam_right)),
            ("cam_up", offset_of!(SpritePush, cam_up)),
            ("cam_forward", offset_of!(SpritePush, cam_forward)),
        ],
    );

    let idp_b = find_buffer(&ids_sprite, "IdParams");
    assert_buffer_fields(
        idp_b,
        size_of::<IdParams2d>(),
        &[
            ("ids", offset_of!(IdParams2d, ids)),
            ("stats", offset_of!(IdParams2d, stats)),
            ("seen", offset_of!(IdParams2d, seen)),
            ("width", offset_of!(IdParams2d, width)),
            ("epoch", offset_of!(IdParams2d, epoch)),
            ("height", offset_of!(IdParams2d, height)),
            ("seq_at", offset_of!(IdParams2d, seq_at)),
            ("cover", offset_of!(IdParams2d, cover)),
            ("pad", offset_of!(IdParams2d, pad)),
        ],
    );
}

#[test]
fn effects_structs_match_spesh_std430_abi() {
    let particle = compile_stage("particle.vert.spesh");
    assert_push_fields(
        &particle.reflection,
        size_of::<ParticlePush>(),
        &[
            ("frame", offset_of!(ParticlePush, frame)),
            ("particles", offset_of!(ParticlePush, particles)),
            ("materials", offset_of!(ParticlePush, materials)),
            ("depth", offset_of!(ParticlePush, depth)),
            ("mode", offset_of!(ParticlePush, mode)),
            ("cam_pos", offset_of!(ParticlePush, cam_pos)),
            ("cam_right", offset_of!(ParticlePush, cam_right)),
            ("cam_up", offset_of!(ParticlePush, cam_up)),
            ("cam_forward", offset_of!(ParticlePush, cam_forward)),
        ],
    );

    let particle_s = find_struct(&particle, "ParticleRec");
    assert_struct_fields(
        particle_s,
        size_of::<ParticleRecord>(),
        &[
            ("a", offset_of!(ParticleRecord, a)),
            ("b", offset_of!(ParticleRecord, b)),
            ("c", offset_of!(ParticleRecord, c)),
        ],
    );

    let mat_s = find_struct(&particle, "MaterialRec");
    assert_struct_fields(
        mat_s,
        size_of::<MaterialRecord>(),
        &[
            ("info", offset_of!(MaterialRecord, info)),
            ("params", offset_of!(MaterialRecord, params)),
        ],
    );

    let decal = compile_stage("decal.vert.spesh");
    assert_push_fields(
        &decal.reflection,
        size_of::<DecalPush>(),
        &[
            ("frame", offset_of!(DecalPush, frame)),
            ("decals", offset_of!(DecalPush, decals)),
            ("depth", offset_of!(DecalPush, depth)),
            ("mode", offset_of!(DecalPush, mode)),
            ("cam_pos", offset_of!(DecalPush, cam_pos)),
        ],
    );

    let decal_s = find_struct(&decal, "DecalRec");
    assert_struct_fields(
        decal_s,
        size_of::<DecalRecord>(),
        &[
            ("model", offset_of!(DecalRecord, model)),
            ("inv", offset_of!(DecalRecord, inv)),
            ("up", offset_of!(DecalRecord, up)),
            ("color", offset_of!(DecalRecord, color)),
            ("uv", offset_of!(DecalRecord, uv)),
            ("params", offset_of!(DecalRecord, params)),
            ("info", offset_of!(DecalRecord, info)),
        ],
    );
}

#[test]
fn terrain_structs_match_spesh_std430_abi() {
    let terrain = compile_stage("terrain.vert.spesh");
    assert_push_fields(
        &terrain.reflection,
        size_of::<PushConstants>(),
        &[
            ("frame", offset_of!(PushConstants, frame)),
            ("draws", offset_of!(PushConstants, draws)),
            ("material", offset_of!(PushConstants, material)),
            ("pass", offset_of!(PushConstants, pass)),
            ("terrains", offset_of!(PushConstants, bones)),
        ],
    );

    let layer_s = find_struct(&terrain, "TerrainLayer");
    assert_struct_fields(
        layer_s,
        size_of::<LayerRecord>(),
        &[
            ("tint_rough", offset_of!(LayerRecord, tint_rough)),
            ("params", offset_of!(LayerRecord, params)),
            ("tex", offset_of!(LayerRecord, tex)),
        ],
    );

    let terrain_s = find_struct(&terrain, "Terrain");
    assert_struct_fields(
        terrain_s,
        size_of::<TerrainRecord>(),
        &[
            ("grid", offset_of!(TerrainRecord, grid)),
            ("size", offset_of!(TerrainRecord, size)),
            ("more", offset_of!(TerrainRecord, more)),
            ("look", offset_of!(TerrainRecord, look)),
            ("layers", offset_of!(TerrainRecord, layers)),
        ],
    );
}

#[test]
fn hair_shaders_match_spesh_std430_abi() {
    for stage in ["hair.frag.spesh", "hair_tex.frag.spesh"] {
        let frag = compile_stage(stage);
        assert_push_fields(
            &frag.reflection,
            size_of::<PushConstants>(),
            &[
                ("frame", offset_of!(PushConstants, frame)),
                ("draws", offset_of!(PushConstants, draws)),
                ("material", offset_of!(PushConstants, material)),
                ("pass", offset_of!(PushConstants, pass)),
                ("bones", offset_of!(PushConstants, bones)),
            ],
        );
        let draw_s = find_struct(&frag, "Draw");
        assert_struct_fields(
            draw_s,
            size_of::<DrawRecord>(),
            &[
                ("model", offset_of!(DrawRecord, model)),
                ("color", offset_of!(DrawRecord, color)),
                ("color2", offset_of!(DrawRecord, color2)),
                ("params", offset_of!(DrawRecord, params)),
                ("ext", offset_of!(DrawRecord, ext)),
            ],
        );
        let frame_b = find_buffer(&frag, "Frame");
        assert_buffer_fields(
            frame_b,
            size_of::<FrameData>(),
            &[
                ("view_proj", offset_of!(FrameData, view_proj)),
                ("camera_time", offset_of!(FrameData, camera_time)),
                ("sun_dir", offset_of!(FrameData, sun_dir)),
                ("sun_color", offset_of!(FrameData, sun_color)),
                ("ambient", offset_of!(FrameData, ambient)),
                ("lights", offset_of!(FrameData, lights)),
                ("gi_data", offset_of!(FrameData, gi_address)),
                ("gi_draws", offset_of!(FrameData, gi_draws)),
            ],
        );
        if stage == "hair_tex.frag.spesh" {
            assert!(
                !frag.spirv_summary.interface_locations.contains(&4),
                "hair_tex.frag must never declare Location 4 (v_tint)"
            );
        }
    }
}

/// Skin (Part 11c): the `ext.w` flags the mesh stages read match the CPU packer's, and the
/// textured mesh stages (which now read the ORM AO red channel) still never touch `v_tint`.
#[test]
fn skin_flags_match_and_textured_mesh_stages_skip_v_tint() {
    use crate::frame_plan::{EXT_ALPHA_MASK, EXT_EMISSIVE_COLOR, EXT_ORM_AO, EXT_SKIN_SSS, EXT_WIND, EXT_WIND_PAINTED};
    let frame = std::fs::read_to_string(shaders_dir().join("frame.spesh")).unwrap();
    for (name, value) in [
        ("EXT_ALPHA_MASK", EXT_ALPHA_MASK),
        ("EXT_EMISSIVE_COLOR", EXT_EMISSIVE_COLOR),
        ("EXT_WIND", EXT_WIND),
        ("EXT_WIND_PAINTED", EXT_WIND_PAINTED),
        ("EXT_SKIN_SSS", EXT_SKIN_SSS),
        ("EXT_ORM_AO", EXT_ORM_AO),
    ] {
        let line = format!("const {name}: u32 = {value}u;");
        assert!(frame.contains(&line), "frame.spesh must declare `{line}`");
    }
    assert_eq!(EXT_SKIN_SSS & (EXT_ALPHA_MASK | EXT_EMISSIVE_COLOR | EXT_WIND | EXT_WIND_PAINTED | crate::frame_plan::EXT_HAIR), 0);
    assert_eq!(EXT_ORM_AO & (EXT_SKIN_SSS | 0xff00), 0, "flags stay below the alpha cutoff byte");
    for stage in ["mesh_tex.frag.spesh", "mesh_tex_form.frag.spesh"] {
        let frag = compile_stage(stage);
        assert!(!frag.spirv_summary.interface_locations.contains(&4), "{stage} must never declare Location 4 (v_tint)");
    }
    let untextured = compile_stage("mesh.frag.spesh");
    assert!(untextured.spirv_summary.interface_locations.contains(&4), "the untextured stage still reads v_tint");
}
