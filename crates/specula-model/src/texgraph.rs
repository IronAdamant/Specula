//! Procedural materials: texture graphs as text recipes, baked to PBR texture sets on the CPU.
//!
//! A graph is JSON: named nodes, each an op over earlier nodes (so no cycles by construction),
//! and outputs naming nodes (or constants) for base colour, normal, roughness, metallic,
//! ambient occlusion, emission and opacity. Everything tiles: noise lattices wrap at the tile edge and
//! every filter samples with wrap-around, so a texture repeats seamlessly on box-projected UVs.
//!
//! ```text
//! { "texgraph": 1, "name": "mossy_stone", "size": 256, "seed": 3,
//!   "nodes": {
//!     "bricks": { "op": "bricks", "rows": 6, "cols": 3, "mortar": 0.04, "bevel": 0.08, "jitter": 0.2 },
//!     "grain":  { "op": "noise", "kind": "fbm", "scale": 8, "octaves": 5 },
//!     "height": { "op": "blend", "a": "bricks", "b": "grain", "mode": "multiply", "amount": 0.35 },
//!     "moss":   { "op": "levels", "in": "grain", "in_range": [0.55, 0.7] },
//!     "stone":  { "op": "gradient_map", "in": "height", "stops": [[0, "carved_shadow"], [1, "carved_highlight"]] },
//!     "albedo": { "op": "blend", "a": "stone", "b": { "color": "moss" }, "mode": "mix", "mask": "moss" },
//!     "rough":  { "op": "levels", "in": "height", "out_range": [0.95, 0.7] } },
//!   "outputs": { "base_color": "albedo", "height": "height", "normal_strength": 4,
//!                "roughness": "rough", "metallic": 0, "ao": { "radius": 6, "strength": 0.8 } } }
//! ```
//!
//! **Ops:** `noise` (kind value | perlin | fbm | ridged | billow | worley | worley_edge; `scale`
//! cells across the tile, `octaves`, `gain`), `bricks` (rows, cols, mortar, bevel, offset,
//! jitter), `gradient` (axis u | v | radial), `constant` (value or color), `blend` (a, b, mode
//! mix | multiply | add | subtract | screen | overlay | max | min | difference, amount, mask),
//! `curve` (in, points [[x, y]...]), `levels` (in, in_range, out_range), `invert`, `warp` (in,
//! by, amount), `blur` (in, radius px), `normal` (in, strength), `ao` (in, radius, strength),
//! `curvature` (in, strength), `gradient_map` (in, stops [[t, colour]...]). Colours are palette
//! names, material names or `#rrggbb` from the game's style. An input may be a node name or an
//! inline `{ "value": v }` / `{ "color": c }`.
//!
//! **Cutouts (foliage cards, leaves, grass, fences):** `outputs.opacity` (a grey node, 1 = solid)
//! goes into the base colour's alpha, and `outputs.alpha_cutoff` (0.05..0.95, default 0.5) makes the
//! material alpha-tested: texels below it are cut, in the scene, in the sun's shadow and in sight's
//! ID buffer alike. The engine keeps a cutout's coverage through its mip chain
//! (`specula_gpu::preserve_alpha_coverage`), so cards don't thin out with distance.
//!
//! **Bounds (the iGPU is the reference):** sizes are powers of two 16..[`MAX_SIZE`] (256 by
//! default); at most [`MAX_NODES`] nodes; every node's cost is charged to [`MAX_WORK`] before it
//! runs, and an image is freed after its last use (live memory is capped too).
//!
//! **Determinism (F2):** integer hash noise, `f32` basic operations and `sqrt`; rows are baked
//! on worker threads, each pixel independent, so the bits don't depend on the thread count.

use std::collections::BTreeMap;

use specula_core::hash::StableHasher;
use specula_core::Json;

use crate::error::{ErrorCode, RecipeError};
use crate::shape::Rgba;
use crate::style::Style;

/// The format version this crate reads.
pub const FORMAT_VERSION: u32 = 1;
pub const MIN_SIZE: u32 = 16;
pub const MAX_SIZE: u32 = 1024;
pub const DEFAULT_SIZE: u32 = 256;
pub const MAX_NODES: usize = 64;
/// Pixel operations one bake may spend (a pixel of a node costs its per-pixel work): a
/// build's whole budget at [`crate::work::TEXTURE_OP`] each.
pub const MAX_WORK: u64 = crate::work::MAX_BUILD / crate::work::TEXTURE_OP;
/// GPU bytes (mip chains included) of all one model's texture sets together.
pub const MAX_MODEL_GPU_BYTES: u64 = 32 << 20;
/// Bytes of node images alive at once.
pub const MAX_LIVE_BYTES: usize = 160 << 20;

fn err(path: &str, code: ErrorCode, m: impl Into<String>) -> RecipeError {
    RecipeError::new(path, code, m)
}

/// An input to an op: another node or a constant.
#[derive(Clone, Debug, PartialEq)]
pub enum Input {
    Node(usize),
    Value(f32),
    Color(Rgba),
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum NoiseKind {
    Value,
    Perlin,
    Fbm,
    Ridged,
    Billow,
    Worley,
    WorleyEdge,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum BlendMode {
    Mix,
    Multiply,
    Add,
    Subtract,
    Screen,
    Overlay,
    Max,
    Min,
    Difference,
}

#[derive(Clone, Debug, PartialEq)]
pub enum Op {
    Noise { kind: NoiseKind, scale: u32, octaves: u32, gain: f32, seed: u64 },
    Bricks { rows: u32, cols: u32, mortar: f32, bevel: f32, offset: f32, jitter: f32, seed: u64 },
    Gradient { axis: u8 },
    Constant(Input),
    Blend { a: Input, b: Input, mode: BlendMode, amount: f32, mask: Option<Input> },
    Curve { input: Input, points: Vec<[f32; 2]> },
    Levels { input: Input, in_range: [f32; 2], out_range: [f32; 2] },
    Invert(Input),
    Warp { input: Input, by: Input, amount: f32 },
    Blur { input: Input, radius: u32 },
    Normal { input: Input, strength: f32 },
    Ao { input: Input, radius: u32, strength: f32 },
    Curvature { input: Input, strength: f32 },
    GradientMap { input: Input, stops: Vec<(f32, Rgba)> },
}

/// What the material's channels come from.
#[derive(Clone, Debug, PartialEq)]
pub struct Outputs {
    pub base_color: Input,
    /// A normal-map node, or a height to derive one from (with `normal_strength`).
    pub normal: Option<Input>,
    pub height: Option<Input>,
    pub normal_strength: f32,
    pub roughness: Input,
    pub metallic: Input,
    /// Ambient occlusion: a node, or `{radius, strength}` derived from the height; multiplied into
    /// the base colour (the engine's materials have no separate occlusion map).
    pub ao: Option<Input>,
    pub ao_from_height: Option<(u32, f32)>,
    pub emissive: Option<Input>,
    /// Coverage (1 = solid) into the base colour's alpha; with it the material is alpha-tested
    /// at `alpha_cutoff`.
    pub opacity: Option<Input>,
    pub alpha_cutoff: f32,
}

/// A parsed graph.
#[derive(Clone, Debug, PartialEq)]
pub struct TexGraph {
    pub name: String,
    pub size: u32,
    pub seed: u64,
    pub names: Vec<String>,
    pub ops: Vec<Op>,
    pub outputs: Outputs,
}

impl TexGraph {
    /// Deterministic content hash over graph size, seed, op tree, and output wiring for Stage-6 caching.
    pub(crate) fn content_hash(&self) -> u64 {
        let mut h = StableHasher::with_seed(0x7465_7867_7261_7068);
        let hash_in = |h: &mut StableHasher, inp: &Input| match inp {
            Input::Node(i) => { h.write_u8(1); h.write_u64(*i as u64); }
            Input::Value(v) => { h.write_u8(2); h.write_f32(*v + 0.0); }
            Input::Color(c) => { h.write_u8(3); for v in c { h.write_f32(*v + 0.0); } }
        };
        let hash_opt_in = |h: &mut StableHasher, opt: &Option<Input>| match opt {
            Some(inp) => { h.write_u8(1); hash_in(h, inp); }
            None => h.write_u8(0),
        };
        h.write_str(&self.name);
        h.write_u32(self.size);
        h.write_u64(self.seed);
        h.write_u64(self.ops.len() as u64);
        for op in &self.ops {
            match op {
                Op::Noise { kind, scale, octaves, gain, seed } => {
                    h.write_u8(1); h.write_u8(*kind as u8); h.write_u32(*scale); h.write_u32(*octaves); h.write_f32(*gain + 0.0); h.write_u64(*seed);
                }
                Op::Bricks { rows, cols, mortar, bevel, offset, jitter, seed } => {
                    h.write_u8(2); h.write_u32(*rows); h.write_u32(*cols);
                    for v in [*mortar, *bevel, *offset, *jitter] { h.write_f32(v + 0.0); }
                    h.write_u64(*seed);
                }
                Op::Gradient { axis } => { h.write_u8(3); h.write_u8(*axis); }
                Op::Constant(inp) => { h.write_u8(4); hash_in(&mut h, inp); }
                Op::Blend { a, b, mode, amount, mask } => {
                    h.write_u8(5); hash_in(&mut h, a); hash_in(&mut h, b); h.write_u8(*mode as u8); h.write_f32(*amount + 0.0); hash_opt_in(&mut h, mask);
                }
                Op::Curve { input, points } => {
                    h.write_u8(6); hash_in(&mut h, input); h.write_u64(points.len() as u64);
                    for p in points { h.write_f32(p[0] + 0.0); h.write_f32(p[1] + 0.0); }
                }
                Op::Levels { input, in_range, out_range } => {
                    h.write_u8(7); hash_in(&mut h, input);
                    for v in [in_range[0], in_range[1], out_range[0], out_range[1]] { h.write_f32(v + 0.0); }
                }
                Op::Invert(inp) => { h.write_u8(8); hash_in(&mut h, inp); }
                Op::Warp { input, by, amount } => { h.write_u8(9); hash_in(&mut h, input); hash_in(&mut h, by); h.write_f32(*amount + 0.0); }
                Op::Blur { input, radius } => { h.write_u8(10); hash_in(&mut h, input); h.write_u32(*radius); }
                Op::Normal { input, strength } => { h.write_u8(11); hash_in(&mut h, input); h.write_f32(*strength + 0.0); }
                Op::Ao { input, radius, strength } => { h.write_u8(12); hash_in(&mut h, input); h.write_u32(*radius); h.write_f32(*strength + 0.0); }
                Op::Curvature { input, strength } => { h.write_u8(13); hash_in(&mut h, input); h.write_f32(*strength + 0.0); }
                Op::GradientMap { input, stops } => {
                    h.write_u8(14); hash_in(&mut h, input); h.write_u64(stops.len() as u64);
                    for (t, c) in stops { h.write_f32(*t + 0.0); for v in c { h.write_f32(*v + 0.0); } }
                }
            }
        }
        hash_in(&mut h, &self.outputs.base_color);
        hash_opt_in(&mut h, &self.outputs.normal);
        hash_opt_in(&mut h, &self.outputs.height);
        h.write_f32(self.outputs.normal_strength + 0.0);
        hash_in(&mut h, &self.outputs.roughness);
        hash_in(&mut h, &self.outputs.metallic);
        hash_opt_in(&mut h, &self.outputs.ao);
        match self.outputs.ao_from_height {
            Some((r, s)) => { h.write_u8(1); h.write_u32(r); h.write_f32(s + 0.0); }
            None => h.write_u8(0),
        }
        hash_opt_in(&mut h, &self.outputs.emissive);
        hash_opt_in(&mut h, &self.outputs.opacity);
        h.write_f32(self.outputs.alpha_cutoff + 0.0);
        h.finish()
    }
}

/// A baked texture set: RGBA8 images, `size × size`, rows top to bottom.
#[derive(Clone, Debug, PartialEq)]
pub struct TextureSet {
    pub name: String,
    pub size: u32,
    /// sRGB colour; alpha is `outputs.opacity` (255 without one).
    pub base_color: Vec<u8>,
    /// Tangent-space normal (x right = +u, y up = towards the top row, as the engine's normal
    /// maps), unorm.
    pub normal: Option<Vec<u8>>,
    /// glTF metallic-roughness: G roughness, B metallic (R and A unused, 255).
    pub metallic_roughness: Vec<u8>,
    /// sRGB emissive colour, when any.
    pub emissive: Option<Vec<u8>>,
    /// Alpha-tested at this cutoff (the base colour's alpha is coverage); 0 = opaque.
    pub alpha_cutoff: f32,
    /// Content hash of the images.
    pub hash: u64,
    pub work: u64,
}

impl TextureSet {
    /// GPU bytes with mip chains (about 4/3 of the base levels).
    pub fn gpu_bytes(&self) -> u64 {
        let one = self.size as u64 * self.size as u64 * 4;
        let n = 2 + self.normal.is_some() as u64 + self.emissive.is_some() as u64;
        one * n * 4 / 3
    }

    /// A contact strip (base colour, normal, roughness, metallic) as RGBA8, `4·size × size`.
    pub fn strip(&self) -> (u32, u32, Vec<u8>) {
        let s = self.size as usize;
        let w = 4 * s;
        let mut out = vec![0u8; w * s * 4];
        let normal_default: Vec<u8> = [128u8, 128, 255, 255].repeat(s * s);
        let tiles: [(&[u8], Option<usize>); 4] = [
            (&self.base_color, None),
            (self.normal.as_deref().unwrap_or(&normal_default), None),
            (&self.metallic_roughness, Some(1)),
            (&self.metallic_roughness, Some(2)),
        ];
        for (t, (img, chan)) in tiles.iter().enumerate() {
            for y in 0..s {
                for x in 0..s {
                    let src = (y * s + x) * 4;
                    let dst = (y * w + t * s + x) * 4;
                    match chan {
                        None => out[dst..dst + 4].copy_from_slice(&img[src..src + 4]),
                        Some(c) => {
                            let v = img[src + c];
                            out[dst..dst + 4].copy_from_slice(&[v, v, v, 255]);
                        }
                    }
                }
            }
        }
        (w as u32, s as u32, out)
    }
}

// ---------------------------------------------------------------------------------------------
// Parsing

struct P<'a> {
    style: &'a Style,
    names: Vec<String>,
}

fn num(path: &str, v: &Json) -> Result<f32, RecipeError> {
    v.as_f64().filter(|x| x.is_finite()).map(|x| x as f32).ok_or_else(|| err(path, ErrorCode::WrongType, "expected a number"))
}

fn ranged(path: &str, v: Option<&Json>, default: f32, lo: f32, hi: f32) -> Result<f32, RecipeError> {
    let x = match v {
        Some(v) => num(path, v)?,
        None => return Ok(default),
    };
    if x < lo || x > hi {
        return Err(err(path, ErrorCode::OutOfRange, format!("{x} is outside {lo}..{hi}")).with_numbers(x as f64, if x > hi { hi as f64 } else { lo as f64 }));
    }
    Ok(x)
}

fn int(path: &str, v: Option<&Json>, default: u32, lo: u32, hi: u32) -> Result<u32, RecipeError> {
    let x = ranged(path, v, default as f32, lo as f32, hi as f32)?;
    if crate::dmath::fract(x) != 0.0 {
        return Err(err(path, ErrorCode::OutOfRange, format!("{x} must be a whole number")));
    }
    Ok(x as u32)
}

fn pair(path: &str, v: Option<&Json>, default: [f32; 2]) -> Result<[f32; 2], RecipeError> {
    match v {
        None => Ok(default),
        Some(Json::Arr(a)) if a.len() == 2 => Ok([num(&format!("{path}[0]"), &a[0])?, num(&format!("{path}[1]"), &a[1])?]),
        _ => Err(err(path, ErrorCode::WrongType, "expected [a, b]")),
    }
}

impl P<'_> {
    fn color(&self, path: &str, v: &Json) -> Result<Rgba, RecipeError> {
        let s = v.as_str().ok_or_else(|| err(path, ErrorCode::WrongType, "expected a colour (\"#rrggbb\" or a palette/material name)"))?;
        self.style.color(s).ok_or_else(|| err(path, ErrorCode::UnknownColor, format!("'{s}' is not #rrggbb or a palette/material name of the style")))
    }

