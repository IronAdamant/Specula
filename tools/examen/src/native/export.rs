//! `model_export_check`: live check of `model_export` (`docs/design/EXPORT.md`), ported from
//! `scripts/export_check.py`.
//!
//! On a copy of Sepulcra's assets (nothing is written into the repository):
//! - a prop, a rigged creature with clips, a terrain and foliage are exported;
//! - each `.glb` is parsed independently (header, 4-byte chunks, JSON, accessors, indices,
//!   normals, skins, animations, PNG images, material texture links, `COLOR_0` alpha == 1);
//! - each answer's counts match the file and `model_build` LOD 0, and re-import back cleanly;
//! - originals and re-imports spawned side by side (and terrain) cover the same screen area and
//!   mean colour;
//! - writes obey journal, `dry_run`, `unchanged`, `expect_version`, claims, path/LOD refusals,
//!   and `world_undo`;
//! - solid surfaces under `MASK` materials with an opaque texture draw whole at near/middle/far
//!   distances on each available adapter (`integrated`, `discrete`).

use std::path::Path;
use std::time::{Duration, Instant};

use specula_core::deflate::Level;
use specula_core::png::{self, Image};
use specula_core::Json;

use super::mcp::{copy_tree, exe_path, remove_tree, ProcEngine, Tally};
use super::{at, text, Cx};
use crate::run::root;

const PNG_MAGIC: &[u8; 8] = b"\x89PNG\r\n\x1a\n";
const PLANES: &[(&str, &str, Option<f64>)] = &[
    ("opaque", "OPAQUE", None),
    ("mask_033", "MASK", Some(0.33)),
    ("mask_05", "MASK", Some(0.5)),
    ("mask_09", "MASK", Some(0.9)),
];

fn component_size(ct: u64) -> Option<usize> {
    match ct {
        5120 | 5121 => Some(1),
        5122 | 5123 => Some(2),
        5125 | 5126 => Some(4),
        _ => None,
    }
}

fn width_of(ty: &str) -> Option<usize> {
    match ty {
        "SCALAR" => Some(1),
        "VEC2" => Some(2),
        "VEC3" => Some(3),
        "VEC4" => Some(4),
        "MAT4" => Some(16),
        _ => None,
    }
}

fn read_u32_le(bytes: &[u8], off: usize) -> Option<u32> {
    Some(u32::from_le_bytes(bytes.get(off..off + 4)?.try_into().ok()?))
}

/// A GLB read independently of the engine: `(json_doc, bin_chunk, problems)`.
pub fn read_glb(data: &[u8]) -> (Json, Vec<u8>, Vec<String>) {
    let empty = || Json::obj([] as [(&str, Json); 0]);
    if data.len() < 20 || data.get(0..4) != Some(b"glTF") {
        return (empty(), Vec::new(), vec!["not a GLB (no glTF magic)".to_owned()]);
    }
    let mut wrong = Vec::new();
    let version = read_u32_le(data, 4).unwrap_or(0);
    let length = read_u32_le(data, 8).unwrap_or(0) as usize;
    if version != 2 || length != data.len() {
        wrong.push(format!(
            "header: version {version}, length {length} of {} bytes",
            data.len()
        ));
    }
    let mut pos = 12;
    let mut doc = empty();
    let mut binary = Vec::new();
    while pos + 8 <= data.len() {
        let n = read_u32_le(data, pos).unwrap_or(0) as usize;
        let kind = &data[pos + 4..pos + 8];
        let Some(body) = data.get(pos + 8..pos + 8 + n) else {
            wrong.push("truncated GLB chunk".to_owned());
            break;
        };
        if !n.is_multiple_of(4) {
            wrong.push(format!("chunk {kind:?} is not padded to 4 bytes"));
        }
        if kind == b"JSON" {
            match std::str::from_utf8(body).ok().and_then(|s| Json::parse(s).ok()) {
                Some(j) => doc = j,
                None => wrong.push("JSON chunk could not be parsed".to_owned()),
            }
        } else if kind == b"BIN\x00" {
            binary = body.to_vec();
        }
        pos += 8 + n;
    }
    if text(&doc, "asset.version") != Some("2.0") {
        wrong.push("asset.version is not 2.0".to_owned());
    }
    let views = doc.get("bufferViews").and_then(Json::as_array).unwrap_or(&[]);
    let accessors = doc.get("accessors").and_then(Json::as_array).unwrap_or(&[]);
    for (i, v) in views.iter().enumerate() {
        let off = v.get("byteOffset").and_then(Json::as_u64).unwrap_or(0) as usize;
        let len = v.get("byteLength").and_then(Json::as_u64).unwrap_or(0) as usize;
        if off.saturating_add(len) > binary.len() {
            wrong.push(format!("bufferView {i} runs past the buffer"));
        }
    }
    for (i, a) in accessors.iter().enumerate() {
        let Some(vi) = a.get("bufferView").and_then(Json::as_u64).map(|x| x as usize) else {
            wrong.push(format!("accessor {i} missing bufferView"));
            continue;
        };
        let Some(v) = views.get(vi) else {
            wrong.push(format!("accessor {i} names missing bufferView {vi}"));
            continue;
        };
        let vlen = v.get("byteLength").and_then(Json::as_u64).unwrap_or(0) as usize;
        let off = a.get("byteOffset").and_then(Json::as_u64).unwrap_or(0) as usize;
        let count = a.get("count").and_then(Json::as_u64).unwrap_or(0) as usize;
        let cs = a.get("componentType").and_then(Json::as_u64).and_then(component_size).unwrap_or(0);
        let ws = a.get("type").and_then(Json::as_str).and_then(width_of).unwrap_or(0);
        if off.saturating_add(count.saturating_mul(cs).saturating_mul(ws)) > vlen {
            wrong.push(format!("accessor {i} runs past its view"));
        }
    }
    (doc, binary, wrong)
}

fn accessor_slice<'a>(doc: &Json, binary: &'a [u8], index: usize) -> Option<(&'a [u8], u64, usize)> {
    let a = doc.get("accessors")?.as_array()?.get(index)?;
    let vi = a.get("bufferView")?.as_u64()? as usize;
    let v = doc.get("bufferViews")?.as_array()?.get(vi)?;
    let ct = a.get("componentType")?.as_u64()?;
    let cs = component_size(ct)?;
    let ws = width_of(a.get("type")?.as_str()?)?;
    let count = a.get("count")?.as_u64()? as usize;
    let start = v.get("byteOffset").and_then(Json::as_u64).unwrap_or(0) as usize
        + a.get("byteOffset").and_then(Json::as_u64).unwrap_or(0) as usize;
    let total = count.checked_mul(ws)?;
    let bytes = binary.get(start..start.checked_add(total.checked_mul(cs)?)?)?;
    Some((bytes, ct, total))
}

