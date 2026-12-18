//! Bidirectional Binary & ASCII STL codecs with safe binary-size auto-detection
//! (`84 + 50 * tri_count` immune to `"solid "` header false positives) and deterministic
//! quantized vertex welding on import.

use std::collections::BTreeMap;
use std::fmt::Write as _;

use specula_asset_ir::codec::{
    AssetExporter, AssetImporter, CodecError, ExportArtifact, ExportOptions, FormatCapabilities,
    ImportOptions, ImportOutcome,
};
use specula_asset_ir::ir::{AssetIR, CoordinateSystem, GeometryIR, SubmeshIR, ASSET_IR_VERSION};
use specula_asset_ir::provenance::ProvenanceTableIR;
use specula_core::dmath;
use specula_model::math3;

/// Detected STL encoding format.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum StlFormat {
    Binary,
    Ascii,
}

/// Binary STL exporter (`.stl`).
#[derive(Clone, Copy, Debug, Default)]
pub struct StlBinaryCodec;

/// ASCII STL exporter (`stl_ascii`).
#[derive(Clone, Copy, Debug, Default)]
pub struct StlAsciiCodec;

/// Auto-detecting STL importer supporting both Binary and ASCII STL.
#[derive(Clone, Copy, Debug, Default)]
pub struct StlCodec;

fn caps(format_id: &str, display_name: &str, import: bool, export: bool) -> FormatCapabilities {
    FormatCapabilities {
        format_id: format_id.to_owned(),
        display_name: display_name.to_owned(),
        file_extensions: vec!["stl".to_owned()],
        supports_import: import,
        supports_export: export,
        supports_skinning: false,
        max_skin_influences: 0,
        max_uv_channels: 0,
        supports_vertex_colors: false,
        supports_tangents: false,
        supports_sockets: false,
        supports_colliders: false,
        supports_material_swaps: false,
        max_vertices_per_submesh: None,
    }
}

/// Safely classifies STL bytes as [`StlFormat::Binary`] or [`StlFormat::Ascii`] without falling
/// for binary STLs whose 80-byte header begins with `"solid "`.
pub fn detect_stl_format(bytes: &[u8]) -> Result<StlFormat, CodecError> {
    if bytes.is_empty() {
        return Err(CodecError::invalid_data("stl", "empty STL payload"));
    }
    let matches_binary_len = if bytes.len() >= 84 {
        let tri_count = u32::from_le_bytes([bytes[80], bytes[81], bytes[82], bytes[83]]) as u64;
        84u64.saturating_add(tri_count.saturating_mul(50)) == bytes.len() as u64
    } else {
        false
    };

    let looks_like_ascii = std::str::from_utf8(bytes).ok().is_some_and(|text| {
        let trimmed = text.trim_start();
        let starts_solid = trimmed.len() >= 5 && trimmed[..5].eq_ignore_ascii_case("solid");
        if !starts_solid {
            return false;
        }
        let lower = trimmed.to_ascii_lowercase();
        lower.contains("endsolid") && (lower.contains("facet") || bytes.len() < 84)
    });

    if matches_binary_len && !looks_like_ascii {
        Ok(StlFormat::Binary)
    } else if looks_like_ascii {
        Ok(StlFormat::Ascii)
    } else if matches_binary_len {
        Ok(StlFormat::Binary)
    } else {
        Err(CodecError::invalid_data(
            "stl",
            format!("unrecognized STL format ({} bytes)", bytes.len()),
        ))
    }
}

fn safe_solid_name(id: &str) -> String {
    let clean: String = id
        .chars()
        .map(|c| if c.is_ascii_alphanumeric() || c == '_' || c == '-' { c } else { '_' })
        .collect();
    if clean.is_empty() { "specula_mesh".to_owned() } else { clean }
}

fn face_normal(a: [f32; 3], b: [f32; 3], c: [f32; 3]) -> [f32; 3] {
    let n = math3::normalize(math3::tri_normal(a, b, c));
    if math3::dot(n, n) > 0.5 { n } else { [0.0, 1.0, 0.0] }
}

