//! M0/M3 Shader Parity Harness: deterministic offscreen (and window flash-watch) scenes
//! covering all 58 shader stages in `crates/specula-gpu/src/render.rs::SHADERS`.
//!
//! Modes (via `SPECULA_PARITY_MODE`):
//! - `capture`: renders all scenes and writes `<scene>.rgba8`, `<scene>.ids.json`, and
//!   `manifest.json` under `SPECULA_PARITY_BASELINE_DIR` (default: `target/shader-parity-baseline`).
//! - `verify`: renders all scenes and asserts exact `IdImage` / `IdCounts` parity and
//!   `|new_ch - base_ch| <= 1` for every RGBA8 pixel in every scene, with zero Vulkan validation errors.
//! - unset: runs `verify` if `<baseline_dir>/manifest.json` exists, otherwise skips cleanly.

mod common;

use common::*;
use specula_core::checksum::crc32;
use specula_core::json::Json;
use specula_gpu::terrain::{self, HeightTree, Selection};
use specula_gpu::vector::{fill, stroke, LineCap, LineJoin, Path as VectorPath, ShapeMesh, StrokeStyle};
use specula_gpu::{
    f16_bits, AdapterPreference, Decal, DecalMode, Draw2d, DrawItem, Effects, Environment, FlashGrid, FormView, FrameDesc, GiFrame, GiQuality,
    GiView, GiVolume, GlyphInstance, Gpu, GpuOptions, GradingSettings, IdCounts, IdCoverage, IdImage, Material, MaterialExt, MaterialTextures, MeshId,
    MeshStreams, OverlayKind, OverlayQuad, Particle, ParticleMaterial, PointLight, Severity, ShapeDraw, SkinVertex, Sprite, SpriteBlend, SsaoSettings,
    Surface, TerrainLayer, TerrainMaterial, TextFrame, TextRun, TextureFilter, TextureFormat, TextureId, TextureSampler, TextureWrap, TileCell,
    TileChunk, TileGrid, Validation, Vertex, WaterStyle, Wind, WindSettings,
};
use specula_text::{layout, slug, Bundled, SlugStore, TextStyle};
use std::collections::BTreeSet;
use std::path::{Path, PathBuf};

const EXPECTED_STAGES: [&str; 58] = [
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
];

#[derive(Clone, Copy, PartialEq, Eq)]
enum Mode {
    Capture,
    Verify,
}

fn baseline_dir() -> PathBuf {
    std::env::var_os("SPECULA_PARITY_BASELINE_DIR")
        .map(PathBuf::from)
        .unwrap_or_else(|| Path::new(env!("CARGO_MANIFEST_DIR")).join("../../target/shader-parity-baseline"))
}

fn resolve_mode(dir: &Path) -> Option<Mode> {
    match std::env::var("SPECULA_PARITY_MODE") {
        Ok(val) => match val.trim().to_ascii_lowercase().as_str() {
            "capture" => Some(Mode::Capture),
            "verify" => Some(Mode::Verify),
            "" => {
                if dir.join("manifest.json").exists() {
                    Some(Mode::Verify)
                } else {
                    None
                }
            }
            other => panic!("unknown SPECULA_PARITY_MODE={other:?}; expected 'capture' or 'verify'"),
        },
        Err(std::env::VarError::NotPresent) => {
            if dir.join("manifest.json").exists() {
                Some(Mode::Verify)
            } else {
                None
            }
        }
        Err(std::env::VarError::NotUnicode(_)) => panic!("SPECULA_PARITY_MODE is not valid UTF-8"),
    }
}

struct SceneOutput {
    id: &'static str,
    width: u32,
    height: u32,
    rgba: Vec<u8>,
    ids: Option<(IdImage, IdCounts)>,
    flash: Option<FlashGrid>,
    stages: &'static [&'static str],
    skipped: Option<String>,
}

fn scale3(s: V3, t: V3) -> [f32; 16] {
    let mut m = IDENTITY;
    m[0] = s[0];
    m[5] = s[1];
    m[10] = s[2];
    m[12] = t[0];
    m[13] = t[1];
    m[14] = t[2];
    m
}

fn rotation_z(radians: f32) -> [f32; 16] {
    let (s, c) = radians.sin_cos();
    [c, s, 0.0, 0.0, -s, c, 0.0, 0.0, 0.0, 0.0, 1.0, 0.0, 0.0, 0.0, 0.0, 1.0]
}

fn quad_mesh() -> (Vec<Vertex>, Vec<u32>, Vec<[f32; 2]>) {
    let n = [0.0, 1.0, 0.0];
    let pos = [[-0.5, 0.0, 0.5], [0.5, 0.0, 0.5], [0.5, 0.0, -0.5], [-0.5, 0.0, -0.5]];
    let uvs = vec![[0.0, 1.0], [1.0, 1.0], [1.0, 0.0], [0.0, 0.0]];
    let verts = pos.map(|p| Vertex::new(p, n)).to_vec();
    (verts, vec![0, 1, 2, 0, 2, 3], uvs)
}

fn bar_mesh() -> (Vec<Vertex>, Vec<u32>, Vec<SkinVertex>, Vec<[f32; 2]>) {
    let (mut vertices, mut skin, mut indices, mut uvs) = (Vec::new(), Vec::new(), Vec::new(), Vec::new());
    let corners = [[-0.25, -0.25], [0.25, -0.25], [0.25, 0.25], [-0.25, 0.25]];
    let rings = 13;
    for side in 0..4 {
        let (a, b) = (corners[side], corners[(side + 1) % 4]);
        let n = normalize([a[0] + b[0], 0.0, a[1] + b[1]]);
        let base = vertices.len() as u32;
        for r in 0..rings {
            let y = r as f32 * 2.0 / (rings - 1) as f32;
            let w1 = (((y - 0.85) / 0.3).clamp(0.0, 1.0) * 255.0).round() as u8;
            for (k, c) in [a, b].into_iter().enumerate() {
                vertices.push(Vertex::new([c[0], y, c[1]], n));
                skin.push(SkinVertex { joints: [0, 1, 0, 0], weights: [255 - w1, w1, 0, 0] });
                uvs.push([k as f32, 1.0 - y / 2.0]);
            }
        }
        for r in 0..rings as u32 - 1 {
            let i = base + r * 2;
            indices.extend_from_slice(&[i, i + 1, i + 3, i, i + 3, i + 2]);
        }
    }
    (vertices, indices, skin, uvs)
}

fn uv_cube_mesh() -> (Vec<Vertex>, Vec<u32>, Vec<[f32; 2]>) {
    let faces: [(V3, V3, V3); 6] = [
        ([1.0, 0.0, 0.0], [0.0, 0.0, -1.0], [0.0, 1.0, 0.0]),
        ([-1.0, 0.0, 0.0], [0.0, 0.0, 1.0], [0.0, 1.0, 0.0]),
        ([0.0, 1.0, 0.0], [1.0, 0.0, 0.0], [0.0, 0.0, -1.0]),
        ([0.0, -1.0, 0.0], [1.0, 0.0, 0.0], [0.0, 0.0, 1.0]),
        ([0.0, 0.0, 1.0], [1.0, 0.0, 0.0], [0.0, 1.0, 0.0]),
        ([0.0, 0.0, -1.0], [-1.0, 0.0, 0.0], [0.0, 1.0, 0.0]),
    ];
    let mut vertices = Vec::new();
    let mut indices = Vec::new();
    let mut uvs = Vec::new();
    let corner_uv = [[0.0, 1.0], [1.0, 1.0], [1.0, 0.0], [0.0, 0.0]];
    for (n, u, v) in faces {
        let base = vertices.len() as u32;
        for (idx, (su, sv)) in [(-1.0, -1.0), (1.0, -1.0), (1.0, 1.0), (-1.0, 1.0)].into_iter().enumerate() {
            let p = |k: usize| 0.5 * (n[k] + su * u[k] + sv * v[k]);
            vertices.push(Vertex::new([p(0), p(1), p(2)], n));
            uvs.push(corner_uv[idx]);
        }
        indices.extend_from_slice(&[base, base + 1, base + 2, base, base + 2, base + 3]);
    }
    (vertices, indices, uvs)
}

fn bone_palette(angle: f32) -> [[f32; 16]; 2] {
    [IDENTITY, mul(&mul(&translation([0.0, 1.0, 0.0]), &rotation_z(angle)), &translation([0.0, -1.0, 0.0]))]
}

fn h2(a: f32, b: f32) -> u32 {
    u32::from(f16_bits(a)) | (u32::from(f16_bits(b)) << 16)
}

fn probe(c0: [f32; 3], c1: [f32; 3], mask: u64) -> [u32; 12] {
    [
        h2(c0[0], c0[1]),
        h2(c0[2], c1[0]),
        h2(c1[1], c1[2]),
        0,
        0,
        0,
        h2(0.0, 0.0),
        h2(0.0, 1.0),
        mask as u32,
        (mask >> 32) as u32,
        u32::MAX,
        0x00ff_ffff,
    ]
}

fn identity_lut_16() -> Vec<u8> {
    let n = 16u32;
    let mut out = Vec::with_capacity((n * n * n * 4) as usize);
    let v = |i: u32| ((i as f32 / (n - 1) as f32) * 255.0).round() as u8;
    for g in 0..n {
        for b in 0..n {
            for r in 0..n {
                out.extend_from_slice(&[v(r), v(g), v(b), 255]);
            }
        }
    }
    out
}

fn f16_to_f32(bits: u16) -> f32 {
    let sign = ((bits >> 15) & 1) as u32;
    let exp = ((bits >> 10) & 0x1f) as u32;
    let mant = (bits & 0x3ff) as u32;
    let f_bits = if exp == 0 {
        if mant == 0 {
            sign << 31
        } else {
            let mut m = mant;
            let mut e = 127 - 14;
            while (m & 0x400) == 0 {
                m <<= 1;
                e -= 1;
            }
            m &= 0x3ff;
            (sign << 31) | (e << 23) | (m << 13)
        }
    } else if exp == 31 {
        (sign << 31) | (0xff << 23) | (mant << 13)
    } else {
        (sign << 31) | ((exp + 127 - 15) << 23) | (mant << 13)
    };
    f32::from_bits(f_bits)
}