    fn input(&self, path: &str, v: Option<&Json>) -> Result<Input, RecipeError> {
        let v = v.ok_or_else(|| err(path, ErrorCode::MissingField, "needs an input (a node name, {\"value\": v} or {\"color\": c})"))?;
        match v {
            Json::Str(name) => match self.names.iter().position(|n| n == name) {
                Some(i) => Ok(Input::Node(i)),
                None => Err(err(path, ErrorCode::UnknownName, format!("'{name}' is not an earlier node (known: {})", self.names.join(", ")))),
            },
            Json::Num(_) => Ok(Input::Value(num(path, v)?)),
            Json::Obj(o) => {
                if o.len() != 1 {
                    return Err(err(path, ErrorCode::WrongType, "an inline input is {\"value\": v} or {\"color\": c}"));
                }
                let (k, x) = &o[0];
                match k.as_str() {
                    "value" => Ok(Input::Value(num(&format!("{path}.value"), x)?)),
                    "color" => Ok(Input::Color(self.color(&format!("{path}.color"), x)?)),
                    _ => Err(err(&format!("{path}.{k}"), ErrorCode::UnknownField, "an inline input is {\"value\": v} or {\"color\": c}")),
                }
            }
            _ => Err(err(path, ErrorCode::WrongType, "expected a node name, a number or {\"color\": c}")),
        }
    }

    fn op(&self, path: &str, v: &Json, index: usize, seed: u64) -> Result<Op, RecipeError> {
        let o = v.as_object().ok_or_else(|| err(path, ErrorCode::WrongType, "a node is an object with an \"op\""))?;
        let name = o.iter().find(|(k, _)| k == "op").and_then(|(_, v)| v.as_str()).ok_or_else(|| err(&format!("{path}.op"), ErrorCode::MissingField, "every node needs \"op\""))?;
        let fields: &[&str] = match name {
            "noise" => &["kind", "scale", "octaves", "gain", "seed"],
            "bricks" => &["rows", "cols", "mortar", "bevel", "offset", "jitter", "seed"],
            "gradient" => &["axis"],
            "constant" => &["value", "color"],
            "blend" => &["a", "b", "mode", "amount", "mask"],
            "curve" => &["in", "points"],
            "levels" => &["in", "in_range", "out_range"],
            "invert" => &["in"],
            "warp" => &["in", "by", "amount"],
            "blur" => &["in", "radius"],
            "normal" => &["in", "strength"],
            "ao" => &["in", "radius", "strength"],
            "curvature" => &["in", "strength"],
            "gradient_map" => &["in", "stops"],
            other => {
                return Err(err(
                    &format!("{path}.op"),
                    ErrorCode::UnknownOp,
                    format!("unknown op '{other}' (known: noise, bricks, gradient, constant, blend, curve, levels, invert, warp, blur, normal, ao, curvature, gradient_map)"),
                ))
            }
        };
        for (k, _) in o {
            if k != "op" && k != "note" && !fields.contains(&k.as_str()) {
                return Err(err(&format!("{path}.{k}"), ErrorCode::UnknownField, format!("'{name}' accepts: {}, note", fields.join(", "))));
            }
        }
        let g = |k: &str| o.iter().find(|(n, _)| n == k).map(|(_, v)| v);
        let at = |k: &str| format!("{path}.{k}");
        let node_seed = |extra: Option<&Json>| -> Result<u64, RecipeError> {
            let s = match extra {
                Some(v) => v.as_f64().filter(|x| *x >= 0.0 && crate::dmath::fract_f64(*x) == 0.0 && *x < 9.0e15).ok_or_else(|| err(&at("seed"), ErrorCode::OutOfRange, "seed is a whole number >= 0"))? as u64,
                None => 0,
            };
            let mut h = StableHasher::with_seed(seed);
            h.write_u64(index as u64);
            h.write_u64(s);
            Ok(h.finish())
        };
        Ok(match name {
            "noise" => {
                let kind = match g("kind").map(|v| v.as_str()) {
                    None => NoiseKind::Fbm,
                    Some(Some("value")) => NoiseKind::Value,
                    Some(Some("perlin")) => NoiseKind::Perlin,
                    Some(Some("fbm")) => NoiseKind::Fbm,
                    Some(Some("ridged")) => NoiseKind::Ridged,
                    Some(Some("billow")) => NoiseKind::Billow,
                    Some(Some("worley")) => NoiseKind::Worley,
                    Some(Some("worley_edge")) => NoiseKind::WorleyEdge,
                    _ => return Err(err(&at("kind"), ErrorCode::WrongType, "kind is value, perlin, fbm, ridged, billow, worley or worley_edge")),
                };
                Op::Noise { kind, scale: int(&at("scale"), g("scale"), 4, 1, 256)?, octaves: int(&at("octaves"), g("octaves"), 4, 1, 10)?, gain: ranged(&at("gain"), g("gain"), 0.5, 0.0, 1.0)?, seed: node_seed(g("seed"))? }
            }
            "bricks" => Op::Bricks {
                rows: int(&at("rows"), g("rows"), 8, 1, 128)?,
                cols: int(&at("cols"), g("cols"), 4, 1, 128)?,
                mortar: ranged(&at("mortar"), g("mortar"), 0.04, 0.0, 0.4)?,
                bevel: ranged(&at("bevel"), g("bevel"), 0.08, 0.0, 0.5)?,
                offset: ranged(&at("offset"), g("offset"), 0.5, 0.0, 1.0)?,
                jitter: ranged(&at("jitter"), g("jitter"), 0.0, 0.0, 1.0)?,
                seed: node_seed(g("seed"))?,
            },
            "gradient" => Op::Gradient {
                axis: match g("axis").map(|v| v.as_str()) {
                    None | Some(Some("v")) => 1,
                    Some(Some("u")) => 0,
                    Some(Some("radial")) => 2,
                    _ => return Err(err(&at("axis"), ErrorCode::WrongType, "axis is u, v or radial")),
                },
            },
            "constant" => match (g("value"), g("color")) {
                (Some(v), None) => Op::Constant(Input::Value(num(&at("value"), v)?)),
                (None, Some(c)) => Op::Constant(Input::Color(self.color(&at("color"), c)?)),
                _ => return Err(err(path, ErrorCode::MissingField, "a constant has exactly one of value or color")),
            },
            "blend" => Op::Blend {
                a: self.input(&at("a"), g("a"))?,
                b: self.input(&at("b"), g("b"))?,
                mode: match g("mode").map(|v| v.as_str()) {
                    None | Some(Some("mix")) => BlendMode::Mix,
                    Some(Some("multiply")) => BlendMode::Multiply,
                    Some(Some("add")) => BlendMode::Add,
                    Some(Some("subtract")) => BlendMode::Subtract,
                    Some(Some("screen")) => BlendMode::Screen,
                    Some(Some("overlay")) => BlendMode::Overlay,
                    Some(Some("max")) => BlendMode::Max,
                    Some(Some("min")) => BlendMode::Min,
                    Some(Some("difference")) => BlendMode::Difference,
                    _ => return Err(err(&at("mode"), ErrorCode::WrongType, "mode is mix, multiply, add, subtract, screen, overlay, max, min or difference")),
                },
                amount: ranged(&at("amount"), g("amount"), 1.0, 0.0, 1.0)?,
                mask: g("mask").map(|m| self.input(&at("mask"), Some(m))).transpose()?,
            },
            "curve" => {
                let pts = g("points").and_then(|v| v.as_array()).ok_or_else(|| err(&at("points"), ErrorCode::MissingField, "a curve needs points [[x, y], ...] with x in 0..1"))?;
                if pts.len() < 2 || pts.len() > 32 {
                    return Err(err(&at("points"), ErrorCode::OutOfRange, "a curve needs 2..32 points"));
                }
                let mut points = Vec::new();
                for (i, p) in pts.iter().enumerate() {
                    let q = pair(&format!("{}[{i}]", at("points")), Some(p), [0.0; 2])?;
                    if !(0.0..=1.0).contains(&q[0]) || points.last().is_some_and(|l: &[f32; 2]| q[0] <= l[0]) {
                        return Err(err(&format!("{}[{i}]", at("points")), ErrorCode::OutOfRange, "curve x values rise from 0..1"));
                    }
                    points.push(q);
                }
                Op::Curve { input: self.input(&at("in"), g("in"))?, points }
            }
            "levels" => Op::Levels { input: self.input(&at("in"), g("in"))?, in_range: pair(&at("in_range"), g("in_range"), [0.0, 1.0])?, out_range: pair(&at("out_range"), g("out_range"), [0.0, 1.0])? },
            "invert" => Op::Invert(self.input(&at("in"), g("in"))?),
            "warp" => Op::Warp { input: self.input(&at("in"), g("in"))?, by: self.input(&at("by"), g("by"))?, amount: ranged(&at("amount"), g("amount"), 0.05, 0.0, 1.0)? },
            "blur" => Op::Blur { input: self.input(&at("in"), g("in"))?, radius: int(&at("radius"), g("radius"), 2, 1, 32)? },
            "normal" => Op::Normal { input: self.input(&at("in"), g("in"))?, strength: ranged(&at("strength"), g("strength"), 4.0, 0.0, 64.0)? },
            "ao" => Op::Ao { input: self.input(&at("in"), g("in"))?, radius: int(&at("radius"), g("radius"), 6, 1, 32)?, strength: ranged(&at("strength"), g("strength"), 1.0, 0.0, 4.0)? },
            "curvature" => Op::Curvature { input: self.input(&at("in"), g("in"))?, strength: ranged(&at("strength"), g("strength"), 8.0, 0.0, 256.0)? },
            "gradient_map" => {
                let st = g("stops").and_then(|v| v.as_array()).ok_or_else(|| err(&at("stops"), ErrorCode::MissingField, "gradient_map needs stops [[t, colour], ...]"))?;
                if st.len() < 2 || st.len() > 16 {
                    return Err(err(&at("stops"), ErrorCode::OutOfRange, "gradient_map needs 2..16 stops"));
                }
                let mut stops = Vec::new();
                for (i, s) in st.iter().enumerate() {
                    let p = format!("{}[{i}]", at("stops"));
                    let a = s.as_array().filter(|a| a.len() == 2).ok_or_else(|| err(&p, ErrorCode::WrongType, "a stop is [t, colour]"))?;
                    let t = num(&format!("{p}[0]"), &a[0])?;
                    if !(0.0..=1.0).contains(&t) || stops.last().is_some_and(|l: &(f32, Rgba)| t < l.0) {
                        return Err(err(&format!("{p}[0]"), ErrorCode::OutOfRange, "stop positions rise within 0..1"));
                    }
                    stops.push((t, self.color(&format!("{p}[1]"), &a[1])?));
                }
                Op::GradientMap { input: self.input(&at("in"), g("in"))?, stops }
            }
            _ => unreachable!("listed above"),
        })
    }
}

impl TexGraph {
    /// Parses a graph from its JSON; `path` prefixes error paths (`textures.moss`).
    pub fn parse_json(json: &Json, style: &Style, path: &str) -> Result<TexGraph, RecipeError> {
        let pre = |k: &str| if path.is_empty() { k.to_string() } else { format!("{path}.{k}") };
        crate::error::check_duplicate_keys(json, path)?;
        let o = json.as_object().ok_or_else(|| err(path, ErrorCode::WrongType, "a texture graph is an object"))?;
        const TOP: &[&str] = &["texgraph", "name", "description", "size", "seed", "nodes", "outputs", "note"];
        for (k, _) in o {
            if !TOP.contains(&k.as_str()) {
                return Err(err(&pre(k), ErrorCode::UnknownField, format!("a texture graph accepts: {}", TOP.join(", "))));
            }
        }
        let g = |k: &str| o.iter().find(|(n, _)| n == k).map(|(_, v)| v);
        if let Some(v) = g("texgraph") {
            if v.as_f64() != Some(FORMAT_VERSION as f64) {
                return Err(err(&pre("texgraph"), ErrorCode::OutOfRange, format!("unsupported texgraph version (this build reads {FORMAT_VERSION})")));
            }
        }
        let name = g("name").and_then(|v| v.as_str()).unwrap_or(path).to_string();
        let size = int(&pre("size"), g("size"), DEFAULT_SIZE, MIN_SIZE, MAX_SIZE)?;
        if !size.is_power_of_two() {
            return Err(err(&pre("size"), ErrorCode::OutOfRange, format!("size {size} must be a power of two ({MIN_SIZE}..{MAX_SIZE}); 256 suits the iGPU budget")));
        }
        let seed = match g("seed") {
            Some(v) => v.as_f64().filter(|x| *x >= 0.0 && crate::dmath::fract_f64(*x) == 0.0 && *x < 9.0e15).ok_or_else(|| err(&pre("seed"), ErrorCode::OutOfRange, "seed is a whole number >= 0"))? as u64,
            None => 0,
        };
        let nodes = g("nodes").and_then(|v| v.as_object()).ok_or_else(|| err(&pre("nodes"), ErrorCode::MissingField, "a texture graph needs \"nodes\": {name: {op, ...}}"))?;
        if nodes.len() > MAX_NODES {
            return Err(err(&pre("nodes"), ErrorCode::Limit, format!("{} nodes; at most {MAX_NODES}", nodes.len())).with_numbers(nodes.len() as f64, MAX_NODES as f64));
        }
        let mut p = P { style, names: Vec::new() };
        let mut ops = Vec::new();
        for (i, (n, v)) in nodes.iter().enumerate() {
            let np = format!("{}.{n}", pre("nodes"));
            ops.push(p.op(&np, v, i, seed)?);
            p.names.push(n.clone());
        }
        let outs = g("outputs").and_then(|v| v.as_object()).ok_or_else(|| err(&pre("outputs"), ErrorCode::MissingField, "a texture graph needs \"outputs\" (base_color at least)"))?;
        const OUTS: &[&str] = &["base_color", "normal", "height", "normal_strength", "roughness", "metallic", "ao", "emissive", "opacity", "alpha_cutoff"];
        for (k, _) in outs {
            if !OUTS.contains(&k.as_str()) {
                return Err(err(&format!("{}.{k}", pre("outputs")), ErrorCode::UnknownField, format!("outputs accept: {}", OUTS.join(", "))));
            }
        }
        let og = |k: &str| outs.iter().find(|(n, _)| n == k).map(|(_, v)| v);
        let op = |k: &str| format!("{}.{k}", pre("outputs"));
        let (ao, ao_from_height) = match og("ao") {
            None => (None, None),
            Some(Json::Obj(o)) if o.iter().any(|(k, _)| k == "radius" || k == "strength") => {
                let gg = |k: &str| o.iter().find(|(n, _)| n == k).map(|(_, v)| v);
                (None, Some((int(&format!("{}.radius", op("ao")), gg("radius"), 6, 1, 32)?, ranged(&format!("{}.strength", op("ao")), gg("strength"), 1.0, 0.0, 4.0)?)))
            }
            Some(v) => (Some(p.input(&op("ao"), Some(v))?), None),
        };
        let outputs = Outputs {
            base_color: p.input(&op("base_color"), og("base_color"))?,
            normal: og("normal").map(|v| p.input(&op("normal"), Some(v))).transpose()?,
            height: og("height").map(|v| p.input(&op("height"), Some(v))).transpose()?,
            normal_strength: ranged(&op("normal_strength"), og("normal_strength"), 4.0, 0.0, 64.0)?,
            roughness: og("roughness").map(|v| p.input(&op("roughness"), Some(v))).transpose()?.unwrap_or(Input::Value(0.8)),
            metallic: og("metallic").map(|v| p.input(&op("metallic"), Some(v))).transpose()?.unwrap_or(Input::Value(0.0)),
            ao,
            ao_from_height,
            emissive: og("emissive").map(|v| p.input(&op("emissive"), Some(v))).transpose()?,
            opacity: og("opacity").map(|v| p.input(&op("opacity"), Some(v))).transpose()?,
            alpha_cutoff: ranged(&op("alpha_cutoff"), og("alpha_cutoff"), 0.5, 0.05, 0.95)?,
        };
        if og("alpha_cutoff").is_some() && outputs.opacity.is_none() {
            return Err(err(&op("alpha_cutoff"), ErrorCode::MissingField, "alpha_cutoff cuts the opacity: give outputs.opacity (a grey node, 1 = solid)"));
        }
        if ao_from_height.is_some() && outputs.height.is_none() {
            return Err(err(&op("ao"), ErrorCode::MissingField, "ao {radius, strength} is derived from the height: give outputs.height"));
        }
        Ok(TexGraph { name, size, seed, names: p.names, ops, outputs })
    }

    /// Parses a graph from text.
    pub fn parse(text: &str, style: &Style) -> Result<TexGraph, RecipeError> {
        let json = Json::parse(text).map_err(|e| err("", ErrorCode::Json, e.message.clone()).with_offset(e.offset))?;
        TexGraph::parse_json(&json, style, "")
    }

