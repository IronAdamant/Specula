//! Bidirectional Wavefront `.obj` + `.mtl` codec with deterministic 2D-projected ear-clipping
//! triangulation for quads/n-gons, PBR `.mtl` keys, and `# specula_socket` / `# specula_swap`
//! comment directives for lossless round-trips while remaining 100% standard OBJ/MTL.

use std::collections::BTreeMap;
use std::fmt::Write as _;

use specula_asset_ir::codec::{
    AssetExporter, AssetImporter, CodecError, CodecWarning, ExportArtifact, ExportOptions,
    FormatCapabilities, ImportOptions, ImportOutcome,
};
use specula_asset_ir::ir::{
    AlphaModeIR, AssetIR, CoordinateSystem, GeometryIR, MaterialSlotIR, MaterialSwapRef, SocketIR,
    SubmeshIR, SweepEnvelope, ASSET_IR_VERSION,
};
use specula_asset_ir::provenance::ProvenanceTableIR;
use specula_model::math3;

/// Wavefront `.obj` + `.mtl` bidirectional codec.
#[derive(Clone, Copy, Debug, Default)]
pub struct ObjCodec;

impl ObjCodec {
    fn caps() -> FormatCapabilities {
        FormatCapabilities {
            format_id: "obj".to_owned(),
            display_name: "Wavefront OBJ/MTL (.obj)".to_owned(),
            file_extensions: vec!["obj".to_owned()],
            supports_import: true,
            supports_export: true,
            supports_skinning: false,
            max_skin_influences: 0,
            max_uv_channels: 1,
            supports_vertex_colors: false,
            supports_tangents: false,
            supports_sockets: true,
            supports_colliders: false,
            supports_material_swaps: true,
            max_vertices_per_submesh: None,
        }
    }
}

fn safe_stem(id: &str) -> String {
    let clean: String = id
        .chars()
        .map(|c| if c.is_ascii_alphanumeric() || c == '_' || c == '-' { c } else { '_' })
        .collect();
    if clean.is_empty() { "asset".to_owned() } else { clean }
}

fn encode_token(s: &str) -> String {
    let mut out = String::with_capacity(s.len());
    for b in s.bytes() {
        if b.is_ascii_alphanumeric() || matches!(b, b'_' | b'-' | b'.' | b'/') {
            out.push(b as char);
        } else {
            let _ = write!(out, "%{b:02X}");
        }
    }
    if out.is_empty() { "-".to_owned() } else { out }
}

fn decode_token(s: &str) -> String {
    let bytes = s.as_bytes();
    let mut out = Vec::with_capacity(bytes.len());
    let mut i = 0;
    while i < bytes.len() {
        if bytes[i] == b'%' && i + 2 < bytes.len() {
            if let Ok(hex_str) = std::str::from_utf8(&bytes[i + 1..i + 3]) {
                if let Ok(val) = u8::from_str_radix(hex_str, 16) {
                    out.push(val);
                    i += 3;
                    continue;
                }
            }
        }
        out.push(bytes[i]);
        i += 1;
    }
    String::from_utf8(out).unwrap_or_else(|_| s.to_owned())
}

// ── Export ──────────────────────────────────────────────────────────────────────────────────

impl AssetExporter for ObjCodec {
    fn capabilities(&self) -> FormatCapabilities {
        ObjCodec::caps()
    }