struct SharedAssets {
    cube: MeshId,
    ground: MeshId,
    bar_skin: MeshId,
    cube_tex: MeshId,
    bar_skin_tex: MeshId,
    shape_mesh: MeshId,
    albedo_mask_tex: TextureId,
    normal_tex: TextureId,
    mr_tex: TextureId,
    emissive_tex: TextureId,
    sprite_tex: TextureId,
    tileset_tex: TextureId,
    tile_cells_tex: TextureId,
    particle_tex: TextureId,
    lut_tex: TextureId,
    overlay_alpha_tex: TextureId,
    terrain_mat: TerrainMaterial,
    terrain_tree: HeightTree,
    gi_probes: Vec<[u32; 12]>,
    slug_store: SlugStore,
    glyphs: Vec<GlyphInstance>,
    glyph_rect: [f32; 4],
}

impl SharedAssets {
    fn new(gpu: &mut Gpu) -> Self {
        let (cv, ci) = cube();
        let cube = gpu.upload_mesh(&cv, &ci).unwrap();
        let (qv, qi, _) = quad_mesh();
        let ground = gpu.upload_mesh(&qv, &qi).unwrap();

        let (bv, bi, bskin, buv) = bar_mesh();
        let bar_skin = gpu.upload_mesh_with(&bv, &bi, &MeshStreams { skin: Some(&bskin), ..Default::default() }).unwrap();
        let bar_skin_tex = gpu
            .upload_mesh_with(&bv, &bi, &MeshStreams { skin: Some(&bskin), uvs: Some(&buv), ..Default::default() })
            .unwrap();

        let (ucv, uci, uuv) = uv_cube_mesh();
        let cube_tex = gpu.upload_mesh_with(&ucv, &uci, &MeshStreams { uvs: Some(&uuv), ..Default::default() }).unwrap();

        // Vector shape: concave L + circle hole + stroke.
        let mut sm = ShapeMesh::default();
        let l = VectorPath::polygon(&[[-1.2, -1.0], [1.2, -1.0], [1.2, -0.3], [-0.3, -0.3], [-0.3, 1.0], [-1.2, 1.0]]);
        fill(&l.flatten(0.02).unwrap(), [220, 110, 45, 255], true, &mut sm).unwrap();
        let mut ring = VectorPath::rect(0.0, 0.0, 1.2, 1.2);
        ring.cmds.extend(VectorPath::circle([0.6, 0.6], 0.35).cmds);
        fill(&ring.flatten(0.01).unwrap(), [60, 190, 240, 220], true, &mut sm).unwrap();
        let style = StrokeStyle { width: 0.08, color: [255, 255, 255, 255], join: LineJoin::Round, cap: LineCap::Round };
        stroke(&VectorPath::polyline(&[[-1.0, 1.1], [1.0, 1.1]]).flatten(0.02).unwrap(), &style, 0.02, true, &mut sm).unwrap();
        let shape_mesh = gpu.upload_mesh(&sm.vertices, &sm.indices).unwrap();

        // Textures: 16x16 alpha-masked checker albedo, flat+wave normal map, MR, emissive.
        let mut albedo_px = Vec::with_capacity(16 * 16 * 4);
        let mut normal_px = Vec::with_capacity(16 * 16 * 4);
        let mut mr_px = Vec::with_capacity(16 * 16 * 4);
        let mut emissive_px = Vec::with_capacity(16 * 16 * 4);
        for y in 0..16u32 {
            for x in 0..16u32 {
                let hole = (x / 4 + y / 4) % 2 == 1 && x % 4 >= 1 && x % 4 <= 2;
                let a = if hole { 40 } else { 255 };
                let checker = ((x / 4) ^ (y / 4)) & 1 == 0;
                albedo_px.extend_from_slice(&if checker { [230, 180, 90, a] } else { [90, 150, 220, a] });
                let nx = if x < 8 { 160 } else { 96 };
                normal_px.extend_from_slice(&[nx, 128, 240, 255]);
                mr_px.extend_from_slice(&[0, if checker { 80 } else { 200 }, if checker { 220 } else { 20 }, 255]);
                emissive_px.extend_from_slice(&if x % 8 == 0 { [200, 120, 40, 255] } else { [10, 20, 30, 255] });
            }
        }
        let sampler = TextureSampler::default();
        let albedo_mask_tex = gpu.upload_material_texture(16, 16, TextureFormat::Rgba8Srgb, &albedo_px, sampler).unwrap();
        let normal_tex = gpu.upload_material_texture(16, 16, TextureFormat::Rgba8Unorm, &normal_px, sampler).unwrap();
        let mr_tex = gpu.upload_material_texture(16, 16, TextureFormat::Rgba8Unorm, &mr_px, sampler).unwrap();
        let emissive_tex = gpu.upload_material_texture(16, 16, TextureFormat::Rgba8Srgb, &emissive_px, sampler).unwrap();

        // Sprite texture: 8x8 with transparent border & distinct quadrants.
        let mut sprite_px = Vec::with_capacity(8 * 8 * 4);
        for y in 0..8u32 {
            for x in 0..8u32 {
                let a = if x < 2 { 0 } else { 255 };
                let c = match (x >= 4, y >= 4) {
                    (false, false) => [240, 60, 60, a],
                    (true, false) => [60, 240, 80, a],
                    (false, true) => [60, 100, 240, a],
                    (true, true) => [240, 220, 60, a],
                };
                sprite_px.extend_from_slice(&c);
            }
        }
        let sprite_tex = gpu.upload_texture(8, 8, TextureFormat::Rgba8Srgb, &sprite_px).unwrap();

        // Tileset (16x16 = 2x2 tiles of 8x8) & 4x2 TileGrid.
        let tile_cols = [[220, 70, 70, 255], [70, 200, 90, 255], [70, 120, 230, 255], [230, 200, 60, 255]];
        let mut ts_px = Vec::with_capacity(16 * 16 * 4);
        for y in 0..16u32 {
            for x in 0..16u32 {
                let t = ((y / 8) * 2 + x / 8) as usize;
                if x % 8 == 0 && y % 8 == 0 {
                    ts_px.extend_from_slice(&[255, 255, 255, 255]);
                } else {
                    ts_px.extend_from_slice(&tile_cols[t]);
                }
            }
        }
        let tileset_tex = gpu.upload_texture(16, 16, TextureFormat::Rgba8Srgb, &ts_px).unwrap();
        let mut grid = TileGrid::new(4, 2);
        grid.set(0, 0, TileCell::new(1));
        grid.set(1, 0, TileCell::new(1).rotated_cw(1));
        grid.set(2, 0, TileCell::animated(2, 3, 30));
        grid.set(3, 0, TileCell::new(4));
        grid.set(0, 1, TileCell::new(3));
        grid.set(1, 1, TileCell::new(2));
        let tile_cells_tex = gpu.upload_texture(4, 2, TextureFormat::Rgba8Unorm, &grid.encode()).unwrap();

        // Soft circular particle texture.
        let mut part_px = Vec::with_capacity(16 * 16 * 4);
        for y in 0..16u32 {
            for x in 0..16u32 {
                let dx = (x as f32 + 0.5) / 8.0 - 1.0;
                let dy = (y as f32 + 0.5) / 8.0 - 1.0;
                let a = (1.0 - (dx * dx + dy * dy)).max(0.0);
                part_px.extend_from_slice(&[255, 255, 255, (a * a * 255.0).round() as u8]);
            }
        }
        let particle_tex = gpu.upload_texture(16, 16, TextureFormat::Rgba8Srgb, &part_px).unwrap();
        let lut_tex = gpu.upload_texture(16 * 16, 16, TextureFormat::Rgba8Unorm, &identity_lut_16()).unwrap();
        let overlay_alpha_tex = gpu.upload_texture(4, 4, TextureFormat::R8, &[255, 200, 140, 80, 200, 255, 200, 140, 140, 200, 255, 200, 80, 140, 200, 255]).unwrap();

        // 65x65 Terrain around a basin.
        let side = 65u32;
        let mut heights = Vec::with_capacity((side * side) as usize);
        for j in 0..side {
            for i in 0..side {
                let (x, z) = (i as f32 - 32.0, j as f32 - 32.0);
                let r = (x * x + z * z).sqrt();
                let basin = -2.8 * (1.0 - (r / 12.0).min(1.0)).powi(2);
                let hills = 2.0 * (x * 0.14).sin() * (z * 0.12).cos() + 3.5 * ((r - 20.0) / 14.0).max(0.0).powi(2);
                heights.push(basin + hills * (r / 16.0).min(1.0));
            }
        }
        let cell = [1.0, 1.0];
        let clamp = TextureSampler { wrap_u: TextureWrap::ClampToEdge, wrap_v: TextureWrap::ClampToEdge, anisotropy: false, ..Default::default() };
        let h_tex = gpu.upload_texture(side, side, TextureFormat::Rgba8Unorm, &terrain::height_texels(&heights)).unwrap();
        let n_raw = terrain::normal_texels(&heights, side, side, cell);
        let n_mips = specula_gpu::generate_mips(side, side, TextureFormat::Rgba8Unorm, &n_raw).unwrap();
        let n_refs: Vec<&[u8]> = n_mips.iter().map(Vec::as_slice).collect();
        let n_tex = gpu.upload_texture_levels(side, side, TextureFormat::Rgba8Unorm, &n_refs, clamp).unwrap();
        let splat: Vec<u8> = n_raw
            .chunks(4)
            .flat_map(|t| {
                let up = t[1] as f32 / 255.0 * 2.0 - 1.0;
                let rock = ((0.96 - up) * 10.0).clamp(0.0, 1.0);
                let r = (rock * 255.0).round() as u8;
                [255 - r, r, 0, 0]
            })
            .collect();
        let s_mips = specula_gpu::generate_mips(side, side, TextureFormat::Rgba8Unorm, &splat).unwrap();
        let s_refs: Vec<&[u8]> = s_mips.iter().map(Vec::as_slice).collect();
        let s_tex = gpu.upload_texture_levels(side, side, TextureFormat::Rgba8Unorm, &s_refs, clamp).unwrap();
        let mut layers = [TerrainLayer::default(); 4];
        layers[0] = TerrainLayer { tint: [0.25, 0.44, 0.22], ..Default::default() };
        layers[1] = TerrainLayer { tint: [0.46, 0.43, 0.40], roughness: 0.8, ..Default::default() };
        let terrain_mat = TerrainMaterial { columns: side, rows: side, cell, heights: h_tex, normals: n_tex, splat: s_tex, layers, layer_count: 2, grain: 0.4 };
        let terrain_tree = HeightTree::new(&heights, side, side).unwrap();

        // GI 3x2x3 lattice.
        let mut gi_probes = Vec::with_capacity(18);
        for k in 0..18u32 {
            let tint = [0.25 + 0.03 * (k % 3) as f32, 0.45, 0.35 + 0.02 * (k / 3) as f32];
            let mask = if k == 4 { 0x00ff_ffff_ffff_0000 } else { u64::MAX };
            gi_probes.push(probe(tint, [0.1, 0.15, 0.2], mask));
        }

        // Slug glyphs.
        let font = Bundled::UiRegular.load().unwrap();
        let mut slug_store = SlugStore::new(slug::DEFAULT_STORE_BYTES);
        let mut glyphs = Vec::new();
        let l = layout(&font, "Specula42", &TextStyle::new(0.9));
        for g in &l.glyphs {
            if let Some(s) = slug_store.glyph(&font, g.glyph).unwrap() {
                glyphs.push(GlyphInstance { word: s.word, origin: [-2.0 + g.x, 1.8 - g.y], size: 0.9, bounds: s.bounds, color: [1.0; 4] });
            }
        }
        let glyph_rect = [-2.0, 1.8 - l.height, -2.0 + l.width, 1.8];

        Self {
            cube,
            ground,
            bar_skin,
            cube_tex,
            bar_skin_tex,
            shape_mesh,
            albedo_mask_tex,
            normal_tex,
            mr_tex,
            emissive_tex,
            sprite_tex,
            tileset_tex,
            tile_cells_tex,
            particle_tex,
            lut_tex,
            overlay_alpha_tex,
            terrain_mat,
            terrain_tree,
            gi_probes,
            slug_store,
            glyphs,
            glyph_rect,
        }
    }