    /// The work a bake will take (checked before it starts), pixel operations.
    pub fn cost(&self) -> u64 {
        let px = self.size as u64 * self.size as u64;
        // Per pixel, measured on one core (2026-10-22, `work_calibration`): an operation is
        // about 20 ns there ([`crate::work::TEXTURE_OP`]).
        let per = |o: &Op| -> u64 {
            match o {
                Op::Noise { kind, octaves, .. } => *octaves as u64 * if matches!(kind, NoiseKind::Worley | NoiseKind::WorleyEdge) { 30 } else { 12 },
                Op::Bricks { .. } => 12,
                // Four box passes of 2r + 1 taps, plus the copy in.
                Op::Blur { radius, .. } => 4 * (2 * *radius as u64 + 1) + 4,
                Op::Ao { radius, .. } => 44 * *radius as u64,
                Op::Warp { .. } => 22,
                Op::Normal { .. } => 24,
                Op::Curvature { .. } => 16,
                _ => 8,
            }
        };
        let mut w: u64 = self.ops.iter().map(|o| px * per(o)).sum();
        if let Some((r, _)) = self.outputs.ao_from_height {
            w += px * 44 * r as u64;
        }
        // A normal map derived from a height (Sobel taps), and the emissive image.
        if self.derives_normal() {
            w += px * 24;
        }
        if self.outputs.emissive.is_some() {
            w += px * 4;
        }
        if self.outputs.opacity.is_some() {
            w += px * 2;
        }
        w + px * 16
    }

    /// Whether the set has a normal map (given, or derived from the height); charged as if
    /// derived.
    fn derives_normal(&self) -> bool {
        self.outputs.normal.is_some() || (self.outputs.height.is_some() && self.outputs.normal_strength > 0.0)
    }

    /// The GPU bytes its texture set will take (mip chains included), known before baking.
    pub fn gpu_bytes(&self) -> u64 {
        let maps = 2 + self.derives_normal() as u64 + self.outputs.emissive.is_some() as u64;
        self.size as u64 * self.size as u64 * 4 * maps * 4 / 3
    }

    /// Build a deterministic, seamless-tiling organic surface micro-detail graph.
    ///
    /// Every preset stays within [`MAX_WORK`] and [`MAX_MODEL_GPU_BYTES`] up to 512×512
    /// and generates normal, roughness, subtle melanin/mottling albedo, and crease AO maps.
    pub fn organic_preset(params: &MicroDetailParams) -> TexGraph {
        build_organic_preset(params)
    }
}

/// Six procedural organic surface micro-detail families for humans and creatures.
#[derive(Clone, Copy, Debug, PartialEq, Eq, PartialOrd, Ord)]
pub enum MicroDetailPreset {
    Skin,
    Fur,
    Scales,
    Feathers,
    Chitin,
    HornClaw,
}

impl MicroDetailPreset {
    pub const ALL: [MicroDetailPreset; 6] = [
        Self::Skin,
        Self::Fur,
        Self::Scales,
        Self::Feathers,
        Self::Chitin,
        Self::HornClaw,
    ];

    pub fn parse(name: &str) -> Option<Self> {
        match name {
            "skin" => Some(Self::Skin),
            "fur" => Some(Self::Fur),
            "scales" => Some(Self::Scales),
            "feathers" => Some(Self::Feathers),
            "chitin" => Some(Self::Chitin),
            "horn_claw" => Some(Self::HornClaw),
            _ => None,
        }
    }

    pub const fn as_str(self) -> &'static str {
        match self {
            Self::Skin => "skin",
            Self::Fur => "fur",
            Self::Scales => "scales",
            Self::Feathers => "feathers",
            Self::Chitin => "chitin",
            Self::HornClaw => "horn_claw",
        }
    }
}

/// Parameters controlling an organic [`TexGraph::organic_preset`] bake.
#[derive(Clone, Debug, PartialEq)]
pub struct MicroDetailParams {
    pub preset: MicroDetailPreset,
    pub base_color: Rgba,
    pub size: u32,
    pub seed: u64,
    pub normal_strength: f32,
    pub roughness_base: f32,
    pub color_variation: f32,
    pub ao_strength: f32,
}

impl MicroDetailParams {
    /// Physically grounded default parameters for `preset` tinted around `base_color`.
    pub fn for_preset(preset: MicroDetailPreset, base_color: Rgba) -> Self {
        let (normal_strength, roughness_base, color_variation, ao_strength) = match preset {
            MicroDetailPreset::Skin => (0.22, 0.56, 0.012, 0.14),
            MicroDetailPreset::Fur => (2.6, 0.72, 0.14, 0.55),
            MicroDetailPreset::Scales => (3.4, 0.40, 0.14, 0.65),
            MicroDetailPreset::Feathers => (2.4, 0.58, 0.12, 0.45),
            MicroDetailPreset::Chitin => (2.0, 0.26, 0.10, 0.45),
            MicroDetailPreset::HornClaw => (3.2, 0.44, 0.16, 0.60),
        };
        Self {
            preset,
            base_color,
            size: DEFAULT_SIZE,
            seed: 1,
            normal_strength,
            roughness_base,
            color_variation,
            ao_strength,
        }
    }
}

fn clamp_pow2_size(size: u32) -> u32 {
    let s = size.clamp(MIN_SIZE, MAX_SIZE);
    if s.is_power_of_two() {
        s
    } else {
        s.next_power_of_two().min(MAX_SIZE)
    }
}

fn shift_color(base: Rgba, factor: f32, bias: [f32; 3]) -> Rgba {
    [
        (base[0] * factor + bias[0]).clamp(0.0, 1.0),
        (base[1] * factor + bias[1]).clamp(0.0, 1.0),
        (base[2] * factor + bias[2]).clamp(0.0, 1.0),
        base[3],
    ]
}

fn build_organic_preset(params: &MicroDetailParams) -> TexGraph {
    let size = clamp_pow2_size(params.size);
    let seed = params.seed;
    let base = params.base_color;
    let var = if params.color_variation.is_finite() { params.color_variation.clamp(0.0, 0.5) } else { 0.08 };
    let normal_strength = if params.normal_strength.is_finite() { params.normal_strength.clamp(0.0, 16.0) } else { 2.0 };
    let rough_base = if params.roughness_base.is_finite() { params.roughness_base.clamp(0.05, 0.95) } else { 0.5 };
    let ao_scale = if params.ao_strength.is_finite() { params.ao_strength.clamp(0.0, 1.0) } else { 0.45 };

    let s0 = seed.wrapping_mul(0x9e37_79b9_7f4a_7c15).wrapping_add(11);
    let s1 = seed.wrapping_mul(0xbf58_476d_1ce4_e5b9).wrapping_add(37);
    let s2 = seed.wrapping_mul(0x94d0_49bb_1331_11eb).wrapping_add(73);

    let mut names = Vec::with_capacity(10);
    let mut ops = Vec::with_capacity(10);
    let mut push = |name: &str, op: Op| -> Input {
        let idx = ops.len();
        names.push(name.to_string());
        ops.push(op);
        Input::Node(idx)
    };

    let (albedo, height, rough, ao_strength) = match params.preset {
        MicroDetailPreset::Skin => {
            let dark_mottle = shift_color(base, 1.0 - 0.95 * var, [0.32 * var, -0.10 * var, -0.12 * var]);
            let pore_dark = shift_color(base, 1.0 - 1.25 * var, [0.18 * var, -0.06 * var, -0.08 * var]);
            let light_skin = shift_color(base, 1.0 + 0.70 * var, [0.06 * var, 0.05 * var, 0.03 * var]);

            let pores = push("pores", Op::Noise { kind: NoiseKind::Worley, scale: 36, octaves: 1, gain: 0.5, seed: s0 });
            let grain = push("grain", Op::Noise { kind: NoiseKind::Fbm, scale: 18, octaves: 3, gain: 0.52, seed: s1 });
            let height = push("height", Op::Blend { a: pores, b: grain, mode: BlendMode::Mix, amount: 0.45, mask: None });
            let mottle = push("mottle", Op::Noise { kind: NoiseKind::Fbm, scale: 5, octaves: 3, gain: 0.5, seed: s2 });
            let base_tone = push("base_tone", Op::GradientMap { input: mottle, stops: vec![(0.2, dark_mottle), (0.52, base), (0.85, light_skin)] });
            let pore_tone = push("pore_tone", Op::GradientMap { input: height.clone(), stops: vec![(0.0, pore_dark), (0.65, base), (1.0, light_skin)] });
            let albedo = push("albedo", Op::Blend { a: base_tone, b: pore_tone, mode: BlendMode::Mix, amount: 0.35, mask: None });
            let rough = push(
                "rough",
                Op::Levels {
                    input: height.clone(),
                    in_range: [0.15, 0.85],
                    out_range: [(rough_base + 0.10).min(0.96), (rough_base - 0.08).max(0.12)],
                },
            );
            (albedo, height, rough, ao_scale)
        }
        MicroDetailPreset::Fur => {
            let undercoat = shift_color(base, 1.0 - 1.40 * var, [-0.04 * var, -0.05 * var, -0.06 * var]);
            let guard_tip = shift_color(base, 1.0 + 0.90 * var, [0.08 * var, 0.07 * var, 0.05 * var]);

            let strands = push("strands", Op::Bricks { rows: 8, cols: 24, mortar: 0.04, bevel: 0.32, offset: 0.5, jitter: 0.45, seed: s0 });
            let flow = push("flow", Op::Noise { kind: NoiseKind::Fbm, scale: 6, octaves: 3, gain: 0.5, seed: s1 });
            let warped = push("warped_strands", Op::Warp { input: strands, by: flow.clone(), amount: 0.06 });
            let fine = push("fine_hairs", Op::Noise { kind: NoiseKind::Ridged, scale: 24, octaves: 2, gain: 0.55, seed: s2 });
            let height = push("height", Op::Blend { a: warped, b: fine, mode: BlendMode::Mix, amount: 0.45, mask: None });
            let coat_tone = push("coat_tone", Op::GradientMap { input: flow, stops: vec![(0.15, undercoat), (0.55, base), (0.90, guard_tip)] });
            let strand_tone = push("strand_tone", Op::GradientMap { input: height.clone(), stops: vec![(0.0, undercoat), (0.60, base), (1.0, guard_tip)] });
            let albedo = push("albedo", Op::Blend { a: coat_tone, b: strand_tone, mode: BlendMode::Mix, amount: 0.55, mask: None });
            let rough = push(
                "rough",
                Op::Levels {
                    input: height.clone(),
                    in_range: [0.10, 0.90],
                    out_range: [(rough_base + 0.14).min(0.98), (rough_base - 0.12).max(0.25)],
                },
            );
            (albedo, height, rough, ao_scale)
        }
        MicroDetailPreset::Scales => {
            let seam_dark = shift_color(base, 1.0 - 1.55 * var, [-0.06 * var, -0.04 * var, -0.04 * var]);
            let dome_hi = shift_color(base, 1.0 + 0.85 * var, [0.06 * var, 0.08 * var, 0.04 * var]);

            let imbricate = push("imbricate", Op::Bricks { rows: 16, cols: 16, mortar: 0.06, bevel: 0.32, offset: 0.5, jitter: 0.22, seed: s0 });
            let organic = push("organic", Op::Noise { kind: NoiseKind::Fbm, scale: 6, octaves: 3, gain: 0.5, seed: s1 });
            let scales_w = push("scales_warped", Op::Warp { input: imbricate, by: organic.clone(), amount: 0.045 });
            let cells = push("cells", Op::Noise { kind: NoiseKind::WorleyEdge, scale: 16, octaves: 1, gain: 0.5, seed: s2 });
            let height = push("height", Op::Blend { a: scales_w, b: cells, mode: BlendMode::Multiply, amount: 0.35, mask: None });
            let tone_scale = push("tone_scale", Op::GradientMap { input: height.clone(), stops: vec![(0.0, seam_dark), (0.55, base), (0.95, dome_hi)] });
            let tone_mottle = push("tone_mottle", Op::GradientMap { input: organic, stops: vec![(0.20, seam_dark), (0.55, base), (0.85, dome_hi)] });
            let albedo = push("albedo", Op::Blend { a: tone_scale, b: tone_mottle, mode: BlendMode::Mix, amount: 0.35, mask: None });
            let rough = push(
                "rough",
                Op::Levels {
                    input: height.clone(),
                    in_range: [0.05, 0.90],
                    out_range: [(rough_base + 0.24).min(0.95), (rough_base - 0.14).max(0.12)],
                },
            );
            (albedo, height, rough, ao_scale)
        }
        MicroDetailPreset::Feathers => {
            let barb_shadow = shift_color(base, 1.0 - 1.35 * var, [-0.04 * var, -0.02 * var, 0.04 * var]);
            let sheen_tip = shift_color(base, 1.0 + 0.80 * var, [0.04 * var, 0.06 * var, 0.08 * var]);

            let vanes = push("vanes", Op::Bricks { rows: 8, cols: 16, mortar: 0.04, bevel: 0.30, offset: 0.5, jitter: 0.25, seed: s0 });
            let barbules = push("barbules", Op::Bricks { rows: 16, cols: 32, mortar: 0.04, bevel: 0.35, offset: 0.25, jitter: 0.20, seed: s1 });
            let flow = push("flow", Op::Noise { kind: NoiseKind::Fbm, scale: 5, octaves: 3, gain: 0.5, seed: s2 });
            let warped = push("warped_barbules", Op::Warp { input: barbules, by: flow.clone(), amount: 0.04 });
            let height = push("height", Op::Blend { a: vanes, b: warped, mode: BlendMode::Mix, amount: 0.50, mask: None });
            let tone_vane = push("tone_vane", Op::GradientMap { input: height.clone(), stops: vec![(0.0, barb_shadow), (0.55, base), (0.95, sheen_tip)] });
            let tone_mottle = push("tone_mottle", Op::GradientMap { input: flow, stops: vec![(0.20, barb_shadow), (0.50, base), (0.85, sheen_tip)] });
            let albedo = push("albedo", Op::Blend { a: tone_vane, b: tone_mottle, mode: BlendMode::Mix, amount: 0.40, mask: None });
            let rough = push(
                "rough",
                Op::Levels {
                    input: height.clone(),
                    in_range: [0.10, 0.90],
                    out_range: [(rough_base + 0.14).min(0.95), (rough_base - 0.10).max(0.22)],
                },
            );
            (albedo, height, rough, ao_scale)
        }
        MicroDetailPreset::Chitin => {
            let pit_dark = shift_color(base, 1.0 - 1.45 * var, [-0.03 * var, -0.02 * var, 0.04 * var]);
            let sheen_hi = shift_color(base, 1.0 + 0.75 * var, [0.02 * var, 0.06 * var, 0.08 * var]);

            let pits = push("pits", Op::Noise { kind: NoiseKind::Worley, scale: 28, octaves: 1, gain: 0.5, seed: s0 });
            let plateau = push("plateau", Op::Levels { input: pits, in_range: [0.0, 0.45], out_range: [0.25, 1.0] });
            let wear = push("micro_wear", Op::Noise { kind: NoiseKind::Fbm, scale: 12, octaves: 3, gain: 0.5, seed: s1 });
            let height = push("height", Op::Blend { a: plateau, b: wear.clone(), mode: BlendMode::Multiply, amount: 0.28, mask: None });
            let tone_shell = push("tone_shell", Op::GradientMap { input: height.clone(), stops: vec![(0.15, pit_dark), (0.70, base), (1.0, sheen_hi)] });
            let tone_mottle = push("tone_mottle", Op::GradientMap { input: wear, stops: vec![(0.15, pit_dark), (0.55, base), (0.90, sheen_hi)] });
            let albedo = push("albedo", Op::Blend { a: tone_shell, b: tone_mottle, mode: BlendMode::Mix, amount: 0.45, mask: None });
            let rough = push(
                "rough",
                Op::Levels {
                    input: height.clone(),
                    in_range: [0.20, 0.95],
                    out_range: [(rough_base + 0.22).min(0.85), (rough_base - 0.08).max(0.10)],
                },
            );
            (albedo, height, rough, ao_scale)
        }
        MicroDetailPreset::HornClaw => {
            let groove_dark = shift_color(base, 1.0 - 1.50 * var, [-0.04 * var, -0.06 * var, -0.08 * var]);
            let ridge_hi = shift_color(base, 1.0 + 0.85 * var, [0.08 * var, 0.06 * var, 0.02 * var]);

            let rings = push("growth_rings", Op::Bricks { rows: 14, cols: 6, mortar: 0.03, bevel: 0.22, offset: 0.0, jitter: 0.30, seed: s0 });
            let fibers = push("keratin_fibers", Op::Bricks { rows: 6, cols: 24, mortar: 0.04, bevel: 0.36, offset: 0.25, jitter: 0.35, seed: s1 });
            let grain = push("grain", Op::Noise { kind: NoiseKind::Fbm, scale: 6, octaves: 3, gain: 0.5, seed: s2 });
            let rings_w = push("rings_warped", Op::Warp { input: rings, by: grain.clone(), amount: 0.05 });
            let height = push("height", Op::Blend { a: rings_w, b: fibers, mode: BlendMode::Mix, amount: 0.48, mask: None });
            let tone_ridge = push("tone_ridge", Op::GradientMap { input: height.clone(), stops: vec![(0.0, groove_dark), (0.55, base), (0.95, ridge_hi)] });
            let tone_band = push("tone_band", Op::GradientMap { input: grain, stops: vec![(0.15, groove_dark), (0.55, base), (0.90, ridge_hi)] });
            let albedo = push("albedo", Op::Blend { a: tone_ridge, b: tone_band, mode: BlendMode::Mix, amount: 0.40, mask: None });
            let rough = push(
                "rough",
                Op::Levels {
                    input: height.clone(),
                    in_range: [0.10, 0.90],
                    out_range: [(rough_base + 0.18).min(0.92), (rough_base - 0.12).max(0.16)],
                },
            );
            (albedo, height, rough, ao_scale)
        }
    };

    TexGraph {
        name: format!("organic_{}", params.preset.as_str()),
        size,
        seed,
        names,
        ops,
        outputs: Outputs {
            base_color: albedo,
            normal: None,
            height: Some(height),
            normal_strength,
            roughness: rough,
            metallic: Input::Value(0.0),
            ao: None,
            ao_from_height: if ao_strength > 0.0 { Some((2, ao_strength)) } else { None },
            emissive: None,
            opacity: None,
            alpha_cutoff: 0.5,
        },
    }
}