fn accessor_u64(doc: &Json, binary: &[u8], index: usize) -> Vec<u64> {
    let Some((bytes, ct, n)) = accessor_slice(doc, binary, index) else {
        return Vec::new();
    };
    (0..n)
        .filter_map(|i| match ct {
            5121 => bytes.get(i).map(|b| u64::from(*b)),
            5123 => Some(u64::from(u16::from_le_bytes(bytes.get(i * 2..i * 2 + 2)?.try_into().ok()?))),
            5125 => Some(u64::from(u32::from_le_bytes(bytes.get(i * 4..i * 4 + 4)?.try_into().ok()?))),
            _ => None,
        })
        .collect()
}

fn accessor_f32(doc: &Json, binary: &[u8], index: usize) -> Vec<f32> {
    let Some((bytes, ct, n)) = accessor_slice(doc, binary, index) else {
        return Vec::new();
    };
    if ct != 5126 {
        return Vec::new();
    }
    (0..n)
        .filter_map(|i| Some(f32::from_le_bytes(bytes.get(i * 4..i * 4 + 4)?.try_into().ok()?)))
        .collect()
}

/// Summary counted directly from a parsed GLB.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct GlbFacts {
    pub triangles: u64,
    pub vertices: u64,
    pub bones: u64,
    pub clips: Vec<String>,
    pub images: u64,
    pub wind_weights: u64,
    pub cutouts: u64,
}

pub fn glb_facts(doc: &Json, binary: &[u8]) -> (GlbFacts, Vec<String>) {
    let mut wrong = Vec::new();
    let mut triangles = 0u64;
    let mut vertices = 0u64;
    let accessors = doc.get("accessors").and_then(Json::as_array).unwrap_or(&[]);
    let acc_count = |idx: usize| -> u64 {
        accessors
            .get(idx)
            .and_then(|a| a.get("count"))
            .and_then(Json::as_u64)
            .unwrap_or(0)
    };
    for mesh in doc.get("meshes").and_then(Json::as_array).unwrap_or(&[]) {
        for prim in mesh.get("primitives").and_then(Json::as_array).unwrap_or(&[]) {
            let attrs = prim.get("attributes").and_then(Json::as_object).unwrap_or(&[]);
            let pos_idx = attrs
                .iter()
                .find(|(k, _)| k == "POSITION")
                .and_then(|(_, v)| v.as_u64())
                .unwrap_or(0) as usize;
            let count = acc_count(pos_idx);
            vertices = vertices.max(count);
            for (name, val) in attrs {
                let idx = val.as_u64().unwrap_or(0) as usize;
                if acc_count(idx) != count {
                    wrong.push(format!("{name} has another count than POSITION"));
                }
            }
            if let Some(ii) = prim.get("indices").and_then(Json::as_u64).map(|x| x as usize) {
                let indices = accessor_u64(doc, binary, ii);
                if !indices.len().is_multiple_of(3) {
                    wrong.push("an index count that is not a multiple of 3".to_owned());
                }
                if indices.iter().any(|idx| *idx >= count) {
                    wrong.push("an index past the last vertex".to_owned());
                }
                triangles += (indices.len() / 3) as u64;
            }
            if let Some(ni) = attrs
                .iter()
                .find(|(k, _)| k == "NORMAL")
                .and_then(|(_, v)| v.as_u64())
                .map(|x| x as usize)
            {
                let normals = accessor_f32(doc, binary, ni);
                let bad = normals
                    .as_chunks::<3>()
                    .0
                    .iter()
                    .filter(|n| ((n[0] * n[0] + n[1] * n[1] + n[2] * n[2]) - 1.0).abs() > 0.02)
                    .count();
                if bad > 0 {
                    wrong.push(format!("{bad} normals that are not unit length"));
                }
            }
        }
    }
    let nodes_len = doc.get("nodes").and_then(Json::as_array).map_or(0, <[Json]>::len) as u64;
    let mut bones = 0u64;
    for skin in doc.get("skins").and_then(Json::as_array).unwrap_or(&[]) {
        let joints = skin.get("joints").and_then(Json::as_array).unwrap_or(&[]);
        bones = joints.len() as u64;
        if joints.iter().any(|j| j.as_u64().is_none_or(|n| n >= nodes_len)) {
            wrong.push("a skin joint that is no node".to_owned());
        }
        if let Some(ibm) = skin.get("inverseBindMatrices").and_then(Json::as_u64).map(|x| x as usize) {
            if acc_count(ibm) != bones {
                wrong.push("inverse bind matrices of another count than the joints".to_owned());
            }
        }
    }
    let mut clips = Vec::new();
    for anim in doc.get("animations").and_then(Json::as_array).unwrap_or(&[]) {
        let name = anim.get("name").and_then(Json::as_str).unwrap_or("").to_owned();
        for sampler in anim.get("samplers").and_then(Json::as_array).unwrap_or(&[]) {
            let ti = sampler.get("input").and_then(Json::as_u64).unwrap_or(0) as usize;
            let vi = sampler.get("output").and_then(Json::as_u64).unwrap_or(0) as usize;
            let tc = acc_count(ti);
            let vc = acc_count(vi);
            if tc == 0 || !vc.is_multiple_of(tc) {
                wrong.push(format!("animation {name}: {vc} values for {tc} times"));
            }
        }
        clips.push(name);
    }
    let views = doc.get("bufferViews").and_then(Json::as_array).unwrap_or(&[]);
    let images_arr = doc.get("images").and_then(Json::as_array).unwrap_or(&[]);
    for (i, image) in images_arr.iter().enumerate() {
        let vi = image.get("bufferView").and_then(Json::as_u64).unwrap_or(0) as usize;
        let start = views
            .get(vi)
            .and_then(|v| v.get("byteOffset"))
            .and_then(Json::as_u64)
            .unwrap_or(0) as usize;
        let ok_mime = image.get("mimeType").and_then(Json::as_str) == Some("image/png");
        let ok_magic = binary.get(start..start + 8) == Some(PNG_MAGIC.as_slice());
        if !ok_mime || !ok_magic {
            wrong.push(format!("image {i} is not a PNG in the buffer"));
        }
    }
    let textures = doc.get("textures").and_then(Json::as_array).unwrap_or(&[]);
    let samplers_len = doc.get("samplers").and_then(Json::as_array).map_or(0, <[Json]>::len) as u64;
    for t in textures {
        let src = t.get("source").and_then(Json::as_u64).unwrap_or(u64::MAX);
        let smp = t.get("sampler").and_then(Json::as_u64).unwrap_or(0);
        if src >= images_arr.len() as u64 || smp >= samplers_len {
            wrong.push("a texture whose image or sampler is not in the file".to_owned());
        }
    }
    let mut cutouts = 0u64;
    for m in doc.get("materials").and_then(Json::as_array).unwrap_or(&[]) {
        let pbr = m.get("pbrMetallicRoughness");
        let tex_indices = [
            pbr.and_then(|p| at(p, "baseColorTexture.index")).and_then(Json::as_u64),
            pbr.and_then(|p| at(p, "metallicRoughnessTexture.index")).and_then(Json::as_u64),
            at(m, "normalTexture.index").and_then(Json::as_u64),
            at(m, "emissiveTexture.index").and_then(Json::as_u64),
        ];
        if tex_indices.into_iter().flatten().any(|i| i >= textures.len() as u64) {
            let name = m.get("name").and_then(Json::as_str).unwrap_or("");
            wrong.push(format!("material {name} names a texture that is not in the file"));
        }
        if m.get("alphaMode").and_then(Json::as_str) == Some("MASK") {
            cutouts += 1;
        }
    }
    let mut alpha_below_one = 0u64;
    let mut wind = 0u64;
    for mesh in doc.get("meshes").and_then(Json::as_array).unwrap_or(&[]) {
        if let Some(prim) = mesh.get("primitives").and_then(Json::as_array).and_then(|p| p.first()) {
            let attrs = prim.get("attributes").and_then(Json::as_object).unwrap_or(&[]);
            if let Some(ci) = attrs
                .iter()
                .find(|(k, _)| k == "COLOR_0")
                .and_then(|(_, v)| v.as_u64())
                .map(|x| x as usize)
            {
                if accessors.get(ci).and_then(|a| a.get("type")).and_then(Json::as_str) == Some("VEC4") {
                    let vals = accessor_f32(doc, binary, ci);
                    alpha_below_one += vals
                        .as_chunks::<4>()
                        .0
                        .iter()
                        .filter(|c| c[3] < 0.999)
                        .count() as u64;
                }
            }
            if let Some(wi) = attrs
                .iter()
                .find(|(k, _)| k == "_WIND")
                .and_then(|(_, v)| v.as_u64())
                .map(|x| x as usize)
            {
                wind = acc_count(wi);
            }
        }
    }
    if alpha_below_one > 0 {
        wrong.push(format!(
            "{alpha_below_one} vertex colours with an alpha below 1 (other programs read it as opacity)"
        ));
    }
    (
        GlbFacts {
            triangles,
            vertices,
            bones,
            clips,
            images: images_arr.len() as u64,
            wind_weights: wind,
            cutouts,
        },
        wrong,
    )
}