    fn terrain_draws(&self, eye: V3) -> Vec<DrawItem> {
        let r = terrain::ranges(0.0, 1.0);
        let s = Selection { tree: &self.terrain_tree, cell: [1.0, 1.0], world: &IDENTITY, ranges: &r, level_offset: 0, terrain: 0, skirt: 0.5, skirt_mask: 15 };
        let mut sel = Vec::new();
        terrain::select(&s, eye, &mut sel);
        sel.iter().map(|p| terrain::patch_draw(&IDENTITY, p)).collect()
    }

    fn gi_volume(&self) -> GiVolume<'_> {
        GiVolume { origin: [-8.0, -2.0, -8.0], spacing: 8.0, dims: [3, 2, 3], intensity: 1.0, probes: &self.gi_probes }
    }

    fn text_frame(&self) -> TextFrame<'_> {
        TextFrame { store: self.slug_store.id(), words: self.slug_store.words(), glyphs: &self.glyphs }
    }
}

fn render_offscreen(gpu: &mut Gpu, w: u32, h: u32, frame: &FrameDesc, ids: Option<(&[u32], &[[u32; 4]])>) -> (Vec<u8>, Option<(IdImage, IdCounts)>) {
    let target = gpu.create_target(w, h).unwrap();
    let id_res = if let Some((id_list, occ)) = ids {
        gpu.render_with_ids_occluded(target, frame, id_list, occ).unwrap();
        let img = gpu.read_ids(target).unwrap();
        let max_id = id_list.iter().copied().max().unwrap_or(0);
        let counts = gpu.id_coverage(target, max_id).unwrap();
        Some((img, counts))
    } else {
        gpu.render(target, frame).unwrap();
        None
    };
    let rgba = gpu.read_rgba8(target).unwrap();
    gpu.destroy_target(target);
    (rgba, id_res)
}

fn scene_p01(gpu: &mut Gpu, a: &SharedAssets) -> SceneOutput {
    let (w, h) = (320, 180);
    let view = look_at_rh([0.0, 6.0, 12.0], [0.0, 0.8, 0.0], [0.0, 1.0, 0.0]);
    let view_proj = mul(&perspective_vk_reverse_z(50f32.to_radians(), w as f32 / h as f32, 0.05), &view);
    let mut glow = DrawItem::new(a.cube, scale3([0.8, 0.8, 0.8], [2.4, 0.4, 1.6]), [0.25, 0.88, 0.92, 1.0]);
    glow.surface = Surface { emissive: 3.5, roughness: 0.2, specular: 0.8, ..Default::default() };
    let mut metal = DrawItem::new(a.cube, scale3([1.4, 1.8, 1.4], [-2.0, 0.9, -0.8]), [0.85, 0.72, 0.4, 1.0]);
    metal.surface = Surface { metallic: 0.85, roughness: 0.25, specular: 1.0, ..Default::default() };
    let draws = [
        DrawItem::new(a.ground, scale3([60.0, 1.0, 60.0], [0.0; 3]), [0.42, 0.45, 0.48, 1.0]),
        DrawItem::new(a.cube, scale3([1.8, 1.8, 1.8], [0.0, 0.9, 0.0]), [0.65, 0.58, 0.52, 1.0]),
        metal,
        glow,
    ];
    let lights = [PointLight { position: [2.4, 1.6, 1.6], color: [0.3, 0.9, 1.0], intensity: 4.0, range: 9.0 }];
    let mut env = Environment { sun_direction: [-0.6, 0.7, 0.4], sun_intensity: 1.1, tonemap: true, fxaa: true, ..Default::default() };
    env.shadow.enabled = true;
    env.shadow.cascades = 2;
    env.sky.enabled = true;
    env.fog.enabled = true;
    env.fog.density = 0.025;
    env.bloom.enabled = true;
    env.bloom.levels = 4;
    let frame = FrameDesc {
        view_proj,
        clear_color: [0.04, 0.06, 0.12, 1.0],
        draws: &draws,
        reverse_z: true,
        environment: env,
        lights: &lights,
        time_s: 1.0,
        ..Default::default()
    };
    let (rgba, ids) = render_offscreen(gpu, w, h, &frame, None);
    SceneOutput {
        id: "p01_mesh_lit_shadows_fog_hdr",
        width: w,
        height: h,
        rgba,
        ids,
        flash: None,
        stages: &[
            "mesh.vert",
            "mesh.frag",
            "shadow.vert",
            "sky.vert",
            "sky.frag",
            "fullscreen.vert",
            "bloom_down.frag",
            "bloom_up.frag",
            "composite.frag",
            "fxaa.frag",
        ],
        skipped: None,
    }
}

fn scene_p02(gpu: &mut Gpu, a: &SharedAssets) -> SceneOutput {
    let (w, h) = (256, 256);
    let view = look_at_rh([0.0, 2.2, 7.2], [0.0, 0.9, 0.0], [0.0, 1.0, 0.0]);
    let view_proj = mul(&perspective_vk_reverse_z(48f32.to_radians(), 1.0, 0.05), &view);
    let pa = bone_palette(0.65);
    let pb = bone_palette(-0.55);
    let bones: Vec<[f32; 16]> = pa.iter().chain(pb.iter()).copied().collect();

    let mut skin_plain = DrawItem::new(a.bar_skin, translation([-2.0, 0.0, 0.0]), [0.85, 0.62, 0.35, 1.0]);
    skin_plain.skin = Some(0);
    skin_plain.bounds = Some([-2.0, 1.0, 0.0, 1.6]);

    let tex_mat = MaterialTextures {
        base_color: Some(a.albedo_mask_tex),
        normal: Some(a.normal_tex),
        normal_scale: 1.0,
        metallic_roughness: Some(a.mr_tex),
        emissive: Some(a.emissive_tex),
        emissive_color: Some([1.0, 0.8, 0.4]),
        alpha_cutoff: 0.5,
    };

    let mut plain_tex = DrawItem::new(a.cube_tex, scale3([1.4, 1.4, 1.4], [0.0, 0.9, 0.0]), [1.0; 4]);
    plain_tex.surface = Surface { emissive: 0.6, roughness: 0.8, metallic: 0.5, specular: 0.7, textures: tex_mat, ..Default::default() };

    let mut skin_tex = DrawItem::new(a.bar_skin_tex, translation([2.0, 0.0, 0.0]), [1.0; 4]);
    skin_tex.skin = Some(2);
    skin_tex.bounds = Some([2.0, 1.0, 0.0, 1.6]);
    skin_tex.surface = Surface { emissive: 0.4, roughness: 0.9, metallic: 0.3, specular: 0.6, textures: tex_mat, ..Default::default() };

    let draws = [DrawItem::new(a.ground, scale3([30.0, 1.0, 30.0], [0.0; 3]), [0.45, 0.47, 0.5, 1.0]), skin_plain, plain_tex, skin_tex];
    let mut env = Environment { sun_direction: [-0.4, 0.85, 0.5], tonemap: true, ..Default::default() };
    env.shadow.enabled = true;
    let frame = FrameDesc {
        view_proj,
        clear_color: [0.06, 0.08, 0.14, 1.0],
        draws: &draws,
        reverse_z: true,
        environment: env,
        bones: &bones,
        ..Default::default()
    };
    let (rgba, ids) = render_offscreen(gpu, w, h, &frame, None);
    SceneOutput {
        id: "p02_mesh_skin_tex_alpha_mask",
        width: w,
        height: h,
        rgba,
        ids,
        flash: None,
        stages: &[
            "mesh_skin.vert",
            "mesh_tex.vert",
            "mesh_skin_tex.vert",
            "mesh_tex.frag",
            "shadow_skin.vert",
            "shadow_mask.vert",
            "shadow_skin_mask.vert",
            "shadow_mask.frag",
        ],
        skipped: None,
    }
}