    fn export(&self, asset: &AssetIR, options: &ExportOptions) -> Result<ExportArtifact, CodecError> {
        let geom = &asset.geometry;
        if geom.positions.is_empty() || geom.indices.is_empty() {
            return Err(CodecError::invalid_data("geometry", "OBJ export requires non-empty geometry"));
        }
        let mut obj = String::new();
        let mut sidecars = BTreeMap::new();
        let mut warnings = Vec::new();
        if geom.uv_channels.len() > 1 {
            warnings.push(CodecWarning::new(
                "obj_single_uv",
                "geometry.uv_channels",
                "OBJ supports 1 UV channel; exporting uv_channels[0] only",
            ));
        }

        let _ = writeln!(obj, "# specula_asset_ir {}", encode_token(&asset.id));
        let mtl_name = format!("{}.mtl", safe_stem(&asset.id));
        if !asset.materials.is_empty() {
            let _ = writeln!(obj, "mtllib {mtl_name}");
            sidecars.insert(mtl_name, build_mtl(asset));
        }

        for p in &geom.positions {
            let _ = writeln!(obj, "v {} {} {}", p[0], p[1], p[2]);
        }
        let has_uv = geom.uv_channels.first().is_some_and(|c| c.len() == geom.positions.len());
        if let Some(uv0) = geom.uv_channels.first().filter(|c| c.len() == geom.positions.len()) {
            for uv in uv0 {
                // Standard OBJ V origin is bottom-left.
                let _ = writeln!(obj, "vt {} {}", uv[0], 1.0 - uv[1]);
            }
        }
        let has_n = geom.normals.len() == geom.positions.len();
        if has_n {
            for n in &geom.normals {
                let _ = writeln!(obj, "vn {} {} {}", n[0], n[1], n[2]);
            }
        }

        let subs = if geom.submeshes.is_empty() {
            vec![SubmeshIR {
                name: asset.id.clone(),
                material_index: 0,
                first_index: 0,
                index_count: geom.indices.len() as u32,
                zone_bit: None,
            }]
        } else {
            geom.submeshes.clone()
        };

        for sub in &subs {
            let _ = writeln!(obj, "o {}", sub.name);
            if let Some(mat) = asset.materials.get(sub.material_index) {
                let _ = writeln!(obj, "usemtl {}", mat.name);
            }
            let start = sub.first_index as usize;
            let end = start.saturating_add(sub.index_count as usize).min(geom.indices.len());
            for &[a, b, c] in geom.indices[start..end].as_chunks::<3>().0 {
                let (i1, i2, i3) = (a + 1, b + 1, c + 1);
                match (has_uv, has_n) {
                    (true, true) => {
                        let _ = writeln!(obj, "f {i1}/{i1}/{i1} {i2}/{i2}/{i2} {i3}/{i3}/{i3}");
                    }
                    (true, false) => {
                        let _ = writeln!(obj, "f {i1}/{i1} {i2}/{i2} {i3}/{i3}");
                    }
                    (false, true) => {
                        let _ = writeln!(obj, "f {i1}//{i1} {i2}//{i2} {i3}//{i3}");
                    }
                    (false, false) => {
                        let _ = writeln!(obj, "f {i1} {i2} {i3}");
                    }
                }
            }
        }

        if options.include_sockets {
            for s in &asset.sockets {
                let parent = s.parent_joint.as_deref().map_or("-".to_owned(), encode_token);
                let _ = write!(
                    obj,
                    "# specula_socket {} {} {} {} {} {} {} {} {} {} {} {} {}",
                    encode_token(&s.name),
                    parent,
                    s.position[0],
                    s.position[1],
                    s.position[2],
                    s.rotation[0],
                    s.rotation[1],
                    s.rotation[2],
                    s.rotation[3],
                    s.scale[0],
                    s.scale[1],
                    s.scale[2],
                    s.radius_m
                );
                if let Some(env) = &s.sweep_envelope {
                    let _ = write!(
                        obj,
                        " sweep={},{},{},{},{},{},{}",
                        env.pitch_deg[0],
                        env.pitch_deg[1],
                        env.yaw_deg[0],
                        env.yaw_deg[1],
                        env.fold_deg[0],
                        env.fold_deg[1],
                        env.swept_radius_m
                    );
                }
                for (k, v) in &s.tags {
                    let _ = write!(obj, " {}={}", encode_token(k), encode_token(v));
                }
                obj.push('\n');
            }
        }

        Ok(ExportArtifact {
            format_id: "obj".to_owned(),
            primary_extension: "obj".to_owned(),
            primary_bytes: obj.into_bytes(),
            sidecars,
            warnings,
        })
    }
}