/// Builds an 8 m textured square GLB whose opaque 256x256 checkerboard PNG is repeated 64 times.
pub fn plane_glb(alpha_mode: &str, cutoff: Option<f64>) -> Vec<u8> {
    let mut rgba = Vec::with_capacity(256 * 256 * 4);
    for y in 0..256usize {
        for x in 0..256usize {
            let px: [u8; 4] = if ((x / 32) + (y / 32)) % 2 != 0 {
                [150, 140, 120, 255]
            } else {
                [95, 110, 90, 255]
            };
            rgba.extend_from_slice(&px);
        }
    }
    let image = png::encode_rgba8(256, 256, &rgba, Level::Fast);
    let positions: Vec<u8> = [-4.0f32, 0.0, -4.0, -4.0, 0.0, 4.0, 4.0, 0.0, 4.0, 4.0, 0.0, -4.0]
        .into_iter()
        .flat_map(f32::to_le_bytes)
        .collect();
    let normals: Vec<u8> = [0.0f32, 1.0, 0.0]
        .into_iter()
        .cycle()
        .take(12)
        .flat_map(f32::to_le_bytes)
        .collect();
    let uvs: Vec<u8> = [0.0f32, 0.0, 0.0, 64.0, 64.0, 64.0, 64.0, 0.0]
        .into_iter()
        .flat_map(f32::to_le_bytes)
        .collect();
    let indices: Vec<u8> = [0u16, 1, 2, 0, 2, 3]
        .into_iter()
        .flat_map(u16::to_le_bytes)
        .collect();
    let mut binary = Vec::new();
    let mut views = Vec::new();
    for part in [&positions, &normals, &uvs, &indices, &image] {
        while !binary.len().is_multiple_of(4) {
            binary.push(0);
        }
        views.push(Json::obj([
            ("buffer", Json::Num(0.0)),
            ("byteOffset", Json::Num(binary.len() as f64)),
            ("byteLength", Json::Num(part.len() as f64)),
        ]));
        binary.extend_from_slice(part);
    }
    while !binary.len().is_multiple_of(4) {
        binary.push(0);
    }
    let mut mat_pairs = vec![
        ("name", Json::from("ground")),
        (
            "pbrMetallicRoughness",
            Json::obj([
                ("baseColorTexture", Json::obj([("index", Json::Num(0.0))])),
                ("metallicFactor", Json::Num(0.0)),
                ("roughnessFactor", Json::Num(0.9)),
            ]),
        ),
    ];
    if alpha_mode == "MASK" {
        mat_pairs.push(("alphaMode", Json::from("MASK")));
        if let Some(c) = cutoff {
            mat_pairs.push(("alphaCutoff", Json::Num(c)));
        }
    }
    let doc = Json::obj([
        (
            "asset",
            Json::obj([
                ("version", Json::from("2.0")),
                ("generator", Json::from("export.rs (an asset from another tool)")),
            ]),
        ),
        ("scene", Json::Num(0.0)),
        ("scenes", Json::arr([Json::obj([("nodes", Json::arr([Json::Num(0.0)]))])])),
        (
            "nodes",
            Json::arr([Json::obj([
                ("mesh", Json::Num(0.0)),
                ("name", Json::from("plane")),
            ])]),
        ),
        (
            "meshes",
            Json::arr([Json::obj([(
                "primitives",
                Json::arr([Json::obj([
                    (
                        "attributes",
                        Json::obj([
                            ("POSITION", Json::Num(0.0)),
                            ("NORMAL", Json::Num(1.0)),
                            ("TEXCOORD_0", Json::Num(2.0)),
                        ]),
                    ),
                    ("indices", Json::Num(3.0)),
                    ("material", Json::Num(0.0)),
                ])]),
            )])]),
        ),
        ("materials", Json::arr([Json::obj(mat_pairs)])),
        (
            "textures",
            Json::arr([Json::obj([
                ("source", Json::Num(0.0)),
                ("sampler", Json::Num(0.0)),
            ])]),
        ),
        (
            "images",
            Json::arr([Json::obj([
                ("bufferView", Json::Num(4.0)),
                ("mimeType", Json::from("image/png")),
            ])]),
        ),
        (
            "samplers",
            Json::arr([Json::obj([
                ("magFilter", Json::Num(9729.0)),
                ("minFilter", Json::Num(9987.0)),
                ("wrapS", Json::Num(10497.0)),
                ("wrapT", Json::Num(10497.0)),
            ])]),
        ),
        (
            "accessors",
            Json::arr([
                Json::obj([
                    ("bufferView", Json::Num(0.0)),
                    ("componentType", Json::Num(5126.0)),
                    ("count", Json::Num(4.0)),
                    ("type", Json::from("VEC3")),
                    ("min", Json::arr([-4.0, 0.0, -4.0].into_iter().map(Json::Num))),
                    ("max", Json::arr([4.0, 0.0, 4.0].into_iter().map(Json::Num))),
                ]),
                Json::obj([
                    ("bufferView", Json::Num(1.0)),
                    ("componentType", Json::Num(5126.0)),
                    ("count", Json::Num(4.0)),
                    ("type", Json::from("VEC3")),
                ]),
                Json::obj([
                    ("bufferView", Json::Num(2.0)),
                    ("componentType", Json::Num(5126.0)),
                    ("count", Json::Num(4.0)),
                    ("type", Json::from("VEC2")),
                ]),
                Json::obj([
                    ("bufferView", Json::Num(3.0)),
                    ("componentType", Json::Num(5123.0)),
                    ("count", Json::Num(6.0)),
                    ("type", Json::from("SCALAR")),
                ]),
            ]),
        ),
        ("bufferViews", Json::Arr(views)),
        (
            "buffers",
            Json::arr([Json::obj([("byteLength", Json::Num(binary.len() as f64))])]),
        ),
    ]);
    let mut text = doc.to_string().into_bytes();
    while !text.len().is_multiple_of(4) {
        text.push(b' ');
    }
    let body_len = 8 + text.len() + 8 + binary.len();
    let mut out = Vec::with_capacity(12 + body_len);
    out.extend_from_slice(b"glTF");
    out.extend_from_slice(&2u32.to_le_bytes());
    out.extend_from_slice(&((12 + body_len) as u32).to_le_bytes());
    out.extend_from_slice(&(text.len() as u32).to_le_bytes());
    out.extend_from_slice(b"JSON");
    out.extend_from_slice(&text);
    out.extend_from_slice(&(binary.len() as u32).to_le_bytes());
    out.extend_from_slice(b"BIN\x00");
    out.extend_from_slice(&binary);
    out
}