fn scene_p03(gpu: &mut Gpu, a: &SharedAssets) -> SceneOutput {
    let (w, h) = (256, 192);
    let view = look_at_rh([0.0, 3.2, 8.0], [0.0, 0.8, 0.0], [0.0, 1.0, 0.0]);
    let view_proj = mul(&perspective_vk_reverse_z(48f32.to_radians(), w as f32 / h as f32, 0.05), &view);
    let mut sway = DrawItem::new(a.cube, scale3([0.7, 1.8, 0.7], [-2.5, 0.9, 0.0]), [0.35, 0.68, 0.28, 1.0]);
    sway.surface.wind = Wind { amount: 0.12, height: 1.8, painted: false };
    let mut glass = DrawItem::new(a.cube, scale3([1.4, 1.4, 1.4], [0.0, 0.8, 0.4]), [0.45, 0.85, 0.98, 0.5]);
    glass.material = Material::Glass;
    glass.surface = Surface { roughness: 0.15, specular: 1.0, ..Default::default() };
    let mut blob = DrawItem::new(a.ground, scale3([2.2, 1.0, 2.2], [0.0, 0.02, 0.4]), [0.0, 0.0, 0.0, 0.75]);
    blob.material = Material::BlobShadow;
    let mut lava = DrawItem::new(a.cube, scale3([1.2, 1.8, 1.2], [2.4, 0.9, 0.0]), [1.0, 0.35, 0.08, 0.92]);
    lava.material = Material::LavaLamp;
    lava.surface = Surface { emissive: 1.5, color2: [0.12, 0.04, 0.25], seed: 0.42, ..Default::default() };
    let draws = [DrawItem::new(a.ground, scale3([40.0, 1.0, 40.0], [0.0; 3]), [0.55, 0.55, 0.58, 1.0]), sway, blob, glass, lava];
    let mut env = Environment { sun_direction: [-0.3, 0.9, 0.35], tonemap: true, ..Default::default() };
    env.shadow.enabled = true;
    env.wind = WindSettings { shadow_end: 28.0, strength: 1.2, ..Default::default() };
    let frame = FrameDesc {
        view_proj,
        clear_color: [0.05, 0.07, 0.12, 1.0],
        draws: &draws,
        reverse_z: true,
        environment: env,
        time_s: 1.25,
        ..Default::default()
    };
    let (rgba, ids) = render_offscreen(gpu, w, h, &frame, None);
    SceneOutput {
        id: "p03_mesh_blended_glass_blob_lava",
        width: w,
        height: h,
        rgba,
        ids,
        flash: None,
        stages: &["mesh.vert", "mesh.frag", "shadow_sway.vert", "shadow_sway.frag"],
        skipped: None,
    }
}

fn scene_p04(gpu: &mut Gpu, a: &SharedAssets) -> SceneOutput {
    let (w, h) = (256, 192);
    let view = look_at_rh([0.0, 5.0, 8.5], [0.0, 0.6, 0.0], [0.0, 1.0, 0.0]);
    let view_proj = mul(&perspective_vk_reverse_z(50f32.to_radians(), w as f32 / h as f32, 0.05), &view);
    let draws = [
        DrawItem::new(a.ground, scale3([50.0, 1.0, 50.0], [0.0; 3]), [0.65, 0.65, 0.65, 1.0]),
        DrawItem::new(a.cube, scale3([2.0, 2.0, 2.0], [0.0, 1.0, 0.0]), [0.75, 0.72, 0.68, 1.0]),
        DrawItem::new(a.cube, scale3([1.0, 1.0, 1.0], [-1.8, 0.5, 0.8]), [0.6, 0.65, 0.75, 1.0]),
    ];
    let mut env = Environment {
        sun_direction: [-0.6, 0.6, 0.3],
        sun_intensity: 0.4,
        ambient_intensity: 0.75,
        tonemap: true,
        fxaa: true,
        ..Default::default()
    };
    env.ssao = SsaoSettings { enabled: true, radius: 1.0, intensity: 1.6, samples: 8, resolution: 0.5 };
    env.grading = GradingSettings {
        enabled: true,
        temperature: 0.18,
        tint: -0.06,
        contrast: 1.12,
        saturation: 1.15,
        vibrance: 0.25,
        lift: [0.01, 0.0, -0.01],
        gamma: [1.04, 1.0, 0.97],
        gain: [1.02, 1.0, 0.96],
        lut: Some(a.lut_tex),
        lut_strength: 0.6,
        vignette: 0.25,
        vignette_radius: 0.55,
        grain: 0.015,
    };
    let vols = [a.gi_volume()];
    let gi = GiFrame { key: 1, volumes: &vols, quality: GiQuality::High, view: GiView::Lit };
    let frame = FrameDesc {
        view_proj,
        clear_color: [0.04, 0.06, 0.12, 1.0],
        draws: &draws,
        reverse_z: true,
        environment: env,
        time_s: 0.5,
        gi,
        ..Default::default()
    };
    let (rgba, ids) = render_offscreen(gpu, w, h, &frame, None);
    assert!(gpu.gi_drawn(), "p04: expected GI to be drawn (failure: {:?})", gpu.gi_failure());
    SceneOutput {
        id: "p04_ssao_gi_grading_ldr",
        width: w,
        height: h,
        rgba,
        ids,
        flash: None,
        stages: &["ssao.frag", "ssao_blur.frag", "mesh.frag", "composite.frag", "fxaa.frag"],
        skipped: None,
    }
}

fn scene_p05(gpu: &mut Gpu, a: &SharedAssets) -> SceneOutput {
    let (w, h) = (256, 192);
    let view = look_at_rh([0.0, 4.0, 9.0], [0.0, 0.8, 0.0], [0.0, 1.0, 0.0]);
    let view_proj = mul(&perspective_vk_reverse_z(55f32.to_radians(), w as f32 / h as f32, 0.05), &view);
    let draws = [
        DrawItem::new(a.ground, scale3([40.0, 1.0, 40.0], [0.0; 3]), [0.55, 0.56, 0.58, 1.0]),
        DrawItem::new(a.cube, scale3([1.8, 1.8, 1.8], [0.0, 0.9, -1.0]), [0.5, 0.54, 0.6, 1.0]),
    ];
    let mats = [ParticleMaterial::default(), ParticleMaterial { texture: Some(a.particle_tex), soft: 0.8, ..Default::default() }];
    let particles = [
        Particle { position: [2.2, 1.2, 2.0], size: 1.2, color: [2.5, 0.9, 0.2, 1.0], additive: 1.0, material: 1, ..Default::default() },
        Particle { position: [-2.2, 1.2, 2.0], size: 1.0, color: [0.1, 0.1, 0.15, 0.85], additive: 0.0, material: 0, ..Default::default() },
        Particle { position: [0.0, 2.4, 1.5], size: 0.4, color: [0.4, 0.9, 1.0, 1.0], additive: 1.0, stretch: [2.4, 0.0, 0.0], capsule: true, material: 1, ..Default::default() },
    ];
    let decals = [
        Decal { model: scale3([2.0, 0.8, 2.0], [-2.0, 0.0, 2.5]), color: [0.2, 0.2, 0.2, 1.0], mode: DecalMode::Multiply, ..Default::default() },
        Decal { model: scale3([1.8, 0.8, 1.8], [1.8, 0.0, 2.5]), color: [1.0, 0.25, 0.15, 1.0], emissive: 1.4, mode: DecalMode::Lit, ..Default::default() },
    ];
    let mut env = Environment { tonemap: true, ..Default::default() };
    env.shadow.enabled = true;
    env.fog.enabled = true;
    env.fog.density = 0.01;
    env.ssao.enabled = true;
    let frame = FrameDesc {
        view_proj,
        clear_color: [0.05, 0.07, 0.12, 1.0],
        draws: &draws,
        reverse_z: true,
        environment: env,
        effects: Effects { particles: &particles, materials: &mats, decals: &decals },
        ..Default::default()
    };
    let (rgba, ids) = render_offscreen(gpu, w, h, &frame, None);
    SceneOutput {
        id: "p05_effects_particles_decals",
        width: w,
        height: h,
        rgba,
        ids,
        flash: None,
        stages: &["particle.vert", "particle.frag", "decal.vert", "decal.frag"],
        skipped: None,
    }
}

fn scene_p06(gpu: &mut Gpu, a: &SharedAssets) -> SceneOutput {
    let (w, h) = (256, 192);
    let eye = [-20.0, 15.0, 28.0];
    let view = look_at_rh(eye, [0.0, -0.5, 0.0], [0.0, 1.0, 0.0]);
    let view_proj = mul(&perspective_vk_reverse_z(58f32.to_radians(), w as f32 / h as f32, 0.05), &view);
    let mut draws = a.terrain_draws(eye);
    let presets = [("lake", [-8.0, 0.2, 0.0]), ("frozen", [8.0, 0.2, -6.0]), ("lava", [6.0, 0.2, 8.0])];
    for (name, pos) in presets {
        let mut d = DrawItem::new(a.ground, scale3([14.0, 1.0, 14.0], pos), [1.0; 4]);
        d.material = Material::Water;
        d.surface = Surface { ext: MaterialExt::Water(WaterStyle::preset(name).unwrap()), ..Default::default() };
        draws.push(d);
    }
    let mut env = Environment { sun_direction: [0.4, 0.8, 0.3], tonemap: true, ..Default::default() };
    env.shadow.enabled = true;
    env.sky.enabled = true;
    let terrains = [a.terrain_mat];
    let frame = FrameDesc {
        view_proj,
        clear_color: [0.05, 0.07, 0.12, 1.0],
        draws: &draws,
        reverse_z: true,
        environment: env,
        time_s: 2.0,
        terrains: &terrains,
        ..Default::default()
    };
    let (rgba, ids) = render_offscreen(gpu, w, h, &frame, None);
    SceneOutput {
        id: "p06_terrain_water",
        width: w,
        height: h,
        rgba,
        ids,
        flash: None,
        stages: &["terrain.vert", "terrain.frag", "terrain_shadow.vert", "water.frag"],
        skipped: None,
    }
}