fn build_mtl(asset: &AssetIR) -> Vec<u8> {
    let mut mtl = String::new();
    let _ = writeln!(mtl, "# Specula AssetIR MTL");
    for m in &asset.materials {
        let _ = writeln!(mtl, "newmtl {}", m.name);
        let _ = writeln!(
            mtl,
            "Kd {} {} {}",
            m.base_color_factor[0], m.base_color_factor[1], m.base_color_factor[2]
        );
        let _ = writeln!(mtl, "d {}", m.base_color_factor[3]);
        let _ = writeln!(mtl, "Pr {}", m.roughness_factor);
        let _ = writeln!(mtl, "Pm {}", m.metallic_factor);
        let _ = writeln!(
            mtl,
            "Ke {} {} {}",
            m.emissive_factor[0], m.emissive_factor[1], m.emissive_factor[2]
        );
        if let Some(uri) = m.base_color_texture.and_then(|i| asset.textures.get(i)).and_then(|t| t.uri.as_deref()) {
            let _ = writeln!(mtl, "map_Kd {uri}");
        }
        if let Some(uri) = m.normal_texture.and_then(|i| asset.textures.get(i)).and_then(|t| t.uri.as_deref()) {
            let _ = writeln!(mtl, "norm {uri}");
        }
        for (sk, sw) in &m.material_swaps {
            let label = sw.label.as_deref().map_or("-".to_owned(), encode_token);
            let _ = write!(
                mtl,
                "# specula_swap {} {} {}",
                encode_token(sk),
                encode_token(&sw.target_material),
                label
            );
            for (tk, tv) in &sw.tags {
                let _ = write!(mtl, " {}={}", encode_token(tk), encode_token(tv));
            }
            mtl.push('\n');
        }
        mtl.push('\n');
    }
    mtl.into_bytes()
}

// ── Ear-clipping triangulation for quads & n-gons ───────────────────────────────────────────

fn point_in_tri_2d(p: [f64; 2], a: [f64; 2], b: [f64; 2], c: [f64; 2]) -> bool {
    let cross = |u: [f64; 2], v: [f64; 2], w: [f64; 2]| {
        (v[0] - u[0]) * (w[1] - u[1]) - (v[1] - u[1]) * (w[0] - u[0])
    };
    let c1 = cross(a, b, p);
    let c2 = cross(b, c, p);
    let c3 = cross(c, a, p);
    c1 >= -1e-12 && c2 >= -1e-12 && c3 >= -1e-12
}

/// Deterministically triangulates a polygon `corners` (3+ indices into `raw_positions`) via
/// 2D Newell-plane projection + ear clipping (handles both convex and concave polygons).
fn ear_clip_polygon<T: Copy>(corners: &[T], pos_of: impl Fn(T) -> [f32; 3]) -> Vec<[T; 3]> {
    let n = corners.len();
    if n < 3 {
        return Vec::new();
    }
    if n == 3 {
        return vec![[corners[0], corners[1], corners[2]]];
    }
    let pts: Vec<[f32; 3]> = corners.iter().map(|&c| pos_of(c)).collect();
    // Newell polygon normal.
    let mut normal = [0.0f64; 3];
    for i in 0..n {
        let cur = pts[i];
        let nxt = pts[(i + 1) % n];
        normal[0] += f64::from(cur[1] - nxt[1]) * f64::from(cur[2] + nxt[2]);
        normal[1] += f64::from(cur[2] - nxt[2]) * f64::from(cur[0] + nxt[0]);
        normal[2] += f64::from(cur[0] - nxt[0]) * f64::from(cur[1] + nxt[1]);
    }
    let ax = normal[0].abs();
    let ay = normal[1].abs();
    let az = normal[2].abs();
    let project = |p: [f32; 3]| -> [f64; 2] {
        if ax >= ay && ax >= az {
            let sign = if normal[0] >= 0.0 { 1.0 } else { -1.0 };
            [f64::from(p[1]), sign * f64::from(p[2])]
        } else if ay >= az {
            let sign = if normal[1] >= 0.0 { 1.0 } else { -1.0 };
            [f64::from(p[2]), sign * f64::from(p[0])]
        } else {
            let sign = if normal[2] >= 0.0 { 1.0 } else { -1.0 };
            [f64::from(p[0]), sign * f64::from(p[1])]
        }
    };
    let p2: Vec<[f64; 2]> = pts.iter().map(|&p| project(p)).collect();

    // Verify 2D signed area is positive; if negative, flip Y for ear test while keeping original winding.
    let mut area2 = 0.0f64;
    for i in 0..n {
        let a = p2[i];
        let b = p2[(i + 1) % n];
        area2 += a[0] * b[1] - b[0] * a[1];
    }
    let y_flip = if area2 < 0.0 { -1.0 } else { 1.0 };
    let uv: Vec<[f64; 2]> = p2.into_iter().map(|[x, y]| [x, y * y_flip]).collect();

    let mut rem: Vec<usize> = (0..n).collect();
    let mut tris = Vec::with_capacity(n - 2);
    while rem.len() > 3 {
        let m = rem.len();
        let mut clipped = false;
        for idx in 0..m {
            let prev = rem[(idx + m - 1) % m];
            let curr = rem[idx];
            let next = rem[(idx + 1) % m];
            let (a, b, c) = (uv[prev], uv[curr], uv[next]);
            let cross = (b[0] - a[0]) * (c[1] - a[1]) - (b[1] - a[1]) * (c[0] - a[0]);
            if cross <= 1e-12 {
                continue;
            }
            let any_inside = rem.iter().any(|&other| {
                other != prev && other != curr && other != next && point_in_tri_2d(uv[other], a, b, c)
            });
            if !any_inside {
                tris.push([corners[prev], corners[curr], corners[next]]);
                rem.remove(idx);
                clipped = true;
                break;
            }
        }
        if !clipped {
            // Degenerate polygon fallback: deterministic fan from remaining[0].
            for k in 1..(rem.len() - 1) {
                tris.push([corners[rem[0]], corners[rem[k]], corners[rem[k + 1]]]);
            }
            return tris;
        }
    }
    if rem.len() == 3 {
        tris.push([corners[rem[0]], corners[rem[1]], corners[rem[2]]]);
    }
    tris
}