/// Mean RGB of pixels inside `box_` that differ clearly from the image's top-left pixel.
pub fn colour_of(image: &Image, box_: [i64; 4]) -> ([u64; 3], u64) {
    let w = image.width as i64;
    let h = image.height as i64;
    let back = [image.rgba[0], image.rgba[1], image.rgba[2]];
    let [x0, y0, bw, bh] = box_;
    let mut total = [0u64; 3];
    let mut n = 0u64;
    for y in y0.max(0)..(y0 + bh).min(h) {
        for x in x0.max(0)..(x0 + bw).min(w) {
            let at_ = ((y * w + x) * 4) as usize;
            let diff = i32::from(image.rgba[at_]).abs_diff(i32::from(back[0]))
                + i32::from(image.rgba[at_ + 1]).abs_diff(i32::from(back[1]))
                + i32::from(image.rgba[at_ + 2]).abs_diff(i32::from(back[2]));
            if diff > 36 {
                n += 1;
                total[0] += u64::from(image.rgba[at_]);
                total[1] += u64::from(image.rgba[at_ + 1]);
                total[2] += u64::from(image.rgba[at_ + 2]);
            }
        }
    }
    let d = n.max(1);
    (
        [
            (total[0] + d / 2) / d,
            (total[1] + d / 2) / d,
            (total[2] + d / 2) / d,
        ],
        n,
    )
}

fn box4(j: &Json) -> Option<[i64; 4]> {
    let arr = j.as_array()?;
    if arr.len() != 4 {
        return None;
    }
    Some([
        arr[0].as_f64()? as i64,
        arr[1].as_f64()? as i64,
        arr[2].as_f64()? as i64,
        arr[3].as_f64()? as i64,
    ])
}

fn read_packet(frame: &Json) -> Result<Json, String> {
    let path = text(frame, "image.packet_path").ok_or("frame missing image.packet_path")?;
    let raw = std::fs::read_to_string(path).map_err(|e| format!("{path}: {e}"))?;
    Json::parse(&raw).map_err(|e| format!("{path}: {e}"))
}