fn scene_p07(gpu: &mut Gpu, a: &SharedAssets) -> SceneOutput {
    let (qw, qh) = (128u32, 96u32);
    let (w, h) = (qw * 2, qh * 2);
    let eye = [-14.0, 10.0, 18.0];
    let view = look_at_rh(eye, [0.0, 0.5, 0.0], [0.0, 1.0, 0.0]);
    let view_proj = mul(&perspective_vk_reverse_z(55f32.to_radians(), qw as f32 / qh as f32, 0.05), &view);
    let mut draws = a.terrain_draws(eye);
    draws.push(DrawItem::new(a.cube, scale3([2.5, 2.5, 2.5], [-2.5, 1.5, 0.0]), [0.8, 0.3, 0.2, 1.0]));
    let mut tex_cube = DrawItem::new(a.cube_tex, scale3([2.5, 2.5, 2.5], [2.5, 1.5, 0.0]), [1.0; 4]);
    tex_cube.surface.textures = MaterialTextures { base_color: Some(a.albedo_mask_tex), alpha_cutoff: 0.5, ..Default::default() };
    draws.push(tex_cube);
    let terrains = [a.terrain_mat];

    let mut stitched = vec![0u8; (w * h * 4) as usize];
    for (idx, form) in [FormView::Clay, FormView::Normals, FormView::Curvature, FormView::Stripes].into_iter().enumerate() {
        let frame = FrameDesc {
            view_proj,
            clear_color: [0.0, 0.0, 0.0, 1.0],
            draws: &draws,
            reverse_z: true,
            terrains: &terrains,
            form,
            form_scale: 0.5,
            ..Default::default()
        };
        let (sub, _) = render_offscreen(gpu, qw, qh, &frame, None);
        let ox = (idx as u32 % 2) * qw;
        let oy = (idx as u32 / 2) * qh;
        for row in 0..qh {
            let src_start = (row * qw * 4) as usize;
            let dst_start = (((oy + row) * w + ox) * 4) as usize;
            stitched[dst_start..dst_start + (qw * 4) as usize].copy_from_slice(&sub[src_start..src_start + (qw * 4) as usize]);
        }
    }
    SceneOutput {
        id: "p07_form_views",
        width: w,
        height: h,
        rgba: stitched,
        ids: None,
        flash: None,
        stages: &["mesh_form.frag", "mesh_tex_form.frag", "terrain_form.frag"],
        skipped: None,
    }
}

fn scene_p08(gpu: &mut Gpu, a: &SharedAssets) -> SceneOutput {
    let (w, h) = (256, 192);
    let view = look_at_rh([0.0, 2.2, 9.0], [0.0, 0.6, 0.0], [0.0, 1.0, 0.0]);
    let view_proj = mul(&perspective_vk_reverse_z(50f32.to_radians(), w as f32 / h as f32, 0.05), &view);
    let mesh_draws = [DrawItem::new(a.ground, scale3([30.0, 1.0, 30.0], [0.0; 3]), [0.45, 0.47, 0.52, 1.0])];
    let draws_2d = [
        Draw2d::Sprite(Sprite {
            position: [-2.2, 1.0, 0.0],
            size: [1.8, 1.8],
            texture: Some(a.sprite_tex),
            blend: SpriteBlend::Cutout { threshold: 0.5 },
            filter: TextureFilter::Nearest,
            cast_shadows: true,
            lit: true,
            ..Default::default()
        }),
        Draw2d::Sprite(Sprite {
            position: [0.0, 1.0, 0.5],
            size: [1.8, 1.8],
            texture: Some(a.sprite_tex),
            color: [1.0, 1.0, 1.0, 0.7],
            blend: SpriteBlend::Blended,
            layer: 1,
            ..Default::default()
        }),
        Draw2d::Tiles(TileChunk {
            origin: [1.2, 2.0, -0.5],
            layer: 0,
            ..TileChunk::new(a.tileset_tex, [8, 8], a.tile_cells_tex, [0, 0, 4, 2])
        }),
        Draw2d::Shape(ShapeDraw { mesh: a.shape_mesh, model: translation([1.8, 0.5, 0.4]), color: [1.0; 4], layer: 2 }),
        Draw2d::Text(TextRun {
            model: translation([0.0, 0.2, 0.8]),
            rect: a.glyph_rect,
            first: 0,
            count: a.glyphs.len() as u32,
            color: [1.0, 0.95, 0.8, 1.0],
            layer: 3,
            lit: false,
        }),
    ];
    let overlay = [
        OverlayQuad {
            rect: [8.0, 8.0, 64.0, 24.0],
            color: [0.15, 0.25, 0.45, 0.9],
            color_bottom: Some([0.08, 0.12, 0.22, 0.9]),
            radius: 6.0,
            border: 1.5,
            border_color: [[0.8, 0.85, 0.95, 1.0], [0.4, 0.5, 0.7, 1.0]],
            ..Default::default()
        },
        OverlayQuad::textured([12.0, 12.0, 16.0, 16.0], [0.0, 0.0, 1.0, 1.0], a.overlay_alpha_tex, OverlayKind::AlphaMask, [1.0, 0.9, 0.6, 1.0]),
        OverlayQuad::triangle([[220.0, 12.0], [244.0, 12.0], [232.0, 32.0]], [[1.0, 0.2, 0.2, 1.0], [0.2, 1.0, 0.2, 1.0], [0.2, 0.2, 1.0, 1.0]]),
    ];
    let mut env = Environment { sun_direction: [0.3, 0.9, 0.4], tonemap: true, ..Default::default() };
    env.shadow.enabled = true;
    let frame = FrameDesc {
        view_proj,
        clear_color: [0.05, 0.07, 0.12, 1.0],
        draws: &mesh_draws,
        reverse_z: true,
        environment: env,
        time_s: 0.5,
        overlay: &overlay,
        draws_2d: &draws_2d,
        text: a.text_frame(),
        ..Default::default()
    };
    let (rgba, ids) = render_offscreen(gpu, w, h, &frame, None);
    SceneOutput {
        id: "p08_2d_sprites_shapes_glyphs_overlay",
        width: w,
        height: h,
        rgba,
        ids,
        flash: None,
        stages: &["sprite.vert", "sprite.frag", "shape.vert", "shape.frag", "sprite_shadow.vert", "sprite_shadow.frag", "overlay.vert", "overlay.frag"],
        skipped: None,
    }
}

#[cfg(windows)]
mod win_flash {
    use specula_gpu::{AdapterPreference, Environment, FlashGrid, FrameDesc, Gpu, GpuOptions, Severity, Validation};
    use std::ffi::c_void;
    use std::ptr;

    type Hwnd = *mut c_void;

    #[repr(C)]
    struct WndClassExW {
        cb_size: u32,
        style: u32,
        wnd_proc: unsafe extern "system" fn(Hwnd, u32, usize, isize) -> isize,
        cls_extra: i32,
        wnd_extra: i32,
        instance: *mut c_void,
        icon: *mut c_void,
        cursor: *mut c_void,
        background: *mut c_void,
        menu_name: *const u16,
        class_name: *const u16,
        icon_small: *mut c_void,
    }

    #[repr(C)]
    struct Msg {
        hwnd: Hwnd,
        message: u32,
        wparam: usize,
        lparam: isize,
        time: u32,
        pt: [i32; 2],
        private: u32,
    }

    #[repr(C)]
    #[derive(Default)]
    struct Rect {
        left: i32,
        top: i32,
        right: i32,
        bottom: i32,
    }

    #[link(name = "user32", kind = "raw-dylib")]
    extern "system" {
        fn RegisterClassExW(class: *const WndClassExW) -> u16;
        fn UnregisterClassW(class_name: *const u16, instance: *mut c_void) -> i32;
        fn CreateWindowExW(
            ex_style: u32,
            class_name: *const u16,
            window_name: *const u16,
            style: u32,
            x: i32,
            y: i32,
            width: i32,
            height: i32,
            parent: Hwnd,
            menu: *mut c_void,
            instance: *mut c_void,
            param: *mut c_void,
        ) -> Hwnd;
        fn DestroyWindow(hwnd: Hwnd) -> i32;
        fn DefWindowProcW(hwnd: Hwnd, msg: u32, wparam: usize, lparam: isize) -> isize;
        fn PeekMessageW(msg: *mut Msg, hwnd: Hwnd, min: u32, max: u32, remove: u32) -> i32;
        fn TranslateMessage(msg: *const Msg) -> i32;
        fn DispatchMessageW(msg: *const Msg) -> isize;
        fn GetClientRect(hwnd: Hwnd, rect: *mut Rect) -> i32;
    }

    const WS_OVERLAPPEDWINDOW: u32 = 0x00CF_0000;
    const PM_REMOVE: u32 = 1;

    unsafe extern "system" fn wnd_proc(hwnd: Hwnd, msg: u32, wparam: usize, lparam: isize) -> isize {
        // SAFETY: forwarding unmodified window messages to default handler.
        unsafe { DefWindowProcW(hwnd, msg, wparam, lparam) }
    }

    fn pump() {
        let mut msg = Msg { hwnd: ptr::null_mut(), message: 0, wparam: 0, lparam: 0, time: 0, pt: [0; 2], private: 0 };
        // SAFETY: `msg` is valid out-struct for this thread's windows.
        unsafe {
            while PeekMessageW(&mut msg, ptr::null_mut(), 0, 0, PM_REMOVE) != 0 {
                TranslateMessage(&msg);
                DispatchMessageW(&msg);
            }
        }
    }