// ---------------------------------------------------------------------------------------------
// Alpha-tested hair and fur strand cards (`pilus`, REALISM_SIGHT_HANDLES.md §2.4)
//
// A strand card is a narrow quad strip: `u` runs across it (0..1), `v` runs from the root (0, the
// image's top row) to the tip (1). Its texture draws 18–36 individual tapered fibres: they overlap
// densely near the root, so the scalp never shows through, then thin out and separate into
// irregular wisps, so the card's silhouette breaks up instead of ending in a hard edge. Every
// fibre is a tiny cylinder seen side-on, which is what the normal map records; the alpha is the
// coverage the engine tests at [`CARD_ALPHA_CUTOFF`] (and keeps through the mips).

/// The cutoff every strand-card set is alpha-tested at.
pub const CARD_ALPHA_CUTOFF: f32 = 0.35;
/// Smallest strand-card texture edge (texels).
pub const CARD_MIN_SIZE: u32 = 64;
/// Largest strand-card texture edge (texels).
pub const CARD_MAX_SIZE: u32 = 512;

/// The five strand-card texture families (`human_straight` … `mane_lock`).
#[derive(Clone, Copy, Debug, PartialEq, Eq, PartialOrd, Ord, Hash)]
pub enum CardKind {
    HumanStraight,
    HumanWavy,
    HumanCurly,
    FurTuft,
    ManeLock,
}

/// How a [`CardKind`]'s fibres are laid out (all in texture units).
struct CardShape {
    strands: u32,
    wave_amp: f32,
    wave_cycles: f32,
    /// How far fibres converge into one point at the tip (0 = parallel, 1 = one point).
    clump: f32,
    /// How far fibres fan apart towards the tip.
    spread: f32,
    /// Shortest fibre (as a fraction of the card) — the irregular, wispy tips.
    min_len: f32,
    /// How much darker the root is than the body (albedo), and how much it is occluded (ORM R).
    root_dark: f32,
    root_occl: f32,
    /// Where the solid core of the lock gives way to separate fibres (`v`).
    fill_end: f32,
}

impl CardKind {
    pub const ALL: [CardKind; 5] = [Self::HumanStraight, Self::HumanWavy, Self::HumanCurly, Self::FurTuft, Self::ManeLock];

    pub fn parse(s: &str) -> Option<Self> {
        match s {
            "human_straight" => Some(Self::HumanStraight),
            "human_wavy" => Some(Self::HumanWavy),
            "human_curly" => Some(Self::HumanCurly),
            "fur_tuft" => Some(Self::FurTuft),
            "mane_lock" => Some(Self::ManeLock),
            _ => None,
        }
    }

    pub const fn as_str(self) -> &'static str {
        match self {
            Self::HumanStraight => "human_straight",
            Self::HumanWavy => "human_wavy",
            Self::HumanCurly => "human_curly",
            Self::FurTuft => "fur_tuft",
            Self::ManeLock => "mane_lock",
        }
    }

    const fn shape(self) -> CardShape {
        match self {
            Self::HumanStraight => CardShape { strands: 32, wave_amp: 0.004, wave_cycles: 0.8, clump: 0.0, spread: 0.10, min_len: 0.70, root_dark: 0.10, root_occl: 0.18, fill_end: 0.80 },
            Self::HumanWavy => CardShape { strands: 28, wave_amp: 0.020, wave_cycles: 2.2, clump: 0.05, spread: 0.14, min_len: 0.66, root_dark: 0.10, root_occl: 0.18, fill_end: 0.80 },
            Self::HumanCurly => CardShape { strands: 22, wave_amp: 0.034, wave_cycles: 4.5, clump: 0.10, spread: 0.20, min_len: 0.62, root_dark: 0.10, root_occl: 0.18, fill_end: 0.56 },
            Self::FurTuft => CardShape { strands: 26, wave_amp: 0.010, wave_cycles: 1.2, clump: 0.55, spread: 0.0, min_len: 0.62, root_dark: 0.32, root_occl: 0.5, fill_end: 0.56 },
            Self::ManeLock => CardShape { strands: 20, wave_amp: 0.014, wave_cycles: 1.6, clump: 0.30, spread: 0.06, min_len: 0.70, root_dark: 0.32, root_occl: 0.5, fill_end: 0.56 },
        }
    }
}

/// PCG RXS-M-XS integer hash (O'Neill 2014): the strand cards' only randomness.
#[inline]
fn pcg(v: u32) -> u32 {
    let state = v.wrapping_mul(747_796_405).wrapping_add(2_891_336_453);
    let word = ((state >> ((state >> 28) + 4)) ^ state).wrapping_mul(277_803_737);
    (word >> 22) ^ word
}

/// Deterministic uniform `[0, 1)` for fibre `strand`, draw `k`, from `seed`.
fn card_rand(seed: u64, strand: u32, k: u32) -> f32 {
    let s = (seed as u32) ^ ((seed >> 32) as u32).rotate_left(16);
    let h = pcg(s ^ pcg(strand.wrapping_mul(0x9E37_79B9) ^ pcg(k.wrapping_add(0x68E3_1DA4))));
    (h >> 8) as f32 / 16_777_216.0
}

#[inline]
fn smoothstep(e0: f32, e1: f32, x: f32) -> f32 {
    let t = ((x - e0) / (e1 - e0)).clamp(0.0, 1.0);
    t * t * (3.0 - 2.0 * t)
}

/// One fibre inside a 3-column strand-card atlas (`col ∈ 0..=2` in local column `u ∈ [0, 1]`).
struct Fibre {
    col: u8,
    root_u: f32,
    half_w: f32,
    len: f32,
    phase: f32,
    wave_amp: f32,
    drift: f32,
    melanin: f32,
    rough: f32,
    depth: f32,
}

/// A fibre's centre `u` (in local column space `[0, 1]`) at height `v`.
fn fibre_center(f: &Fibre, s: &CardShape, v: f32) -> f32 {
    let spread = if f.col == 2 { s.spread * 1.25 } else { s.spread };
    let clump = if f.col == 2 { s.clump * 0.35 } else { s.clump };
    let fan = f.root_u + (f.root_u - 0.5) * spread * v * v + f.drift * v;
    let target = 0.5 + (f.root_u - 0.5) * 0.3;
    let c = fan + (target - fan) * clump * smoothstep(0.0, 1.0, v);
    let wave = f.wave_amp * crate::dmath::sin(std::f32::consts::TAU * s.wave_cycles * v + f.phase) * (v * 4.0).min(1.0);
    c + wave
}

/// Bakes the 3-column clump/wispy strand-card atlas texture set for `kind`:
/// - **Column 0 (`u ∈ [0, 1/3]`):** dense foundation clump (packed overlapping strands, deep root fill).
/// - **Column 1 (`u ∈ [1/3, 2/3]`):** mid layered clump with strong dark inter-strand valleys
///   (`ao = 0.55..1.0`) and crisp macro-clump + cylindrical fibre normal relief (`nx >= 0.38`).
/// - **Column 2 (`u ∈ [2/3, 1]`):** sparse 5–8 filament wispy flyaway strip with natural multi-point tips.
///
/// Alpha coverage is tested at [`CARD_ALPHA_CUTOFF`]; albedo runs from `base_color` at the root
/// to `tip_color` at the tip with per-fibre melanin contrast; normal map carries cylindrical
/// cross-strand normals; glTF ORM encodes R = inter-fibre & root AO, G = roughness `0.28..0.46`,
/// B = metallic `0`. Strictly deterministic (`pcg`, `sqrt`, `dmath::sin`).
pub fn pilus_card_texture(kind: CardKind, base_color: Rgba, tip_color: Rgba, size: u32, seed: u64) -> TextureSet {
    let size_u = size.clamp(CARD_MIN_SIZE, CARD_MAX_SIZE).next_power_of_two().min(CARD_MAX_SIZE);
    let n = size_u as usize;
    let shape = kind.shape();
    let seed = seed ^ (kind as u64 + 1).wrapping_mul(0x9E37_79B9_7F4A_7C15);
    let col0_n = ((shape.strands as i32 / 2) + (pcg(seed as u32 ^ 0xC0FF_EE11) % 3) as i32).clamp(13, 18) as u32;
    let col1_n = ((shape.strands as i32 * 2 / 5) + (pcg(seed as u32 ^ 0xA11C_E017) % 3) as i32).clamp(10, 14) as u32;
    let col2_n = 6 + (pcg(seed as u32 ^ 0xF1EA_0007) % 3); // 6..=8 sparse wispy filaments
    let total_count = col0_n + col1_n + col2_n;
    let mut fibres: Vec<Fibre> = Vec::with_capacity(total_count as usize);
    let mut sid = 0u32;
    for (col, c_n) in [(0u8, col0_n), (1u8, col1_n), (2u8, col2_n)] {
        for i in 0..c_n {
            let r = |k: u32| card_rand(seed, sid, k);
            let raw_slot = (i as f32 + 0.5 + (r(0) - 0.5) * if col == 2 { 0.58 } else { 0.44 }) / c_n as f32;
            let clump_freq = match col {
                0 => 2.0,
                1 => 3.0,
                _ => 4.0,
            };
            let clump_pull = match col {
                0 => 0.018,
                1 => 0.048,
                _ => 0.022,
            };
            let slot = (raw_slot + clump_pull * crate::dmath::sin(raw_slot * clump_freq * std::f32::consts::TAU)).clamp(0.04, 0.96);
            let dist_from_center = (slot - 0.5).abs() * 2.0;
            let len_cap = (0.98 - (if col == 2 { 0.24 } else { 0.30 }) * dist_from_center * dist_from_center).max(shape.min_len + 0.04);
            let len_floor = match col {
                0 => (shape.min_len - 0.06).max(0.56),
                1 => (shape.min_len - 0.16).max(0.46),
                _ => (shape.min_len - 0.24).max(0.38),
            };
            let len_t = 0.12 + 0.88 * r(2);
            let len = if col == 2 {
                // Distinct staggered multi-point wispy flyaway tips.
                len_floor + (len_cap - len_floor) * (0.15 + 0.85 * r(2))
            } else if i % 3 == 0 {
                len_floor + (len_cap - len_floor) * (0.20 + 0.65 * len_t)
            } else {
                shape.min_len + (len_cap - shape.min_len) * len_t
            };
            let base_hw = match col {
                0 => 0.56 / c_n as f32 * (0.92 + 0.42 * r(1)),
                1 => 0.46 / c_n as f32 * (0.82 + 0.48 * r(1)),
                _ => 0.28 / c_n as f32 * (0.78 + 0.52 * r(1)),
            };
            fibres.push(Fibre {
                col,
                root_u: 0.07 + 0.86 * slot,
                half_w: base_hw,
                len,
                phase: std::f32::consts::TAU * r(3),
                wave_amp: shape.wave_amp * (if col == 2 { 1.45 } else { 1.0 }) * (0.65 + 0.70 * r(4)),
                drift: (r(5) - 0.5) * if col == 2 { 0.065 } else { 0.036 },
                melanin: if col == 1 { 0.68 + 0.58 * r(6) } else { 0.74 + 0.50 * r(6) },
                rough: 0.28 + 0.18 * r(7),
                depth: r(8),
            });
            sid += 1;
        }
    }
    let px = 1.0 / n as f32;
    let col_px = 3.0 * px;
    let to8 = |v: f32| (v.clamp(0.0, 1.0) * 255.0 + 0.5) as u8;
    let mut base = Vec::with_capacity(n * n * 4);
    let mut normal = Vec::with_capacity(n * n * 4);
    let mut mr = Vec::with_capacity(n * n * 4);
    // Per row: each fibre's local-column centre, half-width across local `u`, slope, and tip fade.
    let mut row: Vec<Option<(f32, f32, f32, f32)>> = Vec::with_capacity(fibres.len());
    for y in 0..n {
        let v = (y as f32 + 0.5) * px;
        let root_flare_dense = 1.0 + 0.55 * (1.0 - smoothstep(0.0, 0.32, v));
        let root_flare_wisp = 1.0 + 0.85 * (1.0 - smoothstep(0.0, 0.22, v));
        row.clear();
        for f in &fibres {
            let tl = v / f.len;
            if tl >= 1.0 {
                row.push(None);
                continue;
            }
            let converge = (if f.col == 2 { 0.12 } else { 0.24 }) * smoothstep(0.45, 0.98, v);
            let c_raw = fibre_center(f, &shape, v);
            let c = c_raw + (0.5 - c_raw) * converge;
            let c_p = fibre_center(f, &shape, v + px);
            let c_m = fibre_center(f, &shape, v - px);
            let slope = ((c_p + (0.5 - c_p) * converge) - (c_m + (0.5 - c_m) * converge)) / (2.0 * px);
            let taper = (1.0 - tl * 0.92).max(0.0).sqrt() * (1.0 - 0.24 * tl);
            let flare = if f.col == 2 { root_flare_wisp } else { root_flare_dense };
            let across = f.half_w * flare * taper.max(0.18) * (1.0 + (slope / 3.0) * (slope / 3.0)).sqrt();
            let fade = 1.0 - 0.82 * smoothstep(0.56, 1.0, tl);
            row.push(Some((c, across, slope, fade)));
        }
        let grad = (1.0 - shape.root_dark) + (shape.root_dark + 0.16) * smoothstep(0.0, 1.0, v);
        let mix = smoothstep(0.15, 1.0, v);
        let tint = [0, 1, 2].map(|k| base_color[k] + (tip_color[k] - base_color[k]) * mix);
        let root_dark_rgb = [0, 1, 2].map(|k| base_color[k] * (1.0 - shape.root_dark) * 0.92);
        let root_ao = 1.0 - (shape.root_occl + 0.16).min(0.42) * (1.0 - smoothstep(0.0, 0.38, v));
        let tip_cut = if y + 1 == n { 0.0 } else { 1.0 - smoothstep(0.88, 0.985, v) };
        for x in 0..n {
            let u = (x as f32 + 0.5) * px;
            let col_f = u * 3.0;
            let col = (col_f as usize).min(2) as u8;
            let lu = (col_f - f32::from(col)).clamp(0.0, 1.0);
            let mut clear = 1.0f32;
            let mut best: Option<(f32, usize, f32, f32)> = None;
            let mut overlap_cnt = 0u32;
            for (i, fr) in row.iter().enumerate() {
                if fibres[i].col != col {
                    continue;
                }
                let Some((c, across, slope, fade)) = *fr else { continue };
                let du = lu - c;
                if du.abs() > across + col_px {
                    continue;
                }
                let cov = ((across - du.abs()) / col_px + 0.5).clamp(0.0, 1.0) * fade;
                if cov > 0.15 {
                    overlap_cnt += 1;
                }
                clear *= 1.0 - cov;
                let d = (du / across).clamp(-1.0, 1.0);
                let score = fibres[i].depth + 0.35 * (1.0 - d * d);
                if cov > 0.0 && best.is_none_or(|b| score > b.0) {
                    best = Some((score, i, d, slope));
                }
            }
            // Crisp column margins (zero cross-column bleed + clean x=0 / x=n-1 cut).
            let edge_cut = if x == 0 || x + 1 == n { 0.0 } else { 1.0 };
            let margin = smoothstep(0.015, 0.075, lu) * smoothstep(0.015, 0.075, 1.0 - lu) * edge_cut;
            let (root_fill, core_hw) = match col {
                0 => (0.94 * (1.0 - smoothstep(0.14, (shape.fill_end * 0.58).max(0.32), v)), 0.44 * (1.0 - 0.58 * smoothstep(0.10, 0.40, v))),
                1 => (0.86 * (1.0 - smoothstep(0.10, (shape.fill_end * 0.42).max(0.26), v)), 0.42 * (1.0 - 0.68 * smoothstep(0.08, 0.34, v))),
                _ => (0.525 * (1.0 - smoothstep(0.10, 0.28, v)), 0.44 * (1.0 - 0.80 * smoothstep(0.08, 0.28, v))),
            };
            let core_u = 1.0 - smoothstep(core_hw - 0.06, core_hw + 0.02, (lu - 0.5).abs());
            let core_alpha = root_fill * core_u;
            // Macro clump arch normal across local column (`nx = 0.38` on mid layered clump) + deep valley AO.
            let clump_d = ((lu - 0.5) * 2.0).clamp(-1.0, 1.0);
            let (rgb, alpha, nrm, ao, rough) = match best {
                Some((_, i, d, slope)) => {
                    let f = &fibres[i];
                    let dome = (1.0 - d * d).max(0.0).sqrt();
                    let valley_ao = match col {
                        0 => 0.68 + 0.32 * dome,
                        1 => (0.55 + 0.45 * dome) * if overlap_cnt >= 2 { 0.94 } else { 1.0 },
                        _ => 0.62 + 0.38 * dome,
                    };
                    let k = grad * f.melanin * (0.76 + 0.24 * dome) * (0.82 + 0.18 * valley_ao);
                    let nx_fibre = 0.78 * d + 0.08 * crate::dmath::sin(std::f32::consts::PI * 3.0 * d + f.phase);
                    let nx_clump = match col {
                        0 => 0.24 * clump_d,
                        1 => 0.38 * clump_d,
                        _ => 0.16 * clump_d,
                    };
                    let nx = (nx_fibre + nx_clump).clamp(-0.92, 0.92);
                    let s_eff = slope / 3.0;
                    let l = (1.0 + s_eff * s_eff).sqrt();
                    let (x_, y_) = (nx / l, (nx * s_eff / l).clamp(-0.6, 0.6));
                    let z_ = (1.0 - x_ * x_ - y_ * y_).max(0.04).sqrt();
                    // Fine vellus / wispy column (`col == 2`) caps peak single-face optical
                    // coverage at `0.525` (> Vulkan Pass-1 `core_cut = 0.48`, and double-sided
                    // shell opacity `1 - (1 - 0.525)^2 = 0.774 < 0.80` while `>= 0.50` vis50).
                    let col_cap = if col == 2 { 0.525 } else { 1.0 };
                    let a = (1.0 - clear).max(core_alpha).min(col_cap) * margin * tip_cut;
                    ([tint[0] * k, tint[1] * k, tint[2] * k], a, [x_, y_, z_], (root_ao * valley_ao).clamp(0.45, 1.0), f.rough)
                }
                None => {
                    let a = core_alpha * margin * tip_cut;
                    let valley_ao = (root_ao * 0.55).clamp(0.40, 0.90);
                    let nx = (0.38 * clump_d).clamp(-0.85, 0.85);
                    let z_ = (1.0 - nx * nx).max(0.04).sqrt();
                    (root_dark_rgb, a, [nx, 0.0, z_], valley_ao, 0.44)
                }
            };
            base.extend_from_slice(&[to8(rgb[0]), to8(rgb[1]), to8(rgb[2]), to8(alpha)]);
            normal.extend_from_slice(&[to8(nrm[0] * 0.5 + 0.5), to8(nrm[1] * 0.5 + 0.5), to8(nrm[2] * 0.5 + 0.5), 255]);
            mr.extend_from_slice(&[to8(ao), to8(rough), 0, 255]);
        }
    }
    let mut h = StableHasher::with_seed(0x7069_6c75);
    h.write_str(kind.as_str());
    h.write_u32(size_u);
    h.write_bytes(&base);
    h.write_bytes(&normal);
    h.write_bytes(&mr);
    h.write_u32(CARD_ALPHA_CUTOFF.to_bits());
    TextureSet {
        name: format!("pilus_card_{}", kind.as_str()),
        size: size_u,
        base_color: base,
        normal: Some(normal),
        metallic_roughness: mr,
        emissive: None,
        alpha_cutoff: CARD_ALPHA_CUTOFF,
        hash: h.finish(),
        work: n as u64 * n as u64 * total_count as u64,
    }
}