fn solid_planes(
    t: &mut Tally<'_>,
    exe: &Path,
    out: &Path,
    adapter: &str,
    port: u64,
) -> Result<Option<Vec<(String, u64)>>, String> {
    let assets = out.join(format!("plane_assets_{adapter}"));
    let models = assets.join("models");
    std::fs::create_dir_all(&models).map_err(|e| format!("{}: {e}", models.display()))?;
    for &(name, mode, cutoff) in PLANES {
        std::fs::write(models.join(format!("plane_{name}.glb")), plane_glb(mode, cutoff))
            .map_err(|e| format!("write plane_{name}.glb: {e}"))?;
    }
    let assets_s = assets.to_string_lossy().into_owned();
    let caps_s = out.join(format!("plane_captures_{adapter}")).to_string_lossy().into_owned();
    let worlds_s = out.join(format!("plane_worlds_{adapter}")).to_string_lossy().into_owned();
    let cache_s = out.join(format!("plane_cache_{adapter}")).to_string_lossy().into_owned();
    let log = out.join(format!("engine_planes_{adapter}.log"));
    let mut eng = match ProcEngine::start(
        exe,
        port,
        &log,
        &[
            "--headless",
            "--adapter",
            adapter,
            "--assets",
            &assets_s,
            "--captures",
            &caps_s,
            "--worlds",
            &worlds_s,
            "--cache",
            &cache_s,
        ],
        out,
    ) {
        Ok(e) => e,
        Err(e) => {
            let first = e.lines().next().unwrap_or("");
            let short_err: String = first.chars().take(80).collect();
            t.cx.say(format!(
                "skip  solid planes on the {adapter} adapter: no such adapter here ({short_err})"
            ));
            return Ok(None);
        }
    };
    let mut seen: Vec<((String, String), u64)> = Vec::new();
    let views: &[(&str, [f64; 3])] = &[
        ("near", [0.0, 5.0, -9.0]),
        ("middle", [0.0, 9.0, -22.0]),
        ("far", [0.0, 2.5, -34.0]),
    ];
    {
        let mut m = eng.mcp("planes")?;
        for (i, &(name, _, _)) in PLANES.iter().enumerate() {
            m.json(
                "world_spawn",
                Json::obj([
                    ("shape", Json::from("model")),
                    ("recipe", Json::from(format!("models/plane_{name}.glb").as_str())),
                    ("path", Json::from(format!("/plane_{name}").as_str())),
                    (
                        "position",
                        Json::arr([i as f64 * 60.0, 0.0, 0.0].into_iter().map(Json::Num)),
                    ),
                ]),
            )?;
        }
        std::thread::sleep(Duration::from_secs(1));
        for &(view, eye) in views {
            for (i, &(name, _, _)) in PLANES.iter().enumerate() {
                let x = i as f64 * 60.0;
                let frame = m.frame(Json::obj([
                    ("width", Json::Num(640.0)),
                    ("height", Json::Num(360.0)),
                    (
                        "eye",
                        Json::arr([x + eye[0], eye[1], eye[2]].into_iter().map(Json::Num)),
                    ),
                    ("target", Json::arr([x, 0.0, 0.0].into_iter().map(Json::Num))),
                    ("response_format", Json::from("detailed")),
                ]))?;
                let packet = read_packet(&frame)?;
                let target_path = format!("/plane_{name}");
                let px = packet
                    .get("subjects")
                    .and_then(Json::as_array)
                    .and_then(|subs| {
                        subs.iter()
                            .find(|s| s.get("path").and_then(Json::as_str) == Some(&target_path))
                    })
                    .and_then(|s| s.get("visible_px"))
                    .and_then(Json::as_u64)
                    .unwrap_or(0);
                seen.push(((name.to_owned(), view.to_owned()), px));
                if name == "opaque" || name == "mask_09" {
                    if let Some(src) = text(&frame, "image.path") {
                        let _ = std::fs::copy(src, out.join(format!("plane_{adapter}_{name}_{view}.png")));
                    }
                }
            }
        }
        m.close();
    }
    let _ = eng.stop()?;
    let px_of = |name: &str, view: &str| {
        seen.iter()
            .find(|((n, v), _)| n == name && v == view)
            .map_or(0, |(_, px)| *px)
    };
    for &(view, _) in views {
        let whole = px_of("opaque", view);
        for &(name, _, cutoff) in &PLANES[1..] {
            let px = px_of(name, view);
            let tol = 8.max(whole / 200);
            t.check(
                whole > 500 && px.abs_diff(whole) <= tol,
                format!(
                    "{adapter} adapter, {view}: an opaque texture under MASK {} is drawn whole ({px} px; the same plane under OPAQUE: {whole} px)",
                    cutoff.unwrap_or(0.0)
                ),
            );
        }
    }
    Ok(Some(
        seen.into_iter()
            .map(|((name, view), px)| (format!("{name} {view}"), px))
            .collect(),
    ))
}