    pub fn capture_flash(adapter: AdapterPreference) -> Result<FlashGrid, String> {
        let class_name: Vec<u16> = "SpeculaShaderParityFlash\0".encode_utf16().collect();
        let title: Vec<u16> = "Specula Parity Flash\0".encode_utf16().collect();
        // SAFETY: null returns the executable module handle.
        let hinstance = unsafe { specula_sys::kernel32::GetModuleHandleW(ptr::null()) };
        let class = WndClassExW {
            cb_size: std::mem::size_of::<WndClassExW>() as u32,
            style: 0,
            wnd_proc,
            cls_extra: 0,
            wnd_extra: 0,
            instance: hinstance,
            icon: ptr::null_mut(),
            cursor: ptr::null_mut(),
            background: ptr::null_mut(),
            menu_name: ptr::null(),
            class_name: class_name.as_ptr(),
            icon_small: ptr::null_mut(),
        };
        // SAFETY: `class` and its strings live through RegisterClassExW.
        if unsafe { RegisterClassExW(&class) } == 0 {
            return Err("RegisterClassExW failed".into());
        }
        // SAFETY: registered class, valid title, hidden window.
        let hwnd = unsafe {
            CreateWindowExW(
                0,
                class_name.as_ptr(),
                title.as_ptr(),
                WS_OVERLAPPEDWINDOW,
                0,
                0,
                160,
                160,
                ptr::null_mut(),
                ptr::null_mut(),
                hinstance,
                ptr::null_mut(),
            )
        };
        if hwnd.is_null() {
            // SAFETY: registered above.
            unsafe { UnregisterClassW(class_name.as_ptr(), hinstance) };
            return Err("CreateWindowExW failed".into());
        }
        pump();
        let mut rect = Rect::default();
        // SAFETY: valid hwnd and rect.
        unsafe { GetClientRect(hwnd, &mut rect) };
        let w = (rect.right - rect.left).max(0) as u32;
        let h = (rect.bottom - rect.top).max(0) as u32;
        if w == 0 || h == 0 {
            // SAFETY: valid window and class.
            unsafe {
                DestroyWindow(hwnd);
                UnregisterClassW(class_name.as_ptr(), hinstance);
            }
            return Err(format!("window client area is zero ({w}x{h})"));
        }

        let res = (|| -> Result<FlashGrid, String> {
            let mut gpu = Gpu::new(&GpuOptions { validation: Validation::Auto, adapter, ..Default::default() })
                .map_err(|e| format!("Gpu::new: {e}"))?;
            gpu.attach_window(hinstance, hwnd, w, h).map_err(|e| format!("attach_window: {e}"))?;
            let colors = [[0.0, 0.0, 0.0, 1.0], [1.0, 0.1, 0.1, 1.0], [0.02, 0.02, 0.15, 1.0], [0.95, 0.95, 0.95, 1.0]];
            let view_proj = super::IDENTITY;
            let env = Environment::default();
            for clear_color in colors {
                pump();
                gpu.present(&FrameDesc { view_proj, clear_color, environment: env, ..Default::default() })
                    .map_err(|e| format!("present: {e}"))?;
            }
            let grid = gpu.flash_grid().clone();
            let msgs = gpu.close();
            let errs: Vec<_> = msgs.into_iter().filter(|m| m.severity == Severity::Error).collect();
            if !errs.is_empty() {
                return Err(format!("validation errors during flash watch: {errs:?}"));
            }
            if let Some(reason) = grid.unsupported {
                return Err(format!("flash watch unsupported: {reason}"));
            }
            if grid.frame == 0 || grid.halfs.is_empty() {
                return Err(format!("flash watch produced no grid (frame={}, len={})", grid.frame, grid.halfs.len()));
            }
            Ok(grid)
        })();

        // SAFETY: `gpu` is already dropped/closed before destroying window and class.
        unsafe {
            DestroyWindow(hwnd);
            UnregisterClassW(class_name.as_ptr(), hinstance);
        }
        res
    }
}

fn scene_p09(adapter: AdapterPreference) -> SceneOutput {
    #[cfg(windows)]
    let attempt = win_flash::capture_flash(adapter);
    #[cfg(not(windows))]
    let attempt: Result<FlashGrid, String> = {
        let _ = adapter;
        Err("non-Windows platform has no Win32 swapchain".into())
    };
    match attempt {
        Ok(grid) => {
            let rgba: Vec<u8> = grid
                .halfs
                .iter()
                .map(|&bits| (f16_to_f32(bits).clamp(0.0, 1.0) * 255.0).round() as u8)
                .collect();
            SceneOutput {
                id: "p09_flash_watch",
                width: grid.width,
                height: grid.height,
                rgba,
                ids: None,
                flash: Some(grid),
                stages: &["flash_state.frag", "flash_cells.frag"],
                skipped: None,
            }
        }
        Err(reason) => {
            eprintln!("p09_flash_watch: SKIPPED — {reason}");
            SceneOutput {
                id: "p09_flash_watch",
                width: 0,
                height: 0,
                rgba: Vec::new(),
                ids: None,
                flash: None,
                stages: &[],
                skipped: Some(reason),
            }
        }
    }
}

fn scene_p10(gpu: &mut Gpu, a: &SharedAssets) -> SceneOutput {
    let (w, h) = (256, 256);
    let eye = [-12.0, 8.0, 16.0];
    let view = look_at_rh(eye, [0.0, 1.0, 0.0], [0.0, 1.0, 0.0]);
    let view_proj = mul(&perspective_vk_reverse_z(55f32.to_radians(), 1.0, 0.05), &view);
    let pa = bone_palette(0.6);
    let pb = bone_palette(-0.5);
    let bones: Vec<[f32; 16]> = pa.iter().chain(pb.iter()).copied().collect();

    let mut draws = a.terrain_draws(eye);
    let mut id_list: Vec<u32> = vec![5; draws.len()];

    draws.push(DrawItem::new(a.cube, scale3([1.5, 1.5, 1.5], [-4.0, 1.5, 2.0]), [0.7, 0.5, 0.4, 1.0]));
    id_list.push(1);

    let mut skin_plain = DrawItem::new(a.bar_skin, translation([-1.8, 0.2, 2.5]), [0.8, 0.7, 0.3, 1.0]);
    skin_plain.skin = Some(0);
    skin_plain.bounds = Some([-1.8, 1.2, 2.5, 1.6]);
    draws.push(skin_plain);
    id_list.push(2);

    let tex_mat = MaterialTextures { base_color: Some(a.albedo_mask_tex), alpha_cutoff: 0.5, ..Default::default() };
    let mut plain_tex = DrawItem::new(a.cube_tex, scale3([1.5, 1.5, 1.5], [0.5, 1.5, 2.5]), [1.0; 4]);
    plain_tex.surface.textures = tex_mat;
    draws.push(plain_tex);
    id_list.push(3);

    let mut skin_tex = DrawItem::new(a.bar_skin_tex, translation([2.8, 0.2, 2.5]), [1.0; 4]);
    skin_tex.skin = Some(2);
    skin_tex.bounds = Some([2.8, 1.2, 2.5, 1.6]);
    skin_tex.surface.textures = tex_mat;
    draws.push(skin_tex);
    id_list.push(4);

    let mut glass = DrawItem::new(a.cube, scale3([1.4, 1.4, 1.4], [-2.5, 1.5, 5.0]), [0.5, 0.85, 0.98, 0.5]);
    glass.material = Material::Glass;
    draws.push(glass);
    id_list.push(6);

    let mut lava = DrawItem::new(a.cube, scale3([1.2, 1.6, 1.2], [2.2, 1.5, 5.0]), [1.0, 0.4, 0.1, 0.9]);
    lava.material = Material::LavaLamp;
    lava.surface = Surface { emissive: 1.4, color2: [0.1, 0.05, 0.2], seed: 0.3, ..Default::default() };
    draws.push(lava);
    id_list.push(7);

    let mut water = DrawItem::new(a.ground, scale3([12.0, 1.0, 12.0], [0.0, 0.2, 0.0]), [1.0; 4]);
    water.material = Material::Water;
    water.surface = Surface { ext: MaterialExt::Water(WaterStyle::preset("lake").unwrap()), ..Default::default() };
    draws.push(water);
    id_list.push(8);

    let terrains = [a.terrain_mat];
    let frame = FrameDesc {
        view_proj,
        clear_color: [0.05, 0.07, 0.12, 1.0],
        draws: &draws,
        reverse_z: true,
        environment: Environment { tonemap: true, ..Default::default() },
        bones: &bones,
        terrains: &terrains,
        ..Default::default()
    };
    let (rgba, ids) = render_offscreen(gpu, w, h, &frame, Some((&id_list, &[])));
    if gpu.ids_count_blended() {
        let (_, counts) = ids.as_ref().unwrap();
        assert!(counts.per_id[5].blended_pixels > 0, "p10: glass blended IDs must be counted");
    }
    SceneOutput {
        id: "p10_ids_meshes_terrain",
        width: w,
        height: h,
        rgba,
        ids,
        flash: None,
        stages: &[
            "ids.vert",
            "ids_skin.vert",
            "ids_tex.vert",
            "ids_skin_tex.vert",
            "ids_terrain.vert",
            "ids.frag",
            "ids_tex.frag",
            "ids_count.frag",
            "ids_count_tex.frag",
            "ids_resolve.frag",
        ],
        skipped: None,
    }
}

fn scene_p11(gpu: &mut Gpu, a: &SharedAssets) -> SceneOutput {
    let (w, h) = (256, 256);
    let view = look_at_rh([0.0, 0.5, 8.5], [0.0, 0.5, 0.0], [0.0, 1.0, 0.0]);
    let view_proj = mul(&perspective_vk_reverse_z(50f32.to_radians(), 1.0, 0.05), &view);
    let mesh_draws = [DrawItem::new(a.cube, scale3([1.8, 1.8, 0.4], [-2.2, 0.0, 0.5]), [0.5, 0.52, 0.58, 1.0])];
    let draws_2d = [
        Draw2d::Sprite(Sprite {
            position: [-2.0, 0.5, 0.0],
            size: [2.0, 2.0],
            texture: Some(a.sprite_tex),
            blend: SpriteBlend::Cutout { threshold: 0.5 },
            filter: TextureFilter::Nearest,
            ..Default::default()
        }),
        Draw2d::Sprite(Sprite {
            position: [0.2, 0.5, 0.4],
            size: [1.8, 1.8],
            texture: Some(a.sprite_tex),
            color: [1.0, 1.0, 1.0, 0.75],
            blend: SpriteBlend::Blended,
            layer: 1,
            ..Default::default()
        }),
        Draw2d::Tiles(TileChunk { origin: [0.5, -0.5, -0.2], layer: 0, ..TileChunk::new(a.tileset_tex, [8, 8], a.tile_cells_tex, [0, 0, 4, 2]) }),
        Draw2d::Text(TextRun {
            model: translation([0.0, -0.2, 0.8]),
            rect: a.glyph_rect,
            first: 0,
            count: a.glyphs.len() as u32,
            color: [1.0; 4],
            layer: 2,
            lit: false,
        }),
        Draw2d::Shape(ShapeDraw { mesh: a.shape_mesh, model: translation([2.0, 0.5, 0.3]), color: [1.0; 4], layer: 3 }),
    ];
    let id_list = [1u32, 2, 3, 4, 5, 6];
    let occluders = [[0u32, 0, 24, 24]];
    let frame = FrameDesc {
        view_proj,
        clear_color: [0.04, 0.05, 0.09, 1.0],
        draws: &mesh_draws,
        reverse_z: true,
        draws_2d: &draws_2d,
        text: a.text_frame(),
        ..Default::default()
    };
    let (rgba, ids) = render_offscreen(gpu, w, h, &frame, Some((&id_list, &occluders)));
    SceneOutput {
        id: "p11_ids_2d",
        width: w,
        height: h,
        rgba,
        ids,
        flash: None,
        stages: &["ids_sprite.vert", "ids_sprite.frag", "ids_sprite_count.frag", "ids_shape.vert", "ids_shape.frag"],
        skipped: None,
    }
}