// ── Binary Export ───────────────────────────────────────────────────────────────────────────

impl AssetExporter for StlBinaryCodec {
    fn capabilities(&self) -> FormatCapabilities {
        caps("stl", "Binary STL (.stl)", false, true)
    }

    fn export(&self, asset: &AssetIR, _options: &ExportOptions) -> Result<ExportArtifact, CodecError> {
        let geom = &asset.geometry;
        let tris = geom.indices.as_chunks::<3>().0;
        if geom.positions.is_empty() || tris.is_empty() {
            return Err(CodecError::invalid_data("geometry", "STL export requires non-empty triangles"));
        }
        let tri_count = u32::try_from(tris.len())
            .map_err(|_| CodecError::limit_exceeded("stl", "triangle count exceeds u32"))?;

        let mut out = Vec::with_capacity(84 + tris.len() * 50);
        // Header intentionally does not start with "solid".
        let mut header = [0u8; 80];
        let tag = format!("Specula AssetIR Binary STL: {}", safe_solid_name(&asset.id));
        let tag_bytes = tag.as_bytes();
        let copy_len = tag_bytes.len().min(80);
        header[..copy_len].copy_from_slice(&tag_bytes[..copy_len]);
        out.extend_from_slice(&header);
        out.extend_from_slice(&tri_count.to_le_bytes());

        for &[ia, ib, ic] in tris {
            let (a, b, c) = (ia as usize, ib as usize, ic as usize);
            if a >= geom.positions.len() || b >= geom.positions.len() || c >= geom.positions.len() {
                return Err(CodecError::invalid_data("geometry.indices", "triangle index out of bounds"));
            }
            let (pa, pb, pc) = (geom.positions[a], geom.positions[b], geom.positions[c]);
            let n = face_normal(pa, pb, pc);
            for v in [n, pa, pb, pc] {
                for comp in v {
                    out.extend_from_slice(&comp.to_le_bytes());
                }
            }
            out.extend_from_slice(&0u16.to_le_bytes());
        }

        Ok(ExportArtifact {
            format_id: "stl".to_owned(),
            primary_extension: "stl".to_owned(),
            primary_bytes: out,
            sidecars: BTreeMap::new(),
            warnings: Vec::new(),
        })
    }
}

// ── ASCII Export ────────────────────────────────────────────────────────────────────────────

impl AssetExporter for StlAsciiCodec {
    fn capabilities(&self) -> FormatCapabilities {
        caps("stl_ascii", "ASCII STL (.stl)", false, true)
    }

    fn export(&self, asset: &AssetIR, _options: &ExportOptions) -> Result<ExportArtifact, CodecError> {
        let geom = &asset.geometry;
        let tris = geom.indices.as_chunks::<3>().0;
        if geom.positions.is_empty() || tris.is_empty() {
            return Err(CodecError::invalid_data("geometry", "STL export requires non-empty triangles"));
        }
        let name = safe_solid_name(&asset.id);
        let mut out = String::new();
        let _ = writeln!(out, "solid {name}");
        for &[ia, ib, ic] in tris {
            let (a, b, c) = (ia as usize, ib as usize, ic as usize);
            if a >= geom.positions.len() || b >= geom.positions.len() || c >= geom.positions.len() {
                return Err(CodecError::invalid_data("geometry.indices", "triangle index out of bounds"));
            }
            let (pa, pb, pc) = (geom.positions[a], geom.positions[b], geom.positions[c]);
            let n = face_normal(pa, pb, pc);
            let _ = writeln!(out, "  facet normal {} {} {}", n[0], n[1], n[2]);
            let _ = writeln!(out, "    outer loop");
            let _ = writeln!(out, "      vertex {} {} {}", pa[0], pa[1], pa[2]);
            let _ = writeln!(out, "      vertex {} {} {}", pb[0], pb[1], pb[2]);
            let _ = writeln!(out, "      vertex {} {} {}", pc[0], pc[1], pc[2]);
            let _ = writeln!(out, "    endloop");
            let _ = writeln!(out, "  endfacet");
        }
        let _ = writeln!(out, "endsolid {name}");

        Ok(ExportArtifact {
            format_id: "stl_ascii".to_owned(),
            primary_extension: "stl".to_owned(),
            primary_bytes: out.into_bytes(),
            sidecars: BTreeMap::new(),
            warnings: Vec::new(),
        })
    }
}