pub fn export_check(cx: &mut Cx) -> Result<String, String> {
    let exe = exe_path("specula", true);
    if !exe.is_file() {
        return Err(format!(
            "{} not found: cargo build -p specula --release",
            exe.display()
        ));
    }
    let out = cx.out.clone();
    if out.exists() {
        remove_tree(&out)?;
    }
    std::fs::create_dir_all(&out).map_err(|e| format!("{}: {e}", out.display()))?;
    let assets = out.join("assets");
    copy_tree(&root().join("games").join("sepulcra").join("assets"), &assets)?;
    let port = cx.port;
    let mut t = Tally::new(cx);
    let mut report = Vec::<(String, Json)>::new();

    let assets_s = assets.to_string_lossy().into_owned();
    let caps_s = out.join("captures").to_string_lossy().into_owned();
    let worlds_s = out.join("worlds").to_string_lossy().into_owned();
    let cache_s = out.join("cache").to_string_lossy().into_owned();
    let mut eng = ProcEngine::start(
        &exe,
        port,
        &out.join("engine.log"),
        &[
            "--headless",
            "--adapter",
            "integrated",
            "--assets",
            &assets_s,
            "--captures",
            &caps_s,
            "--worlds",
            &worlds_s,
            "--cache",
            &cache_s,
        ],
        &out,
    )?;
    {
        let mut ann = eng.mcp("ann")?;
        let mut bob = eng.mcp("bob")?;
        ann.hello("ann", "builder", None)?;
        bob.hello("bob", "builder", None)?;
        t.check(
            ann.tools()?.iter().any(|n| n == "model_export"),
            "model_export is in the tool list",
        );

        let dry = ann.json(
            "model_export",
            Json::obj([
                ("recipe", Json::from("recipes/statue_angel.json")),
                ("dry_run", Json::Bool(true)),
            ]),
        )?;
        t.check(
            dry.get("dry_run").and_then(Json::as_bool) == Some(true)
                && dry.get("triangles").and_then(Json::as_u64).unwrap_or(0) > 0
                && dry.get("path").and_then(Json::as_str) == Some("assets/models/exports/statue_angel.glb")
                && !assets.join("models").exists(),
            format!(
                "dry_run reports ({:?} triangles, {:?} bytes) and writes nothing",
                dry.get("triangles").and_then(Json::as_u64),
                dry.get("bytes").and_then(Json::as_u64)
            ),
        );

        let subjects = [
            ("statue_angel", "a prop"),
            ("shambler", "a rigged creature with clips"),
            ("graveyard_ground", "a terrain"),
            ("grass_patch", "foliage"),
        ];
        let mut statue_answer = Json::Null;
        for (name, what) in subjects {
            let recipe = format!("recipes/{name}.json");
            let built = ann.json(
                "model_build",
                Json::obj([
                    ("recipe", Json::from(recipe.as_str())),
                    ("params", Json::obj([] as [(&str, Json); 0])),
                ]),
            )?;
            let answer = ann.json(
                "model_export",
                Json::obj([
                    ("recipe", Json::from(recipe.as_str())),
                    ("params", Json::obj([] as [(&str, Json); 0])),
                ]),
            )?;
            let path = assets.join("models").join("exports").join(format!("{name}.glb"));
            if name == "statue_angel" {
                statue_answer = answer.clone();
            }
            report.push((name.to_owned(), answer.clone()));
            let disk_len = std::fs::metadata(&path).map(|m| m.len()).unwrap_or(0);
            let ok_file = path.is_file()
                && answer.get("version").and_then(Json::as_u64) == Some(1)
                && answer.get("bytes").and_then(Json::as_u64) == Some(disk_len);
            t.check(
                ok_file,
                format!(
                    "{what} ({name}) is written: {:?} bytes at {:?}, version {:?}",
                    answer.get("bytes").and_then(Json::as_u64),
                    answer.get("path").and_then(Json::as_str),
                    answer.get("version").and_then(Json::as_u64)
                ),
            );
            if !path.is_file() {
                continue;
            }
            let raw = std::fs::read(&path).map_err(|e| format!("{}: {e}", path.display()))?;
            let (doc, binary, wrong) = read_glb(&raw);
            let (held, inside) = glb_facts(&doc, &binary);
            let all_wrong: Vec<String> = wrong.into_iter().chain(inside).collect();
            t.check(
                all_wrong.is_empty(),
                format!(
                    "  the file is a valid GLB by an independent reading ({:?})",
                    &all_wrong[..all_wrong.len().min(3)]
                ),
            );
            let ans_clips = answer.get("clips").and_then(Json::as_array).map_or(0, <[Json]>::len);
            t.check(
                Some(held.triangles) == answer.get("triangles").and_then(Json::as_u64)
                    && Some(held.vertices) == answer.get("vertices").and_then(Json::as_u64)
                    && Some(held.bones) == answer.get("bones").and_then(Json::as_u64)
                    && held.clips.len() == ans_clips,
                format!(
                    "  the answer says what the file holds: {} triangles, {} vertices, {} bones, {} clips",
                    held.triangles,
                    held.vertices,
                    held.bones,
                    held.clips.len()
                ),
            );
            let lod0_tri = at(&built, "lods.0.triangles").and_then(Json::as_u64);
            let lod0_vert = at(&built, "lods.0.vertices").and_then(Json::as_u64);
            t.check(
                answer.get("triangles").and_then(Json::as_u64) == lod0_tri
                    && answer.get("vertices").and_then(Json::as_u64) == lod0_vert,
                format!(
                    "  and it is the model model_build builds ({lod0_tri:?} triangles, {lod0_vert:?} vertices at LOD 0)"
                ),
            );
            let not_carried = answer.get("not_carried").and_then(Json::as_array);
            let carried = answer.get("carried").and_then(Json::as_array);
            t.check(
                not_carried.is_some_and(|n| !n.is_empty()) && carried.is_some(),
                format!(
                    "  the answer says what was and was not carried ({} notes)",
                    not_carried.map_or(0, <[Json]>::len)
                ),
            );
            t.check(
                Some(held.images) == answer.get("images").and_then(Json::as_u64),
                format!("  and how many images are in it ({})", held.images),
            );
            if name == "grass_patch" {
                t.check(
                    held.images >= 2 && held.cutouts == 1,
                    format!(
                        "  the grass carries its baked cut-out texture ({} images, {} MASK material)",
                        held.images, held.cutouts
                    ),
                );
            }
            let back = ann.json(
                "model_build",
                Json::obj([("recipe", Json::from(format!("models/exports/{name}.glb").as_str()))]),
            )?;
            let back_tri = at(&back, "lods.0.triangles").and_then(Json::as_u64);
            t.check(
                back_tri == answer.get("triangles").and_then(Json::as_u64),
                format!("  it imports back with the same triangles ({back_tri:?})"),
            );
            if answer.get("bones").and_then(Json::as_u64).unwrap_or(0) > 0 {
                let mut clips_back: Vec<String> = back
                    .get("clips")
                    .and_then(Json::as_array)
                    .map(|arr| {
                        arr.iter()
                            .filter_map(|c| c.get("name").and_then(Json::as_str).map(str::to_owned))
                            .collect()
                    })
                    .unwrap_or_default();
                clips_back.sort();
                let mut clips_ans: Vec<String> = answer
                    .get("clips")
                    .and_then(Json::as_array)
                    .map(|arr| {
                        arr.iter()
                            .filter_map(|c| c.as_str().map(str::to_owned))
                            .collect()
                    })
                    .unwrap_or_default();
                clips_ans.sort();
                t.check(
                    back.get("bones").and_then(Json::as_u64)
                        == answer.get("bones").and_then(Json::as_u64)
                        && clips_back == clips_ans,
                    format!(
                        "  with its {:?} bones and its clips ({})",
                        back.get("bones").and_then(Json::as_u64),
                        clips_back.join(", ")
                    ),
                );
                let has_no_tracks = not_carried.is_some_and(|arr| {
                    arr.iter()
                        .any(|n| n.as_str().is_some_and(|s| s.contains("no tracks")))
                });
                t.check(
                    has_no_tracks,
                    "  and the answer says which clip is not in the file, and why",
                );
            }
        }

        // Side-by-side comparison of originals and re-imports.
        let pairs = ["statue_angel", "shambler", "grass_patch"];
        for (i, name) in pairs.iter().enumerate() {
            let x = i as f64 * 9.0;
            ann.json(
                "world_spawn",
                Json::obj([
                    ("shape", Json::from("model")),
                    ("recipe", Json::from(format!("recipes/{name}.json").as_str())),
                    ("path", Json::from(format!("/original_{name}").as_str())),
                    ("position", Json::arr([x, 0.0, 0.0].into_iter().map(Json::Num))),
                ]),
            )?;
            ann.json(
                "world_spawn",
                Json::obj([
                    ("shape", Json::from("model")),
                    ("recipe", Json::from(format!("models/exports/{name}.glb").as_str())),
                    ("path", Json::from(format!("/exported_{name}").as_str())),
                    ("position", Json::arr([x + 4.0, 0.0, 0.0].into_iter().map(Json::Num))),
                ]),
            )?;
        }
        std::thread::sleep(Duration::from_secs(1));
        let frame = ann.frame(Json::obj([
            ("width", Json::Num(1280.0)),
            ("height", Json::Num(720.0)),
            ("eye", Json::arr([11.0, 7.0, -17.0].into_iter().map(Json::Num))),
            ("target", Json::arr([11.0, 1.2, 0.0].into_iter().map(Json::Num))),
            ("response_format", Json::from("detailed")),
        ]))?;
        let side_png = out.join("original_and_exported.png");
        let side_json = out.join("original_and_exported.json");
        if let Some(p) = text(&frame, "image.path") {
            let _ = std::fs::copy(p, &side_png);
        }
        if let Some(p) = text(&frame, "image.packet_path") {
            let _ = std::fs::copy(p, &side_json);
        }
        let packet = read_packet(&frame)?;
        let subs = packet.get("subjects").and_then(Json::as_array).unwrap_or(&[]);
        let find_sub = |path: &str| subs.iter().find(|s| s.get("path").and_then(Json::as_str) == Some(path));
        let raw_png = std::fs::read(&side_png).map_err(|e| format!("{}: {e}", side_png.display()))?;
        let image = png::decode(&raw_png).map_err(|e| format!("{}: {e:?}", side_png.display()))?;
        for name in pairs {
            let orig = find_sub(&format!("/original_{name}"));
            let exp = find_sub(&format!("/exported_{name}"));
            let po = orig.and_then(|s| s.get("visible_px")).and_then(Json::as_u64).unwrap_or(0);
            let pe = exp.and_then(|s| s.get("visible_px")).and_then(Json::as_u64).unwrap_or(0);
            let ratio = pe as f64 / po.max(1) as f64;
            t.check(
                po > 200 && pe > 200 && ratio > 0.75 && ratio < 1.33,
                format!("{name}: the original and the exported model are drawn at the same size ({po} and {pe} px)"),
            );
            if let (Some(bo), Some(be)) = (
                orig.and_then(|s| s.get("screen_box_exact")).and_then(box4),
                exp.and_then(|s| s.get("screen_box_exact")).and_then(box4),
            ) {
                let (co, no) = colour_of(&image, bo);
                let (ce, ne) = colour_of(&image, be);
                let max_d = (0..3).map(|k| co[k].abs_diff(ce[k])).max().unwrap_or(0);
                t.check(
                    no > 100 && ne > 100 && max_d <= 14,
                    format!("{name}: and in the same colours (mean {co:?} and {ce:?})"),
                );
            }
        }

        // Terrain comparison.
        for (which, recipe, x) in [
            ("original", "recipes/graveyard_ground.json", 400.0),
            ("exported", "models/exports/graveyard_ground.glb", 800.0),
        ] {
            ann.json(
                "world_spawn",
                Json::obj([
                    ("shape", Json::from("model")),
                    ("recipe", Json::from(recipe)),
                    ("path", Json::from(format!("/{which}_graveyard_ground").as_str())),
                    ("position", Json::arr([x, 0.0, 0.0].into_iter().map(Json::Num))),
                ]),
            )?;
        }
        std::thread::sleep(Duration::from_secs(1));
        let mut ground = Vec::new();
        for (which, x) in [("original", 400.0), ("exported", 800.0)] {
            let f = ann.frame(Json::obj([
                ("width", Json::Num(960.0)),
                ("height", Json::Num(540.0)),
                ("eye", Json::arr([x, 26.0, -34.0].into_iter().map(Json::Num))),
                ("target", Json::arr([x, 0.0, 0.0].into_iter().map(Json::Num))),
                ("response_format", Json::from("detailed")),
            ]))?;
            let dst = out.join(format!("terrain_{which}.png"));
            if let Some(p) = text(&f, "image.path") {
                let _ = std::fs::copy(p, &dst);
            }
            let pkt = read_packet(&f)?;
            let target = format!("/{which}_graveyard_ground");
            let sub = pkt
                .get("subjects")
                .and_then(Json::as_array)
                .and_then(|s| s.iter().find(|s| s.get("path").and_then(Json::as_str) == Some(&target)));
            let px = sub.and_then(|s| s.get("visible_px")).and_then(Json::as_u64).unwrap_or(0);
            let bx = sub
                .and_then(|s| s.get("screen_box_exact"))
                .and_then(box4)
                .unwrap_or([0, 0, 960, 540]);
            let bytes = std::fs::read(&dst).map_err(|e| format!("{}: {e}", dst.display()))?;
            let img = png::decode(&bytes).map_err(|e| format!("{}: {e:?}", dst.display()))?;
            ground.push((px, colour_of(&img, bx).0));
        }
        let (po, co) = ground[0];
        let (pe, ce) = ground[1];
        let ratio = pe as f64 / po.max(1) as f64;
        t.check(
            po > 2000 && ratio > 0.95 && ratio < 1.05,
            format!("graveyard_ground: the original and the exported terrain are drawn at the same size ({po} and {pe} px)"),
        );
        let max_d = (0..3).map(|k| co[k].abs_diff(ce[k])).max().unwrap_or(0);
        t.check(
            max_d <= 10,
            format!("graveyard_ground: and in the same colours (mean {co:?} and {ce:?})"),
        );

        // Project write semantics: journal, unchanged, expect_version, claims, refusals, undo.
        let history = ann.json(
            "world_history",
            Json::obj([
                ("limit", Json::Num(40.0)),
                ("response_format", Json::from("detailed")),
            ]),
        )?;
        let mine = history
            .get("entries")
            .and_then(Json::as_array)
            .map(|es| {
                es.iter()
                    .filter(|e| {
                        e.get("by").and_then(Json::as_str) == Some("ann")
                            && e.to_string().contains("models/exports")
                    })
                    .count()
            })
            .unwrap_or(0);
        t.check(
            mine >= 1,
            format!("the export is in the journal as ann's ({mine} entries name models/exports)"),
        );
        let again = ann.json(
            "model_export",
            Json::obj([("recipe", Json::from("recipes/statue_angel.json"))]),
        )?;
        t.check(
            again.get("unchanged").and_then(Json::as_bool) == Some(true)
                && again.get("version").and_then(Json::as_u64) == Some(1),
            format!(
                "the same export again changes nothing (version {:?})",
                again.get("version").and_then(Json::as_u64)
            ),
        );
        let again_next = again.get("next").and_then(Json::as_str).unwrap_or("");
        t.check(
            !again_next.contains("world_undo") && again_next.contains("nothing was written"),
            "and its answer does not point at world_undo: there is nothing of that call's to undo",
        );
        t.check(
            statue_answer
                .get("next")
                .and_then(Json::as_str)
                .is_some_and(|s| s.contains("world_undo takes this write back")),
            "an export that wrote the file says how to take it back",
        );
        let stale = ann.refused(
            "model_export",
            Json::obj([
                ("recipe", Json::from("recipes/statue_angel.json")),
                ("expect_version", Json::Num(7.0)),
            ]),
        )?;
        t.check(
            stale.get("error").and_then(Json::as_str) == Some("stale_version"),
            format!("a stale expect_version is refused ({:?})", stale.get("error")),
        );
        bob.json(
            "claim_take",
            Json::obj([("path", Json::from("/project/assets/models/exports"))]),
        )?;
        let blocked = ann.refused(
            "model_export",
            Json::obj([("recipe", Json::from("recipes/tombstone.json"))]),
        )?;
        let err_b = blocked.get("error").and_then(Json::as_str);
        t.check(
            matches!(err_b, Some("claimed" | "claim_conflict"))
                && !assets.join("models").join("exports").join("tombstone.glb").exists(),
            format!("another agent's claim on the folder refuses the write ({err_b:?})"),
        );
        let same = ann.refused(
            "model_export",
            Json::obj([("recipe", Json::from("recipes/statue_angel.json"))]),
        )?;
        let err_s = same.get("error").and_then(Json::as_str);
        t.check(
            matches!(err_s, Some("claimed" | "claim_conflict")) && same.get("unchanged").is_none(),
            format!("under that claim an export that would change nothing is refused too ({err_s:?})"),
        );
        bob.json("claim_release", Json::obj([("all", Json::Bool(true))]))?;
        let wrong_place = ann.refused(
            "model_export",
            Json::obj([
                ("recipe", Json::from("recipes/tombstone.json")),
                ("path", Json::from("assets/elsewhere/tombstone.glb")),
            ]),
        )?;
        t.check(
            wrong_place.get("error").and_then(Json::as_str) == Some("not_a_model_path"),
            format!(
                "a path that is no model file of the project is refused ({:?})",
                wrong_place.get("error")
            ),
        );
        let gltf = ann.refused(
            "model_export",
            Json::obj([("recipe", Json::from("models/exports/statue_angel.glb"))]),
        )?;
        t.check(
            gltf.get("message")
                .and_then(Json::as_str)
                .is_some_and(|m| m.contains("glTF file already")),
            "a .glb is not exported again: it is copied",
        );
        let lod = ann.refused(
            "model_export",
            Json::obj([
                ("recipe", Json::from("recipes/statue_angel.json")),
                ("lod", Json::Num(9.0)),
            ]),
        )?;
        t.check(
            lod.get("error").and_then(Json::as_str) == Some("no_such_lod"),
            format!("an LOD the model does not have is refused ({:?})", lod.get("error")),
        );
        let made = ann.json(
            "model_export",
            Json::obj([("recipe", Json::from("recipes/tombstone.json"))]),
        )?;
        let tomb = assets.join("models").join("exports").join("tombstone.glb");
        t.check(
            tomb.is_file() && made.get("version").and_then(Json::as_u64).unwrap_or(0) >= 1,
            format!(
                "with the claim released the export is written (version {:?}, {:?} bytes)",
                made.get("version").and_then(Json::as_u64),
                made.get("bytes").and_then(Json::as_u64)
            ),
        );
        ann.json("world_undo", Json::obj([] as [(&str, Json); 0]))?;
        let end = Instant::now() + Duration::from_secs(10);
        while tomb.exists() && Instant::now() < end {
            std::thread::sleep(Duration::from_millis(100));
        }
        t.check(
            !tomb.exists(),
            "world_undo takes the export back: the file is gone from the project",
        );
    }
    let (_, log) = eng.stop()?;
    let val_errs = ProcEngine::validation_errors(&log);
    t.check(
        val_errs == Some(0),
        format!("the engine shut down cleanly with no validation errors ({val_errs:?})"),
    );

    let mut planes = Vec::new();
    for adapter in ["integrated", "discrete"] {
        if let Some(seen) = solid_planes(&mut t, &exe, &out, adapter, port + 1)? {
            let entry = Json::obj(seen.into_iter().map(|(k, v)| (k, Json::Num(v as f64))));
            planes.push((adapter.to_owned(), entry));
        }
    }
    t.check(
        !planes.is_empty(),
        format!(
            "the solid planes were drawn on {} adapter(s): {}",
            planes.len(),
            planes.iter().map(|(a, _)| a.as_str()).collect::<Vec<_>>().join(", ")
        ),
    );
    report.push(("planes".to_owned(), Json::Obj(planes)));
    let _ = std::fs::write(out.join("report.json"), Json::Obj(report).to_pretty());
    t.finish("model_export verified end to end (GLB validity, re-import, visual parity, write policy, MASK planes)".to_owned())
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn plane_glb_roundtrips_through_independent_reader() {
        let opaque = plane_glb("OPAQUE", None);
        let (doc, bin, wrong) = read_glb(&opaque);
        assert!(wrong.is_empty(), "{wrong:?}");
        let (facts, inside) = glb_facts(&doc, &bin);
        assert!(inside.is_empty(), "{inside:?}");
        assert_eq!(facts.triangles, 2);
        assert_eq!(facts.vertices, 4);
        assert_eq!(facts.images, 1);
        assert_eq!(facts.cutouts, 0);

        let mask = plane_glb("MASK", Some(0.9));
        let (doc_m, bin_m, wrong_m) = read_glb(&mask);
        assert!(wrong_m.is_empty(), "{wrong_m:?}");
        let (facts_m, inside_m) = glb_facts(&doc_m, &bin_m);
        assert!(inside_m.is_empty(), "{inside_m:?}");
        assert_eq!(facts_m.cutouts, 1);
    }

    #[test]
    fn read_glb_rejects_bad_magic_and_truncated_data() {
        let (_, _, wrong) = read_glb(b"not a glb");
        assert_eq!(wrong, vec!["not a GLB (no glTF magic)"]);
        let mut damaged = plane_glb("OPAQUE", None);
        damaged.truncate(damaged.len() - 5);
        let (_, _, wrong) = read_glb(&damaged);
        assert!(!wrong.is_empty());
    }

    #[test]
    fn colour_of_averages_only_non_background_pixels() {
        let mut rgba = [10u8, 10, 10, 255].repeat(16); // 4x4 background
        // Set 2x2 foreground in bottom-right to (200, 100, 50)
        for y in 2..4 {
            for x in 2..4 {
                let i = (y * 4 + x) * 4;
                rgba[i..i + 4].copy_from_slice(&[200, 100, 50, 255]);
            }
        }
        let img = Image {
            width: 4,
            height: 4,
            rgba,
        };
        assert_eq!(colour_of(&img, [0, 0, 4, 4]), ([200, 100, 50], 4));
    }
}