fn scene_p12(gpu: &mut Gpu, a: &SharedAssets) -> SceneOutput {
    let (w, h) = (320, 180);
    let eye = [-11.0, 7.5, 16.0];
    let view = look_at_rh(eye, [0.0, 0.5, 0.0], [0.0, 1.0, 0.0]);
    let view_proj = mul(&perspective_vk_reverse_z(55f32.to_radians(), w as f32 / h as f32, 0.05), &view);
    let pa = bone_palette(0.5);
    let bones = pa.to_vec();

    let mut draws = a.terrain_draws(eye);
    let mut id_list = vec![1u32; draws.len()];

    let mut hero = DrawItem::new(a.bar_skin_tex, translation([-2.0, 0.0, 2.0]), [1.0; 4]);
    hero.skin = Some(0);
    hero.bounds = Some([-2.0, 1.0, 2.0, 1.6]);
    hero.surface = Surface {
        emissive: 0.4,
        roughness: 0.7,
        metallic: 0.4,
        specular: 0.8,
        textures: MaterialTextures { base_color: Some(a.albedo_mask_tex), normal: Some(a.normal_tex), alpha_cutoff: 0.5, ..Default::default() },
        ..Default::default()
    };
    draws.push(hero);
    id_list.push(2);

    let mut glass = DrawItem::new(a.cube, scale3([1.2, 1.2, 1.2], [2.5, 0.8, 3.0]), [0.4, 0.85, 0.95, 0.5]);
    glass.material = Material::Glass;
    draws.push(glass);
    id_list.push(3);

    let mut water = DrawItem::new(a.ground, scale3([14.0, 1.0, 14.0], [0.0, 0.2, 0.0]), [1.0; 4]);
    water.material = Material::Water;
    water.surface = Surface { ext: MaterialExt::Water(WaterStyle::preset("lake").unwrap()), ..Default::default() };
    draws.push(water);
    id_list.push(4);

    let draws_2d = [
        Draw2d::Sprite(Sprite {
            position: [-4.5, 1.2, 2.0],
            size: [1.6, 1.6],
            texture: Some(a.sprite_tex),
            blend: SpriteBlend::Cutout { threshold: 0.5 },
            cast_shadows: true,
            lit: true,
            ..Default::default()
        }),
        Draw2d::Shape(ShapeDraw { mesh: a.shape_mesh, model: translation([4.0, 1.0, 1.5]), color: [1.0; 4], layer: 1 }),
        Draw2d::Text(TextRun {
            model: translation([0.0, 0.8, 2.5]),
            rect: a.glyph_rect,
            first: 0,
            count: a.glyphs.len() as u32,
            color: [1.0, 0.92, 0.75, 1.0],
            layer: 2,
            lit: false,
        }),
    ];
    id_list.extend_from_slice(&[5, 6, 7]);

    let mats = [ParticleMaterial { texture: Some(a.particle_tex), soft: 0.6, ..Default::default() }];
    let particles = [Particle { position: [2.5, 2.2, 3.0], size: 1.2, color: [2.0, 1.0, 0.3, 1.0], additive: 1.0, ..Default::default() }];
    let decals = [Decal { model: scale3([2.0, 1.0, 2.0], [0.0, 0.0, 4.0]), color: [0.9, 0.2, 0.1, 1.0], emissive: 1.2, mode: DecalMode::Lit, ..Default::default() }];
    let overlay = [OverlayQuad::solid([10.0, 10.0, 40.0, 12.0], [0.1, 0.6, 0.9, 0.85])];

    let mut env = Environment { sun_direction: [-0.4, 0.8, 0.45], tonemap: true, fxaa: true, ..Default::default() };
    env.shadow.enabled = true;
    env.sky.enabled = true;
    env.fog.enabled = true;
    env.fog.density = 0.012;
    env.bloom.enabled = true;
    env.ssao.enabled = true;
    env.grading = GradingSettings { enabled: true, contrast: 1.08, saturation: 1.08, vignette: 0.2, ..Default::default() };

    let vols = [a.gi_volume()];
    let terrains = [a.terrain_mat];
    let frame = FrameDesc {
        view_proj,
        clear_color: [0.04, 0.06, 0.12, 1.0],
        draws: &draws,
        reverse_z: true,
        environment: env,
        time_s: 1.5,
        overlay: &overlay,
        draws_2d: &draws_2d,
        bones: &bones,
        effects: Effects { particles: &particles, materials: &mats, decals: &decals },
        gi: GiFrame { key: 1, volumes: &vols, quality: GiQuality::High, view: GiView::Lit },
        terrains: &terrains,
        text: a.text_frame(),
        ..Default::default()
    };
    let (rgba, ids) = render_offscreen(gpu, w, h, &frame, Some((&id_list, &[])));
    SceneOutput {
        id: "p12_sepulcra_capture",
        width: w,
        height: h,
        rgba,
        ids,
        flash: None,
        stages: &["mesh.vert", "mesh.frag", "terrain.vert", "terrain.frag", "water.frag", "sprite.frag", "overlay.frag", "composite.frag", "fxaa.frag"],
        skipped: None,
    }
}

fn id_coverage_to_json(id: u32, c: &IdCoverage) -> Json {
    Json::obj([
        ("id", Json::Num(f64::from(id))),
        ("pixels", Json::Num(c.pixels as f64)),
        ("opaque_pixels", Json::Num(c.opaque_pixels as f64)),
        ("blended_pixels", Json::Num(c.blended_pixels as f64)),
        ("min", Json::arr([Json::Num(f64::from(c.min[0])), Json::Num(f64::from(c.min[1]))])),
        ("max", Json::arr([Json::Num(f64::from(c.max[0])), Json::Num(f64::from(c.max[1]))])),
        ("rasterized", c.rasterized.map_or(Json::Null, Json::Bool)),
        ("counted", Json::Bool(c.counted)),
        ("approx", Json::Bool(c.approx)),
    ])
}

fn encode_ids_json(s: &SceneOutput) -> Json {
    let (has_ids, blended_counted, width, height, ids_crc32, ids_arr, per_id_arr) = match &s.ids {
        Some((img, counts)) => {
            let mut raw = Vec::with_capacity(img.ids.len() * 4);
            for &id in &img.ids {
                raw.extend_from_slice(&id.to_le_bytes());
            }
            let crc = crc32(&raw);
            let ids_json: Vec<Json> = img.ids.iter().map(|&id| Json::Num(f64::from(id))).collect();
            let per_id: Vec<Json> = counts.per_id.iter().enumerate().map(|(i, c)| id_coverage_to_json((i + 1) as u32, c)).collect();
            (true, counts.blended_counted, img.width, img.height, crc, ids_json, per_id)
        }
        None => (false, false, s.width, s.height, 0, Vec::new(), Vec::new()),
    };
    let mut pairs = vec![
        ("scene", Json::Str(s.id.to_owned())),
        ("has_ids", Json::Bool(has_ids)),
        ("blended_counted", Json::Bool(blended_counted)),
        ("width", Json::Num(f64::from(width))),
        ("height", Json::Num(f64::from(height))),
        ("ids_crc32", Json::Num(f64::from(ids_crc32))),
        ("per_id", Json::Arr(per_id_arr)),
        ("ids", Json::Arr(ids_arr)),
    ];
    if let Some(f) = &s.flash {
        pairs.push(("flash_frame", Json::Num(f.frame as f64)));
        pairs.push(("flash_width", Json::Num(f64::from(f.width))));
        pairs.push(("flash_height", Json::Num(f64::from(f.height))));
        pairs.push(("flash_extent", Json::arr([Json::Num(f64::from(f.extent.0)), Json::Num(f64::from(f.extent.1))])));
        pairs.push(("flash_halfs", Json::Arr(f.halfs.iter().map(|&h| Json::Num(f64::from(h))).collect())));
    }
    Json::obj(pairs)
}

fn write_rgba8_file(path: &Path, width: u32, height: u32, rgba: &[u8]) {
    let mut buf = Vec::with_capacity(8 + rgba.len());
    buf.extend_from_slice(&width.to_le_bytes());
    buf.extend_from_slice(&height.to_le_bytes());
    buf.extend_from_slice(rgba);
    std::fs::write(path, buf).expect("write .rgba8");
}

fn read_rgba8_file(path: &Path) -> (u32, u32, Vec<u8>) {
    let data = std::fs::read(path).expect("read .rgba8");
    assert!(data.len() >= 8, "{}: truncated rgba8 header", path.display());
    let w = u32::from_le_bytes([data[0], data[1], data[2], data[3]]);
    let h = u32::from_le_bytes([data[4], data[5], data[6], data[7]]);
    let pixels = data[8..].to_vec();
    assert_eq!(pixels.len(), (w * h * 4) as usize, "{}: pixel byte count mismatch", path.display());
    (w, h, pixels)
}