// ---------------------------------------------------------------------------------------------
// The hair mass's own strand texture (`pilus::massa`, FORM_MEND 4, second ruling)
//
// A head of hair grown as one mass (crop, bob, long) is a closed sheet with an outer side and a
// lining. Its texture carries the streaks the whole length of the hair, so no card has to lie on
// the body of the mass. `u` runs round the head (0..1 once, the texture tiles across `u`, so a
// sheet that closes round on itself has no seam); `v` runs along the strand. The upper half of the
// image is the outer side, the lower half the lining (darker, more occluded); each half runs from
// the root to the sheet's edge. It is opaque everywhere (FORM_MEND 4, third ruling: the edges of
// the mass are its geometry, never its alpha), and its streaks are tone only, fine, uneven along
// their length and low in contrast: locks a few per cent apart, strands within them closer still.

/// The strand texture's edge in texels for the hair's mass.
pub const MASS_TEXTURE_SIZE: u32 = 512;
/// Locks round the texture's `u` (irregular widths: about 0.8 to 3 cm each round a head).
const MASS_LOCKS: u32 = 40;
/// Rows at the top and bottom of each half that repeat the half's first and last row, as a
/// fraction of the whole image, so filtering never carries the lining into the outer side.
const MASS_GUARD: f32 = 0.008;

/// A lock's tone over the hair's: the least, and how much more the greatest is.
const MASS_LOCK_TONE: (f32, f32) = (0.95, 0.08);
/// How much a lock's tone rises and falls along its length (a slow wave, its phase the lock's
/// own), so no streak runs the hair's whole length at one tone.
const MASS_LOCK_WAVE: f32 = 0.025;
/// A strand's tone over its lock's: the least, and how much more the greatest is.
const MASS_STRAND_TONE: (f32, f32) = (0.98, 0.04);
/// The fill between a lock's strands, over its lock's tone.
const MASS_FILL: f32 = 0.97;
/// A strand is a little darker at its sides than along its middle: its tone there, and how much
/// more along its middle.
const MASS_STRAND_ROUND: (f32, f32) = (0.97, 0.03);
/// What a mass texture's seed is mixed with for its outer side and for its lining.
const MASS_OUTER_SALT: u64 = 0x1234_5678_9ABC_DEF0;
const MASS_LINING_SALT: u64 = 0xA5A5_5A5A_0F0F_F0F0;

/// The locks round a mass texture's `u` for the (salted) seed `s`, in order: each as its start,
/// width (together they make 0..1), tone and the phase (0..1) of its tone's wave along its length.
fn mass_locks(s: u64) -> Vec<[f32; 4]> {
    let raw: Vec<f32> = (0..MASS_LOCKS)
        .map(|k| {
            let r = card_rand(s, 30_000 + k, 0);
            0.5 + 1.5 * r * r
        })
        .collect();
    let sum: f32 = raw.iter().sum();
    let mut start = 0.0;
    raw.iter()
        .enumerate()
        .map(|(k, w)| {
            let width = w / sum;
            let lock = [start, width, MASS_LOCK_TONE.0 + MASS_LOCK_TONE.1 * card_rand(s, 31_000 + k as u32, 0), card_rand(s, 32_000 + k as u32, 0)];
            start += width;
            lock
        })
        .collect()
}

/// The texture `v` of the local `v` along a mass sheet's strand (0 root, 1 the sheet's edge), on
/// the outer side or the lining.
pub fn mass_v(local: f32, lining: bool) -> f32 {
    let half = if lining { 0.5 } else { 0.0 };
    half + MASS_GUARD + local.clamp(0.0, 1.0) * (0.5 - 2.0 * MASS_GUARD)
}

/// The local `v` (0 root, 1 edge) of a mass texture `v`: the inverse of [`mass_v`], and whether it
/// is the lining's.
pub fn mass_local(v: f32) -> (f32, bool) {
    let lining = v >= 0.5;
    let vv = if lining { v - 0.5 } else { v };
    ((vv - MASS_GUARD) / (0.5 - 2.0 * MASS_GUARD), lining)
}

/// Bakes the hair mass's strand texture (see the section's text): for `size` (clamped as a card
/// texture's and rounded up to a power of two) `size / 2` strands (at least 16) across `u` in each
/// half, over [`MASS_LOCKS`] locks of their own per half. A strand's tone is its lock's
/// ([`MASS_LOCK_TONE`]: 0.95 to 1.03 of the hair's), rising and falling by [`MASS_LOCK_WAVE`]
/// (2.5 per cent) along its length, times its own ([`MASS_STRAND_TONE`]: 0.98 to 1.02), 0.97 to 1.00
/// across its width ([`MASS_STRAND_ROUND`]) and 0.98 to 1.00 across its lock; the fill between
/// strands is [`MASS_FILL`] (0.97) of its lock's tone. Albedo runs from `base_color` at the root to
/// `tip_color` at the edge (the mix from 0.15 of the length) with the human cards' gradient (0.90 at
/// the root to 1.12 at the edge: [`pilus_card_texture`]'s with a root darkening of 0.10), so the
/// mass and the cards share one mean tone; the lining's half is 0.74 of the outer side's tone and
/// its occlusion 0.82 of it. Every texel's alpha is one (the mass is opaque, FORM_MEND 4, third
/// ruling: its edges are its geometry): the set carries the cards' alpha cutoff, under which no texel
/// lies. Normal map: tangent-space, turning 0.12 across a lock and 0.12 across a strand; ORM: AO
/// 0.96 to 1.00 on a strand and 0.95 in the fill, roughness 0.28 to 0.46 on a strand and 0.42 in the
/// fill, never metallic. Deterministic: integer PCG hashes, IEEE basic operations, `sqrt` and
/// `dmath::sin`.
pub fn pilus_mass_texture(base_color: Rgba, tip_color: Rgba, size: u32, seed: u64) -> TextureSet {
    let size_u = size.clamp(CARD_MIN_SIZE, CARD_MAX_SIZE).next_power_of_two().min(CARD_MAX_SIZE);
    let n = size_u as usize;
    let half = n / 2;
    let count = ((n as f32 / 2.0) as u32).max(16);
    /// A lock: a band of `u` (irregular widths, about 1 to 3 cm round a head), its tone and the
    /// phase of its tone's wave along its length.
    struct Lock {
        start: f32,
        width: f32,
        tone: f32,
        phase: f32,
    }
    struct Strand {
        u: f32,
        half_w: f32,
        tone: f32,
        rough: f32,
        depth: f32,
        drift: f32,
        /// Where the strand lies across its lock: -1 at one side, 1 at the other.
        q: f32,
        /// Its lock.
        lock: usize,
    }
    let locks_of = |s: u64| -> Vec<Lock> {
        mass_locks(s).into_iter().map(|[start, width, tone, phase]| Lock { start, width, tone, phase }).collect()
    };
    // The lock at `u` (0..1) and where `u` lies across it (-1..1).
    let lock_at = |locks: &[Lock], u: f32| -> (usize, f32) {
        let u = u - crate::dmath::floor(u);
        let k = locks.iter().rposition(|l| l.start <= u).unwrap_or(0);
        let l = &locks[k];
        (k, (2.0 * (u - l.start) / l.width - 1.0).clamp(-1.0, 1.0))
    };
    let strands = |lining: bool, locks: &[Lock]| -> Vec<Strand> {
        let s = seed ^ if lining { MASS_LINING_SALT } else { MASS_OUTER_SALT };
        (0..count)
            .map(|i| {
                let r = |k: u32| card_rand(s, i, k);
                let u = (i as f32 + 0.5 + (r(0) - 0.5) * 0.6) / count as f32;
                let (k, q) = lock_at(locks, u);
                Strand {
                    u,
                    half_w: (0.55 + 0.40 * r(1)) / count as f32,
                    tone: MASS_STRAND_TONE.0 + MASS_STRAND_TONE.1 * r(2),
                    rough: 0.28 + 0.18 * r(4),
                    depth: r(5),
                    drift: (r(6) - 0.5) * 1.2 / count as f32,
                    q,
                    lock: k,
                }
            })
            .collect()
    };
    let outer_locks = locks_of(seed ^ MASS_OUTER_SALT);
    let lining_locks = locks_of(seed ^ MASS_LINING_SALT);
    let outer = strands(false, &outer_locks);
    let lining = strands(true, &lining_locks);
    // A lock is a little rounder in its middle than at its sides (soft, not a line).
    let lock_shade = |q: f32| 0.98 + 0.02 * (1.0 - q * q).max(0.0).sqrt();
    // A lock's tone at the local `v` `l`: its own, rising and falling slowly along its length.
    let lock_tone = |lk: &Lock, l: f32| lk.tone * (1.0 + MASS_LOCK_WAVE * crate::dmath::sin(std::f32::consts::TAU * (1.4 * l + lk.phase)));
    let px = 1.0 / n as f32;
    let to8 = |v: f32| (v.clamp(0.0, 1.0) * 255.0 + 0.5) as u8;
    let mut base = Vec::with_capacity(n * n * 4);
    let mut normal = Vec::with_capacity(n * n * 4);
    let mut mr = Vec::with_capacity(n * n * 4);
    for y in 0..n {
        let in_lining = y >= half;
        let set = if in_lining { &lining } else { &outer };
        let locks = if in_lining { &lining_locks } else { &outer_locks };
        let v_img = (y as f32 + 0.5) * px - if in_lining { 0.5 } else { 0.0 };
        // The guard rows repeat the half's first and last rows.
        let l = ((v_img - MASS_GUARD) / (0.5 - 2.0 * MASS_GUARD)).clamp(0.0, 1.0);
        let grad = 0.90 + 0.22 * smoothstep(0.0, 1.0, l);
        let mix = smoothstep(0.15, 1.0, l);
        let tint = [0, 1, 2].map(|k| base_color[k] + (tip_color[k] - base_color[k]) * mix);
        let (dark, occl) = if in_lining { (0.74, 0.82) } else { (1.0, 1.0) };
        for x in 0..n {
            let u = (x as f32 + 0.5) * px;
            let slot = (u * count as f32) as i64;
            let mut best: Option<(f32, usize, f32)> = None;
            for di in -3i64..=3 {
                let i = (slot + di).rem_euclid(i64::from(count)) as usize;
                let s = &set[i];
                // Distance across `u`, round the seam (the texture tiles across `u`).
                let c = s.u + s.drift * crate::dmath::sin(std::f32::consts::TAU * (1.3 * l + s.depth));
                let mut du = u - c;
                du -= crate::dmath::round(du);
                if du.abs() > s.half_w + px {
                    continue;
                }
                let cov = ((s.half_w - du.abs()) / px + 0.5).clamp(0.0, 1.0);
                let d = (du / s.half_w).clamp(-1.0, 1.0);
                let score = s.depth + 0.35 * (1.0 - d * d);
                if cov > 0.0 && best.is_none_or(|b| score > b.0) {
                    best = Some((score, i, d));
                }
            }
            // Strands within a lock are nearly one tone and the little fill between them is close
            // to it: the streaks are the locks, broad, of irregular widths and a few per cent
            // apart; the light turns a little across a lock (its normal), barely across a strand.
            let (col_k, nrm, ao, rough) = match best {
                Some((_, i, d)) => {
                    let s = &set[i];
                    let dome = (1.0 - d * d).max(0.0).sqrt();
                    let k = grad * lock_tone(&locks[s.lock], l) * s.tone * lock_shade(s.q) * (MASS_STRAND_ROUND.0 + MASS_STRAND_ROUND.1 * dome);
                    let nx = (0.12 * d + 0.12 * s.q + 0.03 * crate::dmath::sin(std::f32::consts::PI * 3.0 * d + 6.0 * s.depth)).clamp(-0.9, 0.9);
                    let z_ = (1.0 - nx * nx).max(0.0).sqrt();
                    (k, [nx, 0.0, z_], 0.96 + 0.04 * dome, s.rough)
                }
                None => {
                    let (k, q) = lock_at(locks, u);
                    let nx = 0.12 * q;
                    (grad * lock_tone(&locks[k], l) * lock_shade(q) * MASS_FILL, [nx, 0.0, (1.0 - nx * nx).sqrt()], 0.95, 0.42)
                }
            };
            base.extend_from_slice(&[to8(tint[0] * col_k * dark), to8(tint[1] * col_k * dark), to8(tint[2] * col_k * dark), 255]);
            normal.extend_from_slice(&[to8(nrm[0] * 0.5 + 0.5), to8(nrm[1] * 0.5 + 0.5), to8(nrm[2] * 0.5 + 0.5), 255]);
            mr.extend_from_slice(&[to8(ao * occl), to8(rough), 0, 255]);
        }
    }
    let mut h = StableHasher::with_seed(0x6d61_7373);
    h.write_str("pilus_mass");
    h.write_u32(size_u);
    h.write_bytes(&base);
    h.write_bytes(&normal);
    h.write_bytes(&mr);
    h.write_u32(CARD_ALPHA_CUTOFF.to_bits());
    TextureSet {
        name: "pilus_mass".to_owned(),
        size: size_u,
        base_color: base,
        normal: Some(normal),
        metallic_roughness: mr,
        emissive: None,
        alpha_cutoff: CARD_ALPHA_CUTOFF,
        hash: h.finish(),
        work: n as u64 * n as u64 * 7,
    }
}