// ── Import (Binary & ASCII + Deterministic Quantized Welding) ───────────────────────────────

fn read_f32_le(bytes: &[u8], off: usize) -> f32 {
    f32::from_le_bytes([bytes[off], bytes[off + 1], bytes[off + 2], bytes[off + 3]])
}

fn read_v3_le(bytes: &[u8], off: usize) -> [f32; 3] {
    [read_f32_le(bytes, off), read_f32_le(bytes, off + 4), read_f32_le(bytes, off + 8)]
}

#[inline]
fn quant(v: f32, inv_eps: f64) -> i64 {
    dmath::round_f64(f64::from(v) * inv_eps) as i64
}

fn weld_stl_triangles(
    id: String,
    raw_tris: &[([f32; 3], [[f32; 3]; 3])],
    options: &ImportOptions,
) -> Result<AssetIR, CodecError> {
    let mut positions: Vec<[f32; 3]> = Vec::new();
    let mut normals: Vec<[f32; 3]> = Vec::new();
    let mut indices: Vec<u32> = Vec::with_capacity(raw_tris.len() * 3);
    // Weld by quantized (position, face_normal) so coplanar vertices share indices while hard edges stay crisp.
    let mut weld_map: BTreeMap<[i64; 6], u32> = BTreeMap::new();
    let inv_pos = 1e6f64;
    let inv_norm = 1e4f64;

    for &(raw_n, verts) in raw_tris {
        let n = if raw_n.iter().all(|v| v.is_finite()) && math3::dot(raw_n, raw_n) > 1e-6 {
            math3::normalize(raw_n)
        } else {
            face_normal(verts[0], verts[1], verts[2])
        };
        let qn = [quant(n[0], inv_norm), quant(n[1], inv_norm), quant(n[2], inv_norm)];
        for v in verts {
            if !v.iter().all(|c| c.is_finite()) {
                return Err(CodecError::invalid_data("stl", "non-finite vertex coordinate in STL"));
            }
            let key = [quant(v[0], inv_pos), quant(v[1], inv_pos), quant(v[2], inv_pos), qn[0], qn[1], qn[2]];
            let idx = match weld_map.get(&key) {
                Some(&existing) => existing,
                None => {
                    if positions.len() >= options.limits.max_vertices {
                        return Err(CodecError::limit_exceeded("geometry.positions", "vertex limit exceeded"));
                    }
                    let id_v = positions.len() as u32;
                    positions.push(v);
                    normals.push(n);
                    weld_map.insert(key, id_v);
                    id_v
                }
            };
            indices.push(idx);
        }
    }

    let idx_len = indices.len() as u32;
    let mut asset = AssetIR {
        version: ASSET_IR_VERSION,
        id: id.clone(),
        coordinate_system: CoordinateSystem::RightHandedYUpMeters,
        geometry: GeometryIR {
            positions,
            normals,
            tangents: Vec::new(),
            bitangents: Vec::new(),
            uv_channels: Vec::new(),
            colors: Vec::new(),
            skin: None,
            indices,
            submeshes: vec![SubmeshIR {
                name: id,
                material_index: 0,
                first_index: 0,
                index_count: idx_len,
                zone_bit: None,
            }],
        },
        lods: Vec::new(),
        lod_ratios: Vec::new(),
        skeleton: None,
        sockets: Vec::new(),
        materials: vec![specula_asset_ir::ir::MaterialSlotIR {
            name: "stl_default".to_owned(),
            ..specula_asset_ir::ir::MaterialSlotIR::default()
        }],
        textures: Vec::new(),
        colliders: Vec::new(),
        provenance: None,
        metadata: BTreeMap::new(),
    };
    if options.canonicalize {
        asset.canonicalize();
    }
    asset.provenance = Some(ProvenanceTableIR::generate_synthetic(&asset));
    Ok(asset)
}