fn write_baseline(dir: &Path, gpu: &Gpu, scenes: &[SceneOutput]) {
    std::fs::create_dir_all(dir).expect("create baseline dir");
    let mut covered = BTreeSet::new();
    let mut scene_entries = Vec::new();
    for s in scenes {
        if s.skipped.is_none() {
            write_rgba8_file(&dir.join(format!("{}.rgba8", s.id)), s.width, s.height, &s.rgba);
            let ids_json = encode_ids_json(s);
            std::fs::write(dir.join(format!("{}.ids.json", s.id)), ids_json.to_pretty()).expect("write .ids.json");
            for &st in s.stages {
                covered.insert(st);
            }
        }
        scene_entries.push(Json::obj([
            ("id", Json::Str(s.id.to_owned())),
            ("width", Json::Num(f64::from(s.width))),
            ("height", Json::Num(f64::from(s.height))),
            ("has_ids", Json::Bool(s.ids.is_some())),
            ("skipped", Json::Bool(s.skipped.is_some())),
            ("skip_reason", s.skipped.as_ref().map_or(Json::Null, |r| Json::Str(r.clone()))),
            ("stages", Json::Arr(s.stages.iter().map(|st| Json::Str((*st).to_owned())).collect())),
        ]));
    }
    let a = gpu.adapter();
    let manifest = Json::obj([
        ("format_version", Json::Num(1.0)),
        (
            "adapter",
            Json::obj([
                ("name", Json::Str(a.name.clone())),
                ("vendor_id", Json::Num(f64::from(a.vendor_id))),
                ("device_id", Json::Num(f64::from(a.device_id))),
                ("kind", Json::Str(format!("{:?}", a.kind))),
                ("api_version", Json::Str(format!("{}.{}.{}", a.api_version.0, a.api_version.1, a.api_version.2))),
                ("driver_version", Json::Num(f64::from(a.driver_version))),
            ]),
        ),
        ("fragment_atomics", Json::Bool(gpu.ids_count_blended())),
        ("scenes", Json::Arr(scene_entries)),
        ("stages_covered", Json::Arr(covered.iter().map(|st| Json::Str((*st).to_owned())).collect())),
    ]);
    std::fs::write(dir.join("manifest.json"), manifest.to_pretty()).expect("write manifest.json");

    let expected: BTreeSet<&str> = EXPECTED_STAGES.iter().copied().collect();
    let missing: Vec<&str> = expected.difference(&covered).copied().collect();
    eprintln!("shader_parity[capture]: wrote {} scenes to {} ({}/58 stages covered)", scenes.len(), dir.display(), covered.len());
    assert!(missing.is_empty(), "missing shader stages in baseline capture: {missing:?}");
}

fn verify_against_baseline(dir: &Path, scenes: &[SceneOutput]) {
    let manifest_text = std::fs::read_to_string(dir.join("manifest.json")).expect("read manifest.json");
    let manifest = Json::parse(&manifest_text).expect("parse manifest.json");
    let base_scenes = manifest.get("scenes").and_then(Json::as_array).expect("manifest.scenes");
    for s in scenes {
        let base_meta = base_scenes
            .iter()
            .find(|entry| entry.get("id").and_then(Json::as_str) == Some(s.id))
            .unwrap_or_else(|| panic!("scene {} missing from manifest.json", s.id));
        let base_skipped = base_meta.get("skipped").and_then(Json::as_bool).unwrap_or(false);
        if base_skipped || s.skipped.is_some() {
            assert_eq!(
                base_skipped,
                s.skipped.is_some(),
                "scene {}: baseline skipped={base_skipped}, current skipped={:?}",
                s.id,
                s.skipped
            );
            continue;
        }

        let (bw, bh, base_rgba) = read_rgba8_file(&dir.join(format!("{}.rgba8", s.id)));
        assert_eq!((s.width, s.height), (bw, bh), "scene {}: dimension mismatch", s.id);
        let mut worst_diff = 0u8;
        let mut diff_pixels = 0usize;
        for (idx, (new_px, base_px)) in s.rgba.as_chunks::<4>().0.iter().zip(base_rgba.as_chunks::<4>().0).enumerate() {
            let d = (0..4).map(|c| new_px[c].abs_diff(base_px[c])).max().unwrap();
            if d > 0 {
                diff_pixels += 1;
                worst_diff = worst_diff.max(d);
            }
            assert!(
                d <= 1,
                "scene {}: pixel ({}, {}) exceeds 1 LSB tolerance: new={new_px:?}, base={base_px:?}",
                s.id,
                idx as u32 % bw,
                idx as u32 / bw
            );
        }

        let ids_text = std::fs::read_to_string(dir.join(format!("{}.ids.json", s.id))).expect("read .ids.json");
        let base_ids = Json::parse(&ids_text).expect("parse .ids.json");
        let cur_ids = encode_ids_json(s);
        assert_eq!(cur_ids.get("has_ids"), base_ids.get("has_ids"), "scene {}: has_ids mismatch", s.id);
        assert_eq!(cur_ids.get("blended_counted"), base_ids.get("blended_counted"), "scene {}: blended_counted mismatch", s.id);
        assert_eq!(cur_ids.get("ids_crc32"), base_ids.get("ids_crc32"), "scene {}: ids_crc32 mismatch", s.id);
        assert_eq!(cur_ids.get("per_id"), base_ids.get("per_id"), "scene {}: IdCounts per_id mismatch", s.id);
        assert_eq!(cur_ids.get("ids"), base_ids.get("ids"), "scene {}: IdImage pixels mismatch", s.id);

        if let Some(cur_flash) = &s.flash {
            let base_halfs = base_ids.get("flash_halfs").and_then(Json::as_array).expect("flash_halfs");
            assert_eq!(cur_flash.halfs.len(), base_halfs.len(), "p09: flash_halfs len mismatch");
            for (i, (&cur_h, base_v)) in cur_flash.halfs.iter().zip(base_halfs).enumerate() {
                let bh = base_v.as_u64().expect("u16") as u16;
                let df = (f16_to_f32(cur_h) - f16_to_f32(bh)).abs();
                assert!(df <= 1.0 / 255.0 + 1e-4, "p09: flash half[{i}] drifted: cur={cur_h} vs base={bh} (diff={df})");
            }
        }
        eprintln!(
            "shader_parity[verify]: {} ({}x{}) OK — diff_pixels={}, worst_ch_diff={}, ids_crc={:?}",
            s.id,
            s.width,
            s.height,
            diff_pixels,
            worst_diff,
            cur_ids.get("ids_crc32").and_then(Json::as_u64)
        );
    }
}

#[test]
fn all_58_shaders_match_parity_baseline() {
    let dir = baseline_dir();
    let Some(mode) = resolve_mode(&dir) else {
        eprintln!("shader_parity: SKIPPED — no baseline at {} and SPECULA_PARITY_MODE is unset", dir.display());
        return;
    };
    if !specula_gpu::is_available() {
        eprintln!("shader_parity: SKIPPED — Vulkan is not available");
        return;
    }
    let adapters = match specula_gpu::enumerate_adapters() {
        Ok(a) if !a.is_empty() => a,
        other => {
            eprintln!("shader_parity: SKIPPED — no Vulkan adapters ({other:?})");
            return;
        }
    };
    let mut gpu = match Gpu::new(&GpuOptions { validation: Validation::On, adapter: AdapterPreference::HighPerformance, ..Default::default() }) {
        Ok(g) => g,
        Err(e) => {
            eprintln!("shader_parity: validation unavailable ({e}); running without it");
            Gpu::new(&GpuOptions { validation: Validation::Off, adapter: AdapterPreference::HighPerformance, ..Default::default() }).expect("Gpu::new")
        }
    };
    let adapter_idx = gpu.adapter().index;
    eprintln!(
        "shader_parity: adapter {} ({}, {:?}, {} total), validation {}, fragment_atomics {}",
        adapter_idx,
        gpu.adapter().name,
        gpu.adapter().kind,
        adapters.len(),
        if gpu.validation_enabled() { "on" } else { "off" },
        gpu.ids_count_blended()
    );

    // Prepare all optional pipeline sets synchronously ahead of rendering.
    gpu.prepare_variants(true, true).unwrap();
    gpu.prepare_terrain_pipelines().unwrap();
    gpu.prepare_form_pipelines().unwrap();
    gpu.request_gi_variants(GiQuality::High);
    {
        let _watchdog = specula_core::Watchdog::arm("shader_parity GI pipeline build");
        let variants = gpu.wait_for_pipelines();
        assert!(variants.gi_pixel && variants.failed.is_none(), "GI High variants failed: {variants:?}");
    }

    let assets = SharedAssets::new(&mut gpu);
    let mut scenes = vec![
        scene_p01(&mut gpu, &assets),
        scene_p02(&mut gpu, &assets),
        scene_p03(&mut gpu, &assets),
        scene_p04(&mut gpu, &assets),
        scene_p05(&mut gpu, &assets),
        scene_p06(&mut gpu, &assets),
        scene_p07(&mut gpu, &assets),
        scene_p08(&mut gpu, &assets),
        scene_p10(&mut gpu, &assets),
        scene_p11(&mut gpu, &assets),
        scene_p12(&mut gpu, &assets),
    ];

    let early_msgs = gpu.take_validation_messages();
    assert!(early_msgs.is_empty(), "shader_parity: unexpected Vulkan validation messages: {early_msgs:#?}");

    if mode == Mode::Capture {
        // Capture window flash scene using its own Gpu after closing offscreen Gpu?
        // First capture p09 right after closing `gpu`? We need `gpu`'s adapter info for manifest.
        let p09 = scene_p09(AdapterPreference::Index(adapter_idx));
        scenes.insert(8, p09);
        write_baseline(&dir, &gpu, &scenes);
    } else {
        let p09 = scene_p09(AdapterPreference::Index(adapter_idx));
        scenes.insert(8, p09);
        verify_against_baseline(&dir, &scenes);
    }

    let close_msgs = gpu.close();
    let close_errs: Vec<_> = close_msgs.into_iter().filter(|m| m.severity == Severity::Error).collect();
    assert!(close_errs.is_empty(), "shader_parity: Vulkan validation errors on close: {close_errs:#?}");
}