// ---------------------------------------------------------------------------------------------
// Noise that tiles

#[inline]
fn hash2(seed: u64, x: i32, y: i32) -> u32 {
    crate::noise::hash3(seed, x, y, 0x7f31)
}

#[inline]
fn unit(h: u32) -> f32 {
    (h >> 8) as f32 * (1.0 / 16_777_216.0)
}

#[inline]
fn smooth(t: f32) -> f32 {
    t * t * (3.0 - 2.0 * t)
}

#[inline]
fn wrap(i: i32, p: i32) -> i32 {
    i.rem_euclid(p)
}

/// Value noise in 0..1 on a lattice of `period` cells across (u, v in 0..1).
fn value_tile(seed: u64, u: f32, v: f32, period: i32) -> f32 {
    let (x, y) = (u * period as f32, v * period as f32);
    let (fx, fy) = (crate::dmath::floor(x), crate::dmath::floor(y));
    let (ix, iy) = (fx as i32, fy as i32);
    let (tx, ty) = (smooth(x - fx), smooth(y - fy));
    let c = |dx: i32, dy: i32| unit(hash2(seed, wrap(ix + dx, period), wrap(iy + dy, period)));
    let a = c(0, 0) + (c(1, 0) - c(0, 0)) * tx;
    let b = c(0, 1) + (c(1, 1) - c(0, 1)) * tx;
    a + (b - a) * ty
}

/// Gradient (Perlin) noise in about -1..1, tiling.
fn perlin_tile(seed: u64, u: f32, v: f32, period: i32) -> f32 {
    let (x, y) = (u * period as f32, v * period as f32);
    let (fx, fy) = (crate::dmath::floor(x), crate::dmath::floor(y));
    let (ix, iy) = (fx as i32, fy as i32);
    let (rx, ry) = (x - fx, y - fy);
    // Eight gradient directions.
    const D: f32 = std::f32::consts::FRAC_1_SQRT_2;
    const G: [[f32; 2]; 8] = [[1.0, 0.0], [-1.0, 0.0], [0.0, 1.0], [0.0, -1.0], [D, D], [-D, D], [D, -D], [-D, -D]];
    let dot = |dx: i32, dy: i32| {
        let g = G[(hash2(seed, wrap(ix + dx, period), wrap(iy + dy, period)) & 7) as usize];
        g[0] * (rx - dx as f32) + g[1] * (ry - dy as f32)
    };
    let (tx, ty) = (smooth(rx), smooth(ry));
    let a = dot(0, 0) + (dot(1, 0) - dot(0, 0)) * tx;
    let b = dot(0, 1) + (dot(1, 1) - dot(0, 1)) * tx;
    (a + (b - a) * ty) * std::f32::consts::SQRT_2
}

/// Worley distances (F1, F2) in cell units, tiling.
fn worley_tile(seed: u64, u: f32, v: f32, period: i32) -> (f32, f32) {
    let (x, y) = (u * period as f32, v * period as f32);
    let (fx, fy) = (crate::dmath::floor(x), crate::dmath::floor(y));
    let (ix, iy) = (fx as i32, fy as i32);
    let (mut f1, mut f2) = (f32::MAX, f32::MAX);
    for dy in -1..=1 {
        for dx in -1..=1 {
            let (cx, cy) = (ix + dx, iy + dy);
            let h = hash2(seed, wrap(cx, period), wrap(cy, period));
            let px = cx as f32 + unit(h);
            let py = cy as f32 + unit(h.rotate_left(13).wrapping_mul(0x9e37_79b9));
            let d = ((px - x) * (px - x) + (py - y) * (py - y)).sqrt();
            if d < f1 {
                f2 = f1;
                f1 = d;
            } else if d < f2 {
                f2 = d;
            }
        }
    }
    (f1, f2)
}

fn noise_px(kind: NoiseKind, seed: u64, u: f32, v: f32, scale: u32, octaves: u32, gain: f32) -> f32 {
    let mut sum = 0.0;
    let mut amp = 1.0;
    let mut norm = 0.0;
    let single = matches!(kind, NoiseKind::Value | NoiseKind::Perlin);
    let oct = if single { 1 } else { octaves };
    for o in 0..oct {
        let period = (scale << o.min(16)) as i32;
        let s = seed.wrapping_add((o as u64).wrapping_mul(0x632b_e59b_d9b4_e019));
        let n = match kind {
            NoiseKind::Value => value_tile(s, u, v, period),
            NoiseKind::Perlin => perlin_tile(s, u, v, period) * 0.5 + 0.5,
            NoiseKind::Fbm => perlin_tile(s, u, v, period) * 0.5 + 0.5,
            NoiseKind::Ridged => 1.0 - perlin_tile(s, u, v, period).abs(),
            NoiseKind::Billow => perlin_tile(s, u, v, period).abs(),
            NoiseKind::Worley => worley_tile(s, u, v, period).0.min(1.0),
            NoiseKind::WorleyEdge => {
                let (a, b) = worley_tile(s, u, v, period);
                (b - a).min(1.0)
            }
        };
        sum += n * amp;
        norm += amp;
        amp *= gain;
    }
    (sum / norm).clamp(0.0, 1.0)
}

// ---------------------------------------------------------------------------------------------
// Baking

#[derive(Clone, Debug)]
enum Img {
    Gray(Vec<f32>),
    Color(Vec<Rgba>),
}

impl Img {
    fn bytes(&self) -> usize {
        match self {
            Img::Gray(v) => v.len() * 4,
            Img::Color(v) => v.len() * 16,
        }
    }
}

/// Runs `f(row) -> row values` over every row on up to `threads` threads; rows in order.
fn rows<T: Send + Clone + Default>(size: usize, threads: usize, f: &(dyn Fn(usize, &mut [T]) + Sync)) -> Vec<T> {
    let mut out = vec![T::default(); size * size];
    let threads = threads.clamp(1, 16).min(size);
    let per = size.div_ceil(threads);
    // Rows are split by index and written in place: the bits never depend on the thread count
    // or timing (tested at 1-16 threads).
    #[allow(clippy::disallowed_methods, reason = "rows split by index, each written in place: the result is the same at any thread count or timing")]
    std::thread::scope(|sc| {
        for (c, chunk) in out.chunks_mut(per * size).enumerate() {
            sc.spawn(move || {
                for (r, row) in chunk.chunks_mut(size).enumerate() {
                    f(c * per + r, row);
                }
            });
        }
    });
    out
}

struct Ctx<'a> {
    size: usize,
    imgs: &'a [Option<Img>],
}

impl Ctx<'_> {
    fn gray(&self, i: &Input, x: usize, y: usize) -> f32 {
        match i {
            Input::Value(v) => *v,
            Input::Color(c) => (c[0] + c[1] + c[2]) / 3.0,
            Input::Node(n) => match self.imgs[*n].as_ref().expect("alive") {
                Img::Gray(g) => g[y * self.size + x],
                Img::Color(c) => {
                    let c = c[y * self.size + x];
                    (c[0] + c[1] + c[2]) / 3.0
                }
            },
        }
    }
    fn color(&self, i: &Input, x: usize, y: usize) -> Rgba {
        match i {
            Input::Value(v) => [*v, *v, *v, 1.0],
            Input::Color(c) => *c,
            Input::Node(n) => match self.imgs[*n].as_ref().expect("alive") {
                Img::Gray(g) => {
                    let v = g[y * self.size + x];
                    [v, v, v, 1.0]
                }
                Img::Color(c) => c[y * self.size + x],
            },
        }
    }
    fn is_color(&self, i: &Input) -> bool {
        match i {
            Input::Color(_) => true,
            Input::Value(_) => false,
            Input::Node(n) => matches!(self.imgs[*n], Some(Img::Color(_))),
        }
    }
    /// Bilinear, wrapping, at (u, v) in 0..1.
    fn sample(&self, i: &Input, u: f32, v: f32) -> f32 {
        let s = self.size as f32;
        let (x, y) = (u * s - 0.5, v * s - 0.5);
        let (fx, fy) = (crate::dmath::floor(x), crate::dmath::floor(y));
        let (tx, ty) = (x - fx, y - fy);
        let n = self.size as i32;
        let at = |dx: i32, dy: i32| self.gray(i, wrap(fx as i32 + dx, n) as usize, wrap(fy as i32 + dy, n) as usize);
        let a = at(0, 0) + (at(1, 0) - at(0, 0)) * tx;
        let b = at(0, 1) + (at(1, 1) - at(0, 1)) * tx;
        a + (b - a) * ty
    }
    fn wrapped(&self, i: &Input, x: i32, y: i32) -> f32 {
        let n = self.size as i32;
        self.gray(i, wrap(x, n) as usize, wrap(y, n) as usize)
    }
}

fn blend1(a: f32, b: f32, mode: BlendMode) -> f32 {
    match mode {
        BlendMode::Mix => b,
        BlendMode::Multiply => a * b,
        BlendMode::Add => a + b,
        BlendMode::Subtract => a - b,
        BlendMode::Screen => 1.0 - (1.0 - a) * (1.0 - b),
        BlendMode::Overlay => {
            if a < 0.5 {
                2.0 * a * b
            } else {
                1.0 - 2.0 * (1.0 - a) * (1.0 - b)
            }
        }
        BlendMode::Max => a.max(b),
        BlendMode::Min => a.min(b),
        BlendMode::Difference => (a - b).abs(),
    }
}

fn curve(points: &[[f32; 2]], x: f32) -> f32 {
    if x <= points[0][0] {
        return points[0][1];
    }
    for w in points.windows(2) {
        if x <= w[1][0] {
            let t = (x - w[0][0]) / (w[1][0] - w[0][0]);
            return w[0][1] + (w[1][1] - w[0][1]) * t;
        }
    }
    points[points.len() - 1][1]
}