impl AssetImporter for StlCodec {
    fn capabilities(&self) -> FormatCapabilities {
        caps("stl", "Binary/ASCII STL (.stl)", true, false)
    }

    fn import(
        &self,
        primary_bytes: &[u8],
        _sidecars: &BTreeMap<String, Vec<u8>>,
        options: &ImportOptions,
    ) -> Result<ImportOutcome, CodecError> {
        let format = detect_stl_format(primary_bytes)?;
        match format {
            StlFormat::Binary => {
                let tri_count = u32::from_le_bytes([
                    primary_bytes[80],
                    primary_bytes[81],
                    primary_bytes[82],
                    primary_bytes[83],
                ]) as usize;
                if tri_count > options.limits.max_triangles {
                    return Err(CodecError::limit_exceeded("stl", "binary STL triangle limit exceeded"));
                }
                let mut tris = Vec::with_capacity(tri_count);
                for i in 0..tri_count {
                    let base = 84 + i * 50;
                    let n = read_v3_le(primary_bytes, base);
                    let v0 = read_v3_le(primary_bytes, base + 12);
                    let v1 = read_v3_le(primary_bytes, base + 24);
                    let v2 = read_v3_le(primary_bytes, base + 36);
                    tris.push((n, [v0, v1, v2]));
                }
                let header_str = std::str::from_utf8(&primary_bytes[..80]).unwrap_or("").trim_end_matches('\0');
                let id = header_str
                    .strip_prefix("Specula AssetIR Binary STL: ")
                    .map(str::trim)
                    .filter(|s| !s.is_empty())
                    .unwrap_or("stl_binary")
                    .to_owned();
                let asset = weld_stl_triangles(id, &tris, options)?;
                Ok(ImportOutcome { asset, warnings: Vec::new() })
            }
            StlFormat::Ascii => {
                let text = std::str::from_utf8(primary_bytes)
                    .map_err(|e| CodecError::invalid_data("stl", format!("invalid UTF-8: {e}")))?;
                let mut id = "stl_ascii".to_owned();
                let mut tris = Vec::new();
                let mut cur_n = [0.0f32; 3];
                let mut loop_verts: Vec<[f32; 3]> = Vec::with_capacity(3);

                for (line_no, raw_line) in text.lines().enumerate() {
                    let line = raw_line.trim();
                    if line.is_empty() {
                        continue;
                    }
                    let mut toks = line.split_whitespace();
                    let Some(cmd) = toks.next() else { continue };
                    if cmd.eq_ignore_ascii_case("solid") {
                        if let Some(name) = toks.next() {
                            id = name.to_owned();
                        }
                    } else if cmd.eq_ignore_ascii_case("facet") {
                        let _ = toks.next(); // "normal"
                        let f: Vec<f32> = toks.filter_map(|t| t.parse::<f32>().ok()).collect();
                        if f.len() >= 3 {
                            cur_n = [f[0], f[1], f[2]];
                        }
                        loop_verts.clear();
                    } else if cmd.eq_ignore_ascii_case("vertex") {
                        let f: Vec<f32> = toks.filter_map(|t| t.parse::<f32>().ok()).collect();
                        if f.len() < 3 {
                            return Err(CodecError::invalid_data(
                                format!("stl:{}", line_no + 1),
                                "vertex requires 3 floats",
                            ));
                        }
                        loop_verts.push([f[0], f[1], f[2]]);
                    } else if cmd.eq_ignore_ascii_case("endfacet") {
                        if loop_verts.len() == 3 {
                            if tris.len() >= options.limits.max_triangles {
                                return Err(CodecError::limit_exceeded("stl", "ASCII STL triangle limit exceeded"));
                            }
                            tris.push((cur_n, [loop_verts[0], loop_verts[1], loop_verts[2]]));
                        }
                        loop_verts.clear();
                    }
                }
                let asset = weld_stl_triangles(id, &tris, options)?;
                Ok(ImportOutcome { asset, warnings: Vec::new() })
            }
        }
    }
}