// ── Import ──────────────────────────────────────────────────────────────────────────────────

fn resolve_obj_index(raw: i64, len: usize) -> Option<usize> {
    if raw > 0 {
        let idx = (raw - 1) as usize;
        (idx < len).then_some(idx)
    } else if raw < 0 {
        let back = (-raw) as usize;
        (back <= len).then(|| len - back)
    } else {
        None
    }
}

type CornerKey = (usize, Option<usize>, Option<usize>);

fn parse_mtl(bytes: &[u8]) -> BTreeMap<String, MaterialSlotIR> {
    let Ok(text) = std::str::from_utf8(bytes) else {
        return BTreeMap::new();
    };
    let mut mats: BTreeMap<String, MaterialSlotIR> = BTreeMap::new();
    let mut current: Option<String> = None;

    for raw_line in text.lines() {
        let line = raw_line.trim();
        if line.is_empty() {
            continue;
        }
        if let Some(rest) = line.strip_prefix("# specula_swap ") {
            if let Some(mat_name) = &current {
                let mut parts = rest.split_whitespace();
                if let (Some(sk), Some(target), Some(lbl)) = (parts.next(), parts.next(), parts.next()) {
                    let mut tags = BTreeMap::new();
                    for kv in parts {
                        if let Some((k, v)) = kv.split_once('=') {
                            tags.insert(decode_token(k), decode_token(v));
                        }
                    }
                    let label = if lbl == "-" { None } else { Some(decode_token(lbl)) };
                    if let Some(slot) = mats.get_mut(mat_name) {
                        slot.material_swaps.insert(
                            decode_token(sk),
                            MaterialSwapRef { target_material: decode_token(target), label, tags },
                        );
                    }
                }
            }
            continue;
        }
        if line.starts_with('#') {
            continue;
        }
        let mut toks = line.split_whitespace();
        let Some(cmd) = toks.next() else { continue };
        match cmd {
            "newmtl" => {
                if let Some(name) = toks.next() {
                    let key = name.to_owned();
                    mats.entry(key.clone())
                        .or_insert_with(|| MaterialSlotIR { name: key.clone(), ..MaterialSlotIR::default() });
                    current = Some(key);
                }
            }
            "Kd" => {
                if let Some(slot) = current.as_ref().and_then(|k| mats.get_mut(k)) {
                    let f: Vec<f32> = toks.filter_map(|t| t.parse::<f32>().ok()).collect();
                    if f.len() >= 3 {
                        slot.base_color_factor[0] = f[0];
                        slot.base_color_factor[1] = f[1];
                        slot.base_color_factor[2] = f[2];
                    }
                }
            }
            "d" => {
                if let Some(slot) = current.as_ref().and_then(|k| mats.get_mut(k)) {
                    if let Some(a) = toks.next().and_then(|t| t.parse::<f32>().ok()) {
                        slot.base_color_factor[3] = a;
                        if a < 1.0 {
                            slot.alpha_mode = AlphaModeIR::Blend;
                        }
                    }
                }
            }
            "Tr" => {
                if let Some(slot) = current.as_ref().and_then(|k| mats.get_mut(k)) {
                    if let Some(tr) = toks.next().and_then(|t| t.parse::<f32>().ok()) {
                        let a = (1.0 - tr).clamp(0.0, 1.0);
                        slot.base_color_factor[3] = a;
                        if a < 1.0 {
                            slot.alpha_mode = AlphaModeIR::Blend;
                        }
                    }
                }
            }
            "Pr" => {
                if let Some(slot) = current.as_ref().and_then(|k| mats.get_mut(k)) {
                    if let Some(v) = toks.next().and_then(|t| t.parse::<f32>().ok()) {
                        slot.roughness_factor = v;
                    }
                }
            }
            "Pm" => {
                if let Some(slot) = current.as_ref().and_then(|k| mats.get_mut(k)) {
                    if let Some(v) = toks.next().and_then(|t| t.parse::<f32>().ok()) {
                        slot.metallic_factor = v;
                    }
                }
            }
            "Ke" => {
                if let Some(slot) = current.as_ref().and_then(|k| mats.get_mut(k)) {
                    let f: Vec<f32> = toks.filter_map(|t| t.parse::<f32>().ok()).collect();
                    if f.len() >= 3 {
                        slot.emissive_factor = [f[0], f[1], f[2]];
                    }
                }
            }
            _ => {}
        }
    }
    mats
}