/// Bakes a graph on up to `threads` threads.
pub fn bake(g: &TexGraph, threads: usize) -> Result<TextureSet, RecipeError> {
    let cost = g.cost();
    if cost > MAX_WORK {
        return Err(err("size", ErrorCode::Limit, format!("the graph would take {cost} pixel operations; at most {MAX_WORK} (lower the size, octaves, blur or ao radius)")).with_numbers(cost as f64, MAX_WORK as f64));
    }
    let size = g.size as usize;
    // Last use of each node (outputs count as after every node).
    let mut last = vec![0usize; g.ops.len()];
    let uses = |i: &Input, at: usize, last: &mut Vec<usize>| {
        if let Input::Node(n) = i {
            last[*n] = last[*n].max(at);
        }
    };
    for (k, o) in g.ops.iter().enumerate() {
        match o {
            Op::Constant(i) | Op::Invert(i) => uses(i, k, &mut last),
            Op::Blend { a, b, mask, .. } => {
                uses(a, k, &mut last);
                uses(b, k, &mut last);
                if let Some(m) = mask {
                    uses(m, k, &mut last);
                }
            }
            Op::Curve { input, .. } | Op::Levels { input, .. } | Op::Blur { input, .. } | Op::Normal { input, .. } | Op::Ao { input, .. } | Op::Curvature { input, .. } | Op::GradientMap { input, .. } => {
                uses(input, k, &mut last)
            }
            Op::Warp { input, by, .. } => {
                uses(input, k, &mut last);
                uses(by, k, &mut last);
            }
            _ => {}
        }
    }
    let end = g.ops.len();
    let o = &g.outputs;
    for i in [Some(&o.base_color), o.normal.as_ref(), o.height.as_ref(), Some(&o.roughness), Some(&o.metallic), o.ao.as_ref(), o.emissive.as_ref(), o.opacity.as_ref()].into_iter().flatten() {
        uses(i, end, &mut last);
    }
    let mut imgs: Vec<Option<Img>> = vec![None; g.ops.len()];
    for (k, op) in g.ops.iter().enumerate() {
        let img = {
            let c = Ctx { size, imgs: &imgs };
            let uv = |x: usize, y: usize| ((x as f32 + 0.5) / size as f32, (y as f32 + 0.5) / size as f32);
            match op {
                Op::Noise { kind, scale, octaves, gain, seed } => Img::Gray(rows(size, threads, &|y, row: &mut [f32]| {
                    for (x, p) in row.iter_mut().enumerate() {
                        let (u, v) = uv(x, y);
                        *p = noise_px(*kind, *seed, u, v, *scale, *octaves, *gain);
                    }
                })),
                Op::Bricks { rows: nr, cols: nc, mortar, bevel, offset, jitter, seed } => Img::Gray(rows(size, threads, &|y, row: &mut [f32]| {
                    for (x, p) in row.iter_mut().enumerate() {
                        let (u, v) = uv(x, y);
                        let rv = v * *nr as f32;
                        let r = crate::dmath::floor(rv);
                        let shift = if (r as i32) % 2 == 1 { *offset } else { 0.0 };
                        let cu = u * *nc as f32 + shift;
                        let ci = crate::dmath::floor(cu);
                        let (fu, fv) = (cu - ci, rv - r);
                        // Distance to the brick's edge, in brick-height units.
                        let aspect = *nr as f32 / *nc as f32;
                        let du = fu.min(1.0 - fu) / aspect;
                        let d = du.min(fv.min(1.0 - fv));
                        let edge = ((d - mortar * 0.5) / bevel.max(1e-4)).clamp(0.0, 1.0);
                        let id = hash2(*seed, wrap(ci as i32, *nc as i32), wrap(r as i32, *nr as i32));
                        let lift = 1.0 - jitter * unit(id);
                        *p = if d < mortar * 0.5 { 0.0 } else { smooth(edge) * lift };
                    }
                })),
                Op::Gradient { axis } => Img::Gray(rows(size, threads, &|y, row: &mut [f32]| {
                    for (x, p) in row.iter_mut().enumerate() {
                        let (u, v) = uv(x, y);
                        *p = match axis {
                            0 => u,
                            1 => v,
                            _ => (1.0 - 2.0 * ((u - 0.5) * (u - 0.5) + (v - 0.5) * (v - 0.5)).sqrt()).clamp(0.0, 1.0),
                        };
                    }
                })),
                Op::Constant(i) => match i {
                    Input::Color(col) => Img::Color(vec![*col; size * size]),
                    _ => Img::Gray(vec![c.gray(i, 0, 0); size * size]),
                },
                Op::Blend { a, b, mode, amount, mask } => {
                    if c.is_color(a) || c.is_color(b) {
                        Img::Color(rows(size, threads, &|y, row: &mut [Rgba]| {
                            for (x, p) in row.iter_mut().enumerate() {
                                let (ca, cb) = (c.color(a, x, y), c.color(b, x, y));
                                let t = amount * mask.as_ref().map_or(1.0, |m| c.gray(m, x, y).clamp(0.0, 1.0));
                                let mut o = [0.0f32; 4];
                                for q in 0..4 {
                                    let r = blend1(ca[q], cb[q], *mode);
                                    o[q] = (ca[q] + (r - ca[q]) * t).clamp(0.0, 1.0);
                                }
                                *p = o;
                            }
                        }))
                    } else {
                        Img::Gray(rows(size, threads, &|y, row: &mut [f32]| {
                            for (x, p) in row.iter_mut().enumerate() {
                                let (ga, gb) = (c.gray(a, x, y), c.gray(b, x, y));
                                let t = amount * mask.as_ref().map_or(1.0, |m| c.gray(m, x, y).clamp(0.0, 1.0));
                                *p = (ga + (blend1(ga, gb, *mode) - ga) * t).clamp(0.0, 1.0);
                            }
                        }))
                    }
                }
                Op::Curve { input, points } => Img::Gray(rows(size, threads, &|y, row: &mut [f32]| {
                    for (x, p) in row.iter_mut().enumerate() {
                        *p = curve(points, c.gray(input, x, y)).clamp(0.0, 1.0);
                    }
                })),
                Op::Levels { input, in_range, out_range } => Img::Gray(rows(size, threads, &|y, row: &mut [f32]| {
                    let span = in_range[1] - in_range[0];
                    for (x, p) in row.iter_mut().enumerate() {
                        let t = if span.abs() < 1e-6 { if c.gray(input, x, y) >= in_range[0] { 1.0 } else { 0.0 } } else { ((c.gray(input, x, y) - in_range[0]) / span).clamp(0.0, 1.0) };
                        *p = out_range[0] + (out_range[1] - out_range[0]) * t;
                    }
                })),
                Op::Invert(i) => {
                    if c.is_color(i) {
                        Img::Color(rows(size, threads, &|y, row: &mut [Rgba]| {
                            for (x, p) in row.iter_mut().enumerate() {
                                let q = c.color(i, x, y);
                                *p = [1.0 - q[0], 1.0 - q[1], 1.0 - q[2], q[3]];
                            }
                        }))
                    } else {
                        Img::Gray(rows(size, threads, &|y, row: &mut [f32]| {
                            for (x, p) in row.iter_mut().enumerate() {
                                *p = 1.0 - c.gray(i, x, y);
                            }
                        }))
                    }
                }
                Op::Warp { input, by, amount } => Img::Gray(rows(size, threads, &|y, row: &mut [f32]| {
                    for (x, p) in row.iter_mut().enumerate() {
                        let (u, v) = uv(x, y);
                        let du = (c.gray(by, x, y) - 0.5) * amount;
                        let dv = (c.sample(by, u + 0.37, v + 0.61) - 0.5) * amount;
                        *p = c.sample(input, u + du, v + dv);
                    }
                })),
                Op::Blur { input, radius } => {
                    // Two box passes per axis: close to a Gaussian.
                    let r = *radius as i32;
                    let mut cur: Vec<f32> = (0..size * size).map(|i| c.gray(input, i % size, i / size)).collect();
                    for pass in 0..4 {
                        let horizontal = pass % 2 == 0;
                        let src = cur.clone();
                        cur = rows(size, threads, &|y, row: &mut [f32]| {
                            for (x, p) in row.iter_mut().enumerate() {
                                let mut s = 0.0;
                                for d in -r..=r {
                                    let (sx, sy) = if horizontal { (wrap(x as i32 + d, size as i32), y as i32) } else { (x as i32, wrap(y as i32 + d, size as i32)) };
                                    s += src[sy as usize * size + sx as usize];
                                }
                                *p = s / (2 * r + 1) as f32;
                            }
                        });
                    }
                    Img::Gray(cur)
                }
                Op::Normal { input, strength } => Img::Color(normal_rows(&c, input, *strength, size, threads)),
                Op::Ao { input, radius, strength } => Img::Gray(ao_rows(&c, input, *radius, *strength, size, threads)),
                Op::Curvature { input, strength } => Img::Gray(rows(size, threads, &|y, row: &mut [f32]| {
                    for (x, p) in row.iter_mut().enumerate() {
                        let (xi, yi) = (x as i32, y as i32);
                        let lap = c.wrapped(input, xi - 1, yi) + c.wrapped(input, xi + 1, yi) + c.wrapped(input, xi, yi - 1) + c.wrapped(input, xi, yi + 1) - 4.0 * c.gray(input, x, y);
                        *p = (0.5 - lap * strength).clamp(0.0, 1.0);
                    }
                })),
                Op::GradientMap { input, stops } => Img::Color(rows(size, threads, &|y, row: &mut [Rgba]| {
                    for (x, p) in row.iter_mut().enumerate() {
                        let t = c.gray(input, x, y).clamp(0.0, 1.0);
                        let mut col = stops[stops.len() - 1].1;
                        if t <= stops[0].0 {
                            col = stops[0].1;
                        } else {
                            for w in stops.windows(2) {
                                if t <= w[1].0 {
                                    let f = if w[1].0 > w[0].0 { (t - w[0].0) / (w[1].0 - w[0].0) } else { 1.0 };
                                    col = crate::shape::mix(w[0].1, w[1].1, f);
                                    break;
                                }
                            }
                        }
                        *p = col;
                    }
                })),
            }
        };
        imgs[k] = Some(img);
        if crate::work::cancelled() {
            return Err(err(&format!("nodes.{}", g.names[k]), ErrorCode::Limit, crate::work::CANCELLED));
        }
        // Free what nothing later reads (outputs read last).
        for j in 0..=k {
            if last[j] <= k && imgs[j].is_some() {
                imgs[j] = None;
            }
        }
        let live: usize = imgs.iter().flatten().map(Img::bytes).sum();
        if live > MAX_LIVE_BYTES {
            return Err(err(&format!("nodes.{}", g.names[k]), ErrorCode::Limit, format!("{live} bytes of images alive at once; at most {MAX_LIVE_BYTES} (lower the size)")).with_numbers(live as f64, MAX_LIVE_BYTES as f64));
        }
    }
    // Outputs.
    let c = Ctx { size, imgs: &imgs };
    let ao_img: Option<Vec<f32>> = match (&o.ao, o.ao_from_height, &o.height) {
        (Some(i), _, _) => Some((0..size * size).map(|p| c.gray(i, p % size, p / size)).collect()),
        (None, Some((r, s)), Some(h)) => Some(ao_rows(&c, h, r, s, size, threads)),
        _ => None,
    };
    let to8 = |v: f32| (v.clamp(0.0, 1.0) * 255.0 + 0.5) as u8;
    let mut base = Vec::with_capacity(size * size * 4);
    for p in 0..size * size {
        let (x, y) = (p % size, p / size);
        let col = c.color(&o.base_color, x, y);
        let a = ao_img.as_ref().map_or(1.0, |ao| ao[p]);
        let alpha = o.opacity.as_ref().map_or(255, |i| to8(c.gray(i, x, y)));
        base.extend_from_slice(&[to8(col[0] * a), to8(col[1] * a), to8(col[2] * a), alpha]);
    }
    let normal_src: Option<Vec<Rgba>> = match (&o.normal, &o.height) {
        (Some(i), _) if c.is_color(i) => Some((0..size * size).map(|p| c.color(i, p % size, p / size)).collect()),
        (Some(i), _) => Some(normal_rows(&c, i, o.normal_strength, size, threads)),
        (None, Some(h)) if o.normal_strength > 0.0 => Some(normal_rows(&c, h, o.normal_strength, size, threads)),
        _ => None,
    };
    let normal = normal_src.map(|n| n.iter().flat_map(|q| [to8(q[0]), to8(q[1]), to8(q[2]), 255]).collect::<Vec<u8>>());
    let mut mr = Vec::with_capacity(size * size * 4);
    for p in 0..size * size {
        let (x, y) = (p % size, p / size);
        mr.extend_from_slice(&[255, to8(c.gray(&o.roughness, x, y)), to8(c.gray(&o.metallic, x, y)), 255]);
    }
    let emissive = o.emissive.as_ref().map(|i| (0..size * size).flat_map(|p| {
        let q = c.color(i, p % size, p / size);
        [to8(q[0]), to8(q[1]), to8(q[2]), 255]
    }).collect::<Vec<u8>>());
    let mut h = StableHasher::with_seed(0x7465_7867);
    h.write_u32(g.size);
    h.write_bytes(&base);
    if let Some(n) = &normal {
        h.write_bytes(n);
    }
    h.write_bytes(&mr);
    if let Some(e) = &emissive {
        h.write_bytes(e);
    }
    let alpha_cutoff = if o.opacity.is_some() { o.alpha_cutoff } else { 0.0 };
    // (Opaque sets hash exactly as they did before cutouts existed.)
    if o.opacity.is_some() {
        h.write_u32(alpha_cutoff.to_bits());
    }
    Ok(TextureSet { name: g.name.clone(), size: g.size, base_color: base, normal, metallic_roughness: mr, emissive, alpha_cutoff, hash: h.finish(), work: cost })
}

/// A tangent-space normal map from a height (0..1 per texel × `strength`): x along +u, y towards
/// the image's top row (−v), encoded 0..1.
fn normal_rows(c: &Ctx, h: &Input, strength: f32, size: usize, threads: usize) -> Vec<Rgba> {
    rows(size, threads, &|y, row: &mut [Rgba]| {
        for (x, p) in row.iter_mut().enumerate() {
            let (xi, yi) = (x as i32, y as i32);
            let du = (c.wrapped(h, xi + 1, yi) - c.wrapped(h, xi - 1, yi)) * 0.5 * strength;
            let dv = (c.wrapped(h, xi, yi + 1) - c.wrapped(h, xi, yi - 1)) * 0.5 * strength;
            // n ∝ (-dh/du, +dh/dv, 1): +y is towards decreasing v.
            let (nx, ny, nz) = (-du, dv, 1.0f32);
            let l = (nx * nx + ny * ny + nz * nz).sqrt();
            *p = [nx / l * 0.5 + 0.5, ny / l * 0.5 + 0.5, nz / l * 0.5 + 0.5, 1.0];
        }
    })
}

/// Ambient occlusion from a height: in eight directions, the steepest rise within `radius`
/// texels (heights scaled so 1 = `radius` texels), averaged; 1 = open.
fn ao_rows(c: &Ctx, h: &Input, radius: u32, strength: f32, size: usize, threads: usize) -> Vec<f32> {
    const D: f32 = std::f32::consts::FRAC_1_SQRT_2;
    const DIRS: [[f32; 2]; 8] = [[1.0, 0.0], [D, D], [0.0, 1.0], [-D, D], [-1.0, 0.0], [-D, -D], [0.0, -1.0], [D, -D]];
    let r = radius.max(1);
    rows(size, threads, &|y, row: &mut [f32]| {
        for (x, p) in row.iter_mut().enumerate() {
            let h0 = c.gray(h, x, y);
            let mut occ = 0.0;
            for d in DIRS {
                let mut best = 0.0f32;
                for s in 1..=r {
                    let (sx, sy) = (x as f32 + d[0] * s as f32, y as f32 + d[1] * s as f32);
                    let hs = c.wrapped(h, crate::dmath::round(sx) as i32, crate::dmath::round(sy) as i32);
                    let rise = (hs - h0) * r as f32 / s as f32;
                    best = best.max(rise);
                }
                occ += best.min(1.0);
            }
            *p = (1.0 - strength * occ / 8.0).clamp(0.0, 1.0);
        }
    })
}

/// Graphs by name (a recipe's `textures` and the library's), for lookups.
pub type Library = BTreeMap<String, TexGraph>;

#[cfg(test)]
mod tests {
    use super::*;

    fn style() -> Style {
        Style::parse(r##"{ "palette": { "moss": "#4f6b3a", "stone": "#8c96a3", "dark": "#3d434d" }, "materials": { "carved_stone": { "color": "#8c96a3" } } }"##).unwrap()
    }

    const GRAPH: &str = r#"{ "texgraph": 1, "name": "mossy", "size": 64, "seed": 3,
      "nodes": {
        "bricks": { "op": "bricks", "rows": 4, "cols": 2, "mortar": 0.05, "bevel": 0.1, "jitter": 0.3 },
        "grain": { "op": "noise", "kind": "fbm", "scale": 4, "octaves": 4 },
        "height": { "op": "blend", "a": "bricks", "b": "grain", "mode": "multiply", "amount": 0.4 },
        "moss": { "op": "levels", "in": "grain", "in_range": [0.55, 0.7] },
        "stone": { "op": "gradient_map", "in": "height", "stops": [[0, "dark"], [1, "stone"]] },
        "albedo": { "op": "blend", "a": "stone", "b": { "color": "moss" }, "mask": "moss" },
        "rough": { "op": "levels", "in": "height", "out_range": [0.95, 0.7] },
        "soft": { "op": "blur", "in": "grain", "radius": 2 },
        "w": { "op": "warp", "in": "soft", "by": "grain", "amount": 0.1 },
        "edges": { "op": "curvature", "in": "height" },
        "cells": { "op": "noise", "kind": "worley_edge", "scale": 6 } },
      "outputs": { "base_color": "albedo", "height": "height", "normal_strength": 4, "roughness": "rough", "metallic": 0, "ao": { "radius": 4, "strength": 0.6 } } }"#;

    #[test]
    fn bakes_deterministically_on_any_thread_count() {
        let g = TexGraph::parse(GRAPH, &style()).unwrap();
        let a = bake(&g, 1).unwrap();
        let b = bake(&g, 4).unwrap();
        assert_eq!(a, b);
        assert_eq!(a.base_color.len(), 64 * 64 * 4);
        assert!(a.normal.is_some());
        // Not flat: the base colour and the normals vary.
        assert!(a.base_color.chunks(4).any(|p| p != &a.base_color[0..4]));
        assert!(a.normal.as_ref().unwrap().chunks(4).any(|p| p[0] != 128));
        assert_eq!(a.gpu_bytes(), 64 * 64 * 4 * 3 * 4 / 3);
        let (w, h, strip) = a.strip();
        assert_eq!((w, h, strip.len()), (256, 64, 256 * 64 * 4));
    }

    #[test]
    fn noise_tiles_seamlessly() {
        // The last column continues into the first: neighbours across the seam differ like
        // neighbours anywhere else.
        let n = 128;
        let px = |x: usize, y: usize| noise_px(NoiseKind::Fbm, 9, (x as f32 + 0.5) / n as f32, (y as f32 + 0.5) / n as f32, 4, 4, 0.5);
        let seam: f32 = (0..n).map(|y| (px(n - 1, y) - px(0, y)).abs()).sum::<f32>() / n as f32;
        let inner: f32 = (0..n).map(|y| (px(60, y) - px(61, y)).abs()).sum::<f32>() / n as f32;
        assert!(seam < inner * 3.0 + 0.01, "seam {seam} vs inner {inner}");
    }

    #[test]
    fn errors_have_paths() {
        let s = style();
        let bad = |t: &str| TexGraph::parse(t, &s).unwrap_err();
        let e = bad(r#"{ "nodes": { "a": { "op": "noise", "scale": 0 } }, "outputs": { "base_color": "a" } }"#);
        assert_eq!((e.path.as_str(), e.code), ("nodes.a.scale", ErrorCode::OutOfRange));
        let e = bad(r#"{ "nodes": { "a": { "op": "blend", "a": "b", "b": 1 } }, "outputs": { "base_color": "a" } }"#);
        assert_eq!(e.code, ErrorCode::UnknownName);
        let e = bad(r#"{ "size": 300, "nodes": {}, "outputs": { "base_color": 1 } }"#);
        assert_eq!(e.path, "size");
        let e = bad(r#"{ "nodes": { "a": { "op": "frobnicate" } }, "outputs": { "base_color": "a" } }"#);
        assert_eq!(e.code, ErrorCode::UnknownOp);
        let e = bad(r#"{ "nodes": { "c": { "op": "constant", "color": "nope" } }, "outputs": { "base_color": "c" } }"#);
        assert_eq!(e.code, ErrorCode::UnknownColor);
        // Too much work for the budget is refused before baking.
        let big = r#"{ "size": 1024, "nodes": { "a": { "op": "noise", "kind": "worley", "octaves": 10 }, "b": { "op": "ao", "in": "a", "radius": 32 }, "c": { "op": "ao", "in": "b", "radius": 32 }, "d": { "op": "ao", "in": "c", "radius": 32 }, "e": { "op": "ao", "in": "d", "radius": 32 }, "f": { "op": "ao", "in": "e", "radius": 32 }, "g": { "op": "ao", "in": "f", "radius": 32 }, "h": { "op": "ao", "in": "g", "radius": 32 } }, "outputs": { "base_color": "h" } }"#;
        let g = TexGraph::parse(big, &s).unwrap();
        assert_eq!(bake(&g, 2).unwrap_err().code, ErrorCode::Limit);
    }

    /// `outputs.opacity` goes into the base colour's alpha and makes the set alpha-tested at
    /// `alpha_cutoff` (0.5 by default); without it the alpha is solid and the set opaque.
    #[test]
    fn opacity_makes_a_cutout() {
        let s = style();
        let card = r#"{ "size": 16, "nodes": { "blade": { "op": "gradient", "axis": "u" } },
          "outputs": { "base_color": { "color": "moss" }, "opacity": "blade" } }"#;
        let set = bake(&TexGraph::parse(card, &s).unwrap(), 2).unwrap();
        assert_eq!(set.alpha_cutoff, 0.5);
        // Row 0: alpha rises with u from about 0 to about 255.
        let alpha: Vec<u8> = (0..16).map(|x| set.base_color[x * 4 + 3]).collect();
        assert!(alpha[0] < 16 && alpha[15] > 240 && alpha.windows(2).all(|w| w[0] <= w[1]), "{alpha:?}");
        let tuned = card.replace(r#""opacity": "blade""#, r#""opacity": "blade", "alpha_cutoff": 0.3"#);
        let set2 = bake(&TexGraph::parse(&tuned, &s).unwrap(), 2).unwrap();
        assert_eq!(set2.alpha_cutoff, 0.3);
        assert_ne!(set.hash, set2.hash, "the cutoff is part of the set's identity");
        // Opaque without opacity.
        let solid = bake(&TexGraph::parse(r#"{ "size": 16, "nodes": {}, "outputs": { "base_color": { "color": "moss" } } }"#, &s).unwrap(), 2).unwrap();
        assert_eq!(solid.alpha_cutoff, 0.0);
        assert!(solid.base_color.chunks(4).all(|p| p[3] == 255));
        // A cutoff needs an opacity, and stays in range.
        let e = TexGraph::parse(r#"{ "nodes": {}, "outputs": { "base_color": 1, "alpha_cutoff": 0.5 } }"#, &s).unwrap_err();
        assert_eq!((e.path.as_str(), e.code), ("outputs.alpha_cutoff", ErrorCode::MissingField));
        let e = TexGraph::parse(&card.replace(r#""opacity": "blade""#, r#""opacity": "blade", "alpha_cutoff": 1"#), &s).unwrap_err();
        assert_eq!((e.path.as_str(), e.code), ("outputs.alpha_cutoff", ErrorCode::OutOfRange));
    }

    #[test]
    fn all_six_organic_micro_detail_presets_bake_deterministically_within_budget() {
        let base = [0.76, 0.58, 0.48, 1.0];
        let mut hashes = BTreeMap::new();
        for preset in MicroDetailPreset::ALL {
            assert_eq!(MicroDetailPreset::parse(preset.as_str()), Some(preset));
            let mut params = MicroDetailParams::for_preset(preset, base);
            params.size = 64;
            params.seed = 17;
            let g64 = TexGraph::organic_preset(&params);
            assert!(g64.cost() <= MAX_WORK, "{} 64 cost {}", preset.as_str(), g64.cost());
            assert!(g64.gpu_bytes() <= MAX_MODEL_GPU_BYTES);

            // Check budgets at standard 256 and high-res 512 without needing to bake 512 in unit test.
            for sz in [256, 512] {
                let mut p_hi = params.clone();
                p_hi.size = sz;
                let g_hi = TexGraph::organic_preset(&p_hi);
                assert!(g_hi.cost() <= MAX_WORK, "{} {sz} cost {} > {MAX_WORK}", preset.as_str(), g_hi.cost());
                assert!(g_hi.gpu_bytes() <= MAX_MODEL_GPU_BYTES, "{} {sz} gpu_bytes {}", preset.as_str(), g_hi.gpu_bytes());
            }

            let t1 = bake(&g64, 1).unwrap();
            let t4 = bake(&g64, 4).unwrap();
            assert_eq!(t1, t4, "{} must be bit-identical across thread counts", preset.as_str());
            assert!(t1.normal.is_some(), "{} must generate a normal map", preset.as_str());
            // Verify non-flat albedo, normal, and roughness variation.
            assert!(t1.base_color.chunks(4).any(|p| p != &t1.base_color[0..4]), "{} flat albedo", preset.as_str());
            assert!(t1.normal.as_ref().unwrap().chunks(4).any(|p| p[0] != 128 || p[1] != 128), "{} flat normal", preset.as_str());
            assert!(t1.metallic_roughness.chunks(4).any(|p| p[1] != t1.metallic_roughness[1]), "{} flat roughness", preset.as_str());
            // Organic surfaces stay dielectric (metallic = 0).
            assert!(t1.metallic_roughness.chunks(4).all(|p| p[2] == 0), "{} non-zero metallic", preset.as_str());
            hashes.insert(preset, t1.hash);
        }
        // Every preset produces a distinct texture hash.
        let unique: std::collections::BTreeSet<u64> = hashes.values().copied().collect();
        assert_eq!(unique.len(), MicroDetailPreset::ALL.len());
    }

    const HAIR_BASE: Rgba = [0.36, 0.22, 0.13, 1.0];
    const HAIR_TIP: Rgba = [0.52, 0.36, 0.22, 1.0];

    /// Strand cards: deterministic, sized to a power of two in 64..=512, and distinct per kind
    /// and seed.
    #[test]
    fn strand_cards_bake_deterministically_and_clamp_their_size() {
        let mut hashes = std::collections::BTreeSet::new();
        for kind in CardKind::ALL {
            assert_eq!(CardKind::parse(kind.as_str()), Some(kind));
            let a = pilus_card_texture(kind, HAIR_BASE, HAIR_TIP, 64, 7);
            let b = pilus_card_texture(kind, HAIR_BASE, HAIR_TIP, 64, 7);
            assert_eq!(a, b, "{} must bake bit-identically", kind.as_str());
            assert_eq!(a.base_color.len(), 64 * 64 * 4);
            assert_eq!(a.alpha_cutoff, CARD_ALPHA_CUTOFF);
            assert!(hashes.insert(a.hash), "{} hash collides", kind.as_str());
            assert_ne!(a.hash, pilus_card_texture(kind, HAIR_BASE, HAIR_TIP, 64, 8).hash, "seed is part of the identity");
        }
        assert_eq!(CardKind::parse("mohawk"), None);
        for (asked, got) in [(8, 64), (100, 128), (256, 256), (300, 512), (4096, 512)] {
            assert_eq!(pilus_card_texture(CardKind::FurTuft, HAIR_BASE, HAIR_TIP, asked, 1).size, got, "size {asked}");
        }
    }

    /// Dense roots, wispy tips, clean side margins, and every channel in its documented range.
    #[test]
    fn strand_cards_are_dense_at_the_root_and_wispy_at_the_tip() {
        let cut = (CARD_ALPHA_CUTOFF * 255.0) as u8;
        for kind in CardKind::ALL {
            let set = pilus_card_texture(kind, HAIR_BASE, HAIR_TIP, 128, 3);
            let n = set.size as usize;
            let solid = |y0: usize, y1: usize| -> f32 {
                let mut k = 0usize;
                for y in y0..y1 {
                    for x in 0..n {
                        k += usize::from(set.base_color[(y * n + x) * 4 + 3] > cut);
                    }
                }
                k as f32 / ((y1 - y0) * n) as f32
            };
            let root = solid(0, n / 4);
            let tip = solid(n * 65 / 100, n);
            assert!(root > 0.75, "{}: root coverage {root}", kind.as_str());
            assert!(tip > 0.01 && tip < root * 0.75, "{}: tip coverage {tip} vs root {root}", kind.as_str());
            for y in 0..n {
                // The card's long edges (and so the slab's side walls) are cut.
                assert!(set.base_color[(y * n) * 4 + 3] <= cut && set.base_color[(y * n + n - 1) * 4 + 3] <= cut, "{} row {y}: edge not cut", kind.as_str());
            }
            let nrm = set.normal.as_ref().expect("card normal map");
            let lum = |y: usize| -> f32 { (0..n).map(|x| set.base_color[(y * n + x) * 4 + 1] as f32).sum::<f32>() / n as f32 };
            assert!(lum(n / 10) < lum(n * 85 / 100), "{}: roots must be darker than tips", kind.as_str());
            let (lo, hi) = ((0.28f32 * 255.0) as u8, (0.46f32 * 255.0 + 1.0) as u8);
            let mut bent = false;
            for p in 0..n * n {
                assert!(nrm[p * 4 + 2] >= 127, "{}: normal faces away", kind.as_str());
                bent |= nrm[p * 4].abs_diff(128) > 40;
                let (ao, g, b) = (set.metallic_roughness[p * 4], set.metallic_roughness[p * 4 + 1], set.metallic_roughness[p * 4 + 2]);
                assert!((lo..=hi).contains(&g), "{}: roughness {g}", kind.as_str());
                assert_eq!(b, 0, "{}: hair is dielectric", kind.as_str());
                assert!(ao > 0);
            }
            assert!(bent, "{}: fibres must bend the normal across u", kind.as_str());
            // The root is more occluded than the tip, where the card is drawn: the mean occlusion of
            // the texels above the cut in the first eighth of the card is below the same mean over
            // the rows from five to seven eighths.
            let drawn_ao = |y0: usize, y1: usize| -> Option<f32> {
                let (mut sum, mut k) = (0u32, 0u32);
                for y in y0..y1 {
                    for x in 0..n {
                        let p = y * n + x;
                        if set.base_color[p * 4 + 3] > cut {
                            sum += u32::from(set.metallic_roughness[p * 4]);
                            k += 1;
                        }
                    }
                }
                (k > 0).then(|| sum as f32 / k as f32)
            };
            let root_ao = drawn_ao(0, n / 8);
            let tip_ao = drawn_ao(n * 5 / 8, n * 7 / 8);
            let (Some(root_ao), Some(tip_ao)) = (root_ao, tip_ao) else {
                panic!("{}: root AO: no drawn texel in a band (root {root_ao:?}, tip {tip_ao:?})", kind.as_str());
            };
            assert!(root_ao < tip_ao, "{}: root AO {root_ao} not below tip AO {tip_ao} over drawn texels", kind.as_str());
        }
    }

    /// The mass texture's streaks are its locks: across one row of its body, the strands inside a
    /// lock are nearly one tone with the fill between them, the locks differ by more but only by a
    /// few per cent, and the locks' widths are irregular (no single period). Every texel of both
    /// halves is opaque: the mass's edges are its geometry (FORM_MEND 4, third ruling).
    #[test]
    fn the_mass_textures_streaks_are_locks_of_irregular_widths() {
        let (size, seed) = (512u32, 7u64);
        let grey = [0.5, 0.5, 0.5, 1.0];
        let set = pilus_mass_texture(grey, grey, size, seed);
        let n = set.size as usize;
        assert_eq!(n, size as usize);
        let clear = set.base_color.as_chunks::<4>().0.iter().filter(|px| px[3] != 255).count();
        assert_eq!(clear, 0, "{clear} texels of the mass texture are not opaque");
        // One row of the outer side's body, a quarter of the way from the root to the edge.
        let l = 0.25f32;
        let y = (mass_v(l, false) * n as f32) as usize;
        let locks = mass_locks(seed ^ MASS_OUTER_SALT);
        // Each lock's middle (within 0.3 of its half-width of its centre), on locks wide enough
        // that no strand of a neighbouring lock reaches it (16 texels: a strand's half-width,
        // drift and edge are at most about 4).
        let mut means = Vec::new();
        for &[start, width, tone, phase] in &locks {
            if width * (n as f32) < 16.0 {
                continue;
            }
            // The lock's tone in this row, with its wave along its length.
            let tone = tone * (1.0 + MASS_LOCK_WAVE * crate::dmath::sin(std::f32::consts::TAU * (1.4 * l + phase)));
            let vals: Vec<f32> = (0..n)
                .filter(|&x| {
                    let u = (x as f32 + 0.5) / n as f32;
                    (2.0 * (u - start) / width - 1.0).abs() <= 0.3
                })
                .map(|x| f32::from(set.base_color[(y * n + x) * 4]))
                .collect();
            assert!(vals.len() >= 4, "a lock of {width} has {} texels in its middle", vals.len());
            let (lo, hi) = vals.iter().fold((f32::INFINITY, 0.0f32), |(a, b), &v| (a.min(v), b.max(v)));
            // Within a lock a texel is a strand (its lock's tone times MASS_STRAND_TONE, times
            // MASS_STRAND_ROUND across it) or the fill, which lies among the strands' tones (a
            // darker fill is the pinstripes): the brightest over the darkest is at most the
            // greatest strand over the least; the lock's own shade varies by at most 0.1 per cent
            // over its middle, and rounding to 8 bits by one level each.
            let strand_hi = MASS_STRAND_TONE.0 + MASS_STRAND_TONE.1;
            let least = MASS_STRAND_TONE.0 * MASS_STRAND_ROUND.0;
            let bound = strand_hi / least * 1.0023 * (hi + 1.0) / hi * lo / (lo - 1.0).max(1.0);
            assert!(
                hi / lo <= bound,
                "the strands and fill of a lock (tone {tone}) differ by {:.4}, past MASS_STRAND_TONE {MASS_STRAND_TONE:?} with MASS_STRAND_ROUND {MASS_STRAND_ROUND:?} and MASS_FILL {MASS_FILL} ({bound:.4})",
                hi / lo
            );
            means.push((vals.iter().sum::<f32>() / vals.len() as f32, tone));
        }
        assert!(means.len() >= 8, "only {} locks wide enough to read", means.len());
        // The locks differ by more than strands within one lock can (MASS_STRAND_TONE's greatest
        // over its least), and by no more than MASS_LOCK_TONE's range and its wave with the
        // strands' on top: low in contrast.
        let (lo, hi) = means.iter().fold((f32::INFINITY, 0.0f32), |(a, b), &(m, _)| (a.min(m), b.max(m)));
        let strands = (MASS_STRAND_TONE.0 + MASS_STRAND_TONE.1) / MASS_STRAND_TONE.0;
        assert!(hi / lo > strands, "the locks' tones differ by {:.4}, no more than MASS_STRAND_TONE {MASS_STRAND_TONE:?} lets strands in one lock differ ({strands:.4})", hi / lo);
        let locks_range = (MASS_LOCK_TONE.0 + MASS_LOCK_TONE.1) / MASS_LOCK_TONE.0 * (1.0 + MASS_LOCK_WAVE) / (1.0 - MASS_LOCK_WAVE);
        let least = MASS_STRAND_TONE.0 * MASS_STRAND_ROUND.0;
        assert!(
            hi / lo <= locks_range * (MASS_STRAND_TONE.0 + MASS_STRAND_TONE.1) / least,
            "the locks' tones differ by {:.4}, past MASS_LOCK_TONE {MASS_LOCK_TONE:?} with MASS_LOCK_WAVE {MASS_LOCK_WAVE}",
            hi / lo
        );
        assert!(hi / lo <= 1.20, "the locks' tones differ by {:.4}: stripes, not tone", hi / lo);
        // And the texels follow the locks' own tones: the brighter lock is the brighter streak.
        for a in &means {
            for b in &means {
                if a.1 > b.1 * strands * strands {
                    assert!(a.0 > b.0, "a lock of tone {} reads darker ({}) than one of tone {} ({})", a.1, a.0, b.1, b.0);
                }
            }
        }
        // No single period: the least and greatest lock widths differ by at least a factor of two
        // (MASS_LOCKS of them, 0.5 + 1.5 r² each before they are made to fill 0..1).
        let (wl, wh) = locks.iter().fold((f32::INFINITY, 0.0f32), |(a, b), l| (a.min(l[1]), b.max(l[1])));
        assert_eq!(locks.len(), MASS_LOCKS as usize);
        assert!(wh >= 2.0 * wl, "the {MASS_LOCKS} locks' widths run from {wl} to {wh}: one repeated width");
        let sum: f32 = locks.iter().map(|l| l[1]).sum();
        assert!((sum - 1.0).abs() < 1e-4, "the locks' widths add to {sum}, not once round the head");
    }
}