impl AssetImporter for ObjCodec {
    fn capabilities(&self) -> FormatCapabilities {
        ObjCodec::caps()
    }

    fn import(
        &self,
        primary_bytes: &[u8],
        sidecars: &BTreeMap<String, Vec<u8>>,
        options: &ImportOptions,
    ) -> Result<ImportOutcome, CodecError> {
        let text = std::str::from_utf8(primary_bytes)
            .map_err(|e| CodecError::invalid_data("obj", format!("invalid UTF-8: {e}")))?;

        let mut asset_id = "obj_asset".to_owned();
        let mut raw_pos: Vec<[f32; 3]> = Vec::new();
        let mut raw_uv: Vec<[f32; 2]> = Vec::new();
        let mut raw_norm: Vec<[f32; 3]> = Vec::new();
        let mut mtllibs: Vec<String> = Vec::new();
        let mut sockets: Vec<SocketIR> = Vec::new();

        struct RawGroup {
            name: String,
            material: String,
            tris: Vec<[CornerKey; 3]>,
        }
        let mut groups: Vec<RawGroup> = Vec::new();
        let mut cur_name = "default".to_owned();
        let mut cur_mat = "default".to_owned();
        let mut total_tris = 0usize;

        for (line_no, raw_line) in text.lines().enumerate() {
            let line = raw_line.trim();
            if line.is_empty() {
                continue;
            }
            if let Some(rest) = line.strip_prefix("# specula_asset_ir ") {
                asset_id = decode_token(rest.trim());
                continue;
            }
            if let Some(rest) = line.strip_prefix("# specula_socket ") {
                let parts: Vec<&str> = rest.split_whitespace().collect();
                if parts.len() >= 13 {
                    let parse_f = |i: usize| parts[i].parse::<f32>().ok();
                    if let (
                        Some(px), Some(py), Some(pz),
                        Some(qx), Some(qy), Some(qz), Some(qw),
                        Some(sx), Some(sy), Some(sz),
                        Some(radius_m),
                    ) = (
                        parse_f(2), parse_f(3), parse_f(4),
                        parse_f(5), parse_f(6), parse_f(7), parse_f(8),
                        parse_f(9), parse_f(10), parse_f(11), parse_f(12),
                    ) {
                        let parent_joint = if parts[1] == "-" { None } else { Some(decode_token(parts[1])) };
                        let mut tags = BTreeMap::new();
                        let mut sweep_envelope = None;
                        for kv in &parts[13..] {
                            if let Some(rest_sw) = kv.strip_prefix("sweep=") {
                                let nums: Vec<f32> = rest_sw.split(',').filter_map(|x| x.parse::<f32>().ok()).collect();
                                if nums.len() == 7 {
                                    sweep_envelope = Some(SweepEnvelope {
                                        pitch_deg: [nums[0], nums[1]],
                                        yaw_deg: [nums[2], nums[3]],
                                        fold_deg: [nums[4], nums[5]],
                                        swept_radius_m: nums[6],
                                    });
                                }
                            } else if let Some((k, v)) = kv.split_once('=') {
                                tags.insert(decode_token(k), decode_token(v));
                            }
                        }
                        if sockets.len() >= options.limits.max_sockets {
                            return Err(CodecError::limit_exceeded("sockets", "socket limit exceeded"));
                        }
                        sockets.push(SocketIR {
                            name: decode_token(parts[0]),
                            parent_joint,
                            position: [px, py, pz],
                            rotation: [qx, qy, qz, qw],
                            scale: [sx, sy, sz],
                            radius_m,
                            sweep_envelope,
                            tags,
                        });
                    }
                }
                continue;
            }
            if line.starts_with('#') {
                continue;
            }

            let mut toks = line.split_whitespace();
            let Some(cmd) = toks.next() else { continue };
            match cmd {
                "v" => {
                    let f: Vec<f32> = toks.filter_map(|t| t.parse::<f32>().ok()).collect();
                    if f.len() < 3 {
                        return Err(CodecError::invalid_data(
                            format!("obj:{}", line_no + 1),
                            "vertex requires 3 floats",
                        ));
                    }
                    raw_pos.push([f[0], f[1], f[2]]);
                }
                "vt" => {
                    let f: Vec<f32> = toks.filter_map(|t| t.parse::<f32>().ok()).collect();
                    if f.len() >= 2 {
                        raw_uv.push([f[0], 1.0 - f[1]]);
                    }
                }
                "vn" => {
                    let f: Vec<f32> = toks.filter_map(|t| t.parse::<f32>().ok()).collect();
                    if f.len() >= 3 {
                        raw_norm.push(math3::normalize([f[0], f[1], f[2]]));
                    }
                }
                "mtllib" => {
                    if let Some(m) = toks.next() {
                        mtllibs.push(m.to_owned());
                    }
                }
                "o" | "g" => {
                    if let Some(n) = toks.next() {
                        cur_name = n.to_owned();
                    }
                }
                "usemtl" => {
                    if let Some(m) = toks.next() {
                        cur_mat = m.to_owned();
                    }
                }
                "f" => {
                    let mut poly: Vec<CornerKey> = Vec::new();
                    for tok in toks {
                        let mut segs = tok.split('/');
                        let vi_raw = segs
                            .next()
                            .and_then(|s| s.parse::<i64>().ok())
                            .ok_or_else(|| {
                                CodecError::invalid_data(format!("obj:{}", line_no + 1), "invalid face index")
                            })?;
                        let vi = resolve_obj_index(vi_raw, raw_pos.len()).ok_or_else(|| {
                            CodecError::invalid_data(format!("obj:{}", line_no + 1), "vertex index out of range")
                        })?;
                        let vti = segs
                            .next()
                            .filter(|s| !s.is_empty())
                            .and_then(|s| s.parse::<i64>().ok())
                            .and_then(|r| resolve_obj_index(r, raw_uv.len()));
                        let vni = segs
                            .next()
                            .filter(|s| !s.is_empty())
                            .and_then(|s| s.parse::<i64>().ok())
                            .and_then(|r| resolve_obj_index(r, raw_norm.len()));
                        poly.push((vi, vti, vni));
                    }
                    if poly.len() < 3 {
                        continue;
                    }
                    let tris = ear_clip_polygon(&poly, |c| raw_pos[c.0]);
                    total_tris += tris.len();
                    if total_tris > options.limits.max_triangles {
                        return Err(CodecError::limit_exceeded("geometry.indices", "triangle limit exceeded"));
                    }
                    let need_new = groups
                        .last()
                        .is_none_or(|g| g.name != cur_name || g.material != cur_mat);
                    if need_new {
                        if groups.len() >= options.limits.max_submeshes {
                            return Err(CodecError::limit_exceeded("geometry.submeshes", "submesh limit exceeded"));
                        }
                        groups.push(RawGroup {
                            name: cur_name.clone(),
                            material: cur_mat.clone(),
                            tris: Vec::new(),
                        });
                    }
                    groups.last_mut().unwrap().tris.extend(tris);
                }
                _ => {}
            }
        }

        // Load companion MTLs deterministically.
        let mut mtl_map: BTreeMap<String, MaterialSlotIR> = BTreeMap::new();
        for lib in &mtllibs {
            if let Some(bytes) = sidecars.get(lib) {
                mtl_map.extend(parse_mtl(bytes));
            }
        }
        if mtl_map.is_empty() {
            for (path, bytes) in sidecars {
                if path.ends_with(".mtl") {
                    mtl_map.extend(parse_mtl(bytes));
                }
            }
        }

        // Deduplicate corners in sorted (vi, vti, vni) order so clean 1:1 exports preserve exact vertex order.
        let mut corner_map: BTreeMap<CornerKey, u32> = BTreeMap::new();
        for g in &groups {
            for tri in &g.tris {
                for &ck in tri {
                    corner_map.entry(ck).or_insert(0);
                }
            }
        }
        if corner_map.len() > options.limits.max_vertices {
            return Err(CodecError::limit_exceeded("geometry.positions", "vertex limit exceeded"));
        }

        let any_uv = corner_map.keys().any(|ck| ck.1.is_some());
        let any_norm = corner_map.keys().any(|ck| ck.2.is_some());
        let mut positions = Vec::with_capacity(corner_map.len());
        let mut uv0 = if any_uv { Vec::with_capacity(corner_map.len()) } else { Vec::new() };
        let mut normals = if any_norm { Vec::with_capacity(corner_map.len()) } else { Vec::new() };

        for (new_idx, (&ck, slot)) in corner_map.iter_mut().enumerate() {
            *slot = new_idx as u32;
            positions.push(raw_pos[ck.0]);
            if any_uv {
                uv0.push(ck.1.map_or([0.0, 0.0], |i| raw_uv[i]));
            }
            if any_norm {
                normals.push(ck.2.map_or([0.0, 1.0, 0.0], |i| raw_norm[i]));
            }
        }

        let mut materials = Vec::new();
        let mut mat_idx_map: BTreeMap<String, usize> = BTreeMap::new();
        let mut indices = Vec::with_capacity(total_tris * 3);
        let mut submeshes = Vec::with_capacity(groups.len());

        for g in groups {
            let mat_index = match mat_idx_map.get(&g.material) {
                Some(&idx) => idx,
                None => {
                    let idx = materials.len();
                    let slot = mtl_map.remove(&g.material).unwrap_or_else(|| MaterialSlotIR {
                        name: g.material.clone(),
                        ..MaterialSlotIR::default()
                    });
                    materials.push(slot);
                    mat_idx_map.insert(g.material.clone(), idx);
                    idx
                }
            };
            let first_index = indices.len() as u32;
            for tri in g.tris {
                indices.push(corner_map[&tri[0]]);
                indices.push(corner_map[&tri[1]]);
                indices.push(corner_map[&tri[2]]);
            }
            submeshes.push(SubmeshIR {
                name: g.name,
                material_index: mat_index,
                first_index,
                index_count: indices.len() as u32 - first_index,
                zone_bit: None,
            });
        }

        let uv_channels = if any_uv { vec![uv0] } else { Vec::new() };
        let mut asset = AssetIR {
            version: ASSET_IR_VERSION,
            id: asset_id,
            coordinate_system: CoordinateSystem::RightHandedYUpMeters,
            geometry: GeometryIR {
                positions,
                normals,
                tangents: Vec::new(),
                bitangents: Vec::new(),
                uv_channels,
                colors: Vec::new(),
                skin: None,
                indices,
                submeshes,
            },
            lods: Vec::new(),
            lod_ratios: Vec::new(),
            skeleton: None,
            sockets,
            materials,
            textures: Vec::new(),
            colliders: Vec::new(),
            provenance: None,
            metadata: BTreeMap::new(),
        };
        if options.canonicalize {
            asset.canonicalize();
        }
        asset.provenance = Some(ProvenanceTableIR::generate_synthetic(&asset));
        Ok(ImportOutcome { asset, warnings: Vec::new() })
    }
}
