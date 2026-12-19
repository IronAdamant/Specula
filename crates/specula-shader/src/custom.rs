//! High-level custom project shader expander (`#[shader(surface)]` and `#[shader(post)]`).
//!
//! Expands safe user-authored surface or post-process functions into full engine-compatible
//! fragment stages while preserving `Frame`/`Draws`/`shadow_map`/`textures` bindings, push
//! constant ABI, specialization constants, and Intel RaptorLake safety (`v_tint` omitted).

use crate::ast::*;
use crate::diag::{Diagnostic, ErrorCode, ShaderError, Span};
use crate::lex::lex;
use crate::parse::parse;
use std::collections::BTreeSet;

const SURFACE_HARNESS: &str = r#"
struct SurfaceInput {
    world_pos: vec3,
    world_normal: vec3,
    local_pos: vec3,
    uv: vec2,
    color: vec4,
    color2: vec4,
    params: vec4,
    time: f32,
    camera_pos: vec3,
}

struct SurfaceOutput {
    albedo: vec3,
    emissive: vec3,
    roughness: f32,
    metallic: f32,
    specular: f32,
    opacity: f32,
    alpha_discard: bool,
}

struct PointLight {
    pos_range: vec4,
    color: vec4,
}

#[buffer(readonly, align = 16)]
struct GiData {
    words: [uvec4],
}

#[buffer(readonly, align = 16)]
struct GiDraws {
    d: [uvec4],
}

#[buffer(readonly, align = 16)]
struct Frame {
    view_proj: mat4,
    camera_time: vec4,
    sun_dir: vec4,
    sun_color: vec4,
    ambient: vec4,
    sky: vec4,
    viewport: vec4,
    lights: [PointLight; 16],
    inv_view_proj: mat4,
    shadow_mats: [mat4; 4],
    shadow_params: vec4,
    shadow_texel: vec4,
    shadow_axis: vec4,
    shadow_fade: vec4,
    fog_color: vec4,
    fog_params: vec4,
    sky_zenith: vec4,
    sky_horizon: vec4,
    sky_ground: vec4,
    sky_params: vec4,
    wind: vec4,
    foliage: vec4,
    gi_params: vec4,
    gi_data: GiData,
    gi_draws: GiDraws,
}

struct Draw {
    model: mat4,
    color: vec4,
    color2: vec4,
    params: vec4,
    ext: uvec4,
}

#[buffer(readonly, align = 16)]
struct Draws {
    items: [Draw],
}

#[buffer(readonly, align = 16)]
struct Bones {
    m: [mat4],
}

#[spec(0)] const FEATURES: u32 = 0u;
const SHADOWS: bool = (FEATURES & 1u) != 0u;
const FOG: bool = (FEATURES & 2u) != 0u;
const HDR: bool = (FEATURES & 4u) != 0u;
const OPAQUE: bool = (FEATURES & 8u) != 0u;
const BLENDED: bool = (FEATURES & 16u) != 0u;
const SSAO: bool = (FEATURES & 32u) != 0u;
const GI: bool = (FEATURES & 512u) != 0u;
const GI_PIXEL: bool = (FEATURES & 1024u) != 0u;

#[binding(0, 0)] uniform shadow_map: sampler2d_array_shadow;
#[binding(0, 1)] uniform textures: [sampler2d];

#[push]
struct Push {
    frame: Frame,
    draws: Draws,
    material: u32,
    pass: u32,
    bones: Bones,
}

#[in(0)] v_world: vec3;
#[in(1)] v_normal: vec3;
#[in(2)] v_local: vec3;
#[in(3)] #[flat] v_draw: u32;
#[cfg(TEXTURED)] #[in(5)] v_uv: vec2;
#[cfg(TEXTURED)] #[in(6)] v_tangent: vec4;
#[out(0)] out_color: vec4;

const CUSTOM_PI: f32 = 3.14159265;
const CUSTOM_POISSON: [vec2; 4] = [
    vec2(-0.840, -0.074),
    vec2(0.962, -0.195),
    vec2(0.519, 0.767),
    vec2(0.185, -0.893),
];

fn custom_pcg(v: u32) -> u32 {
    let state: u32 = v * 747796405u + 2891336453u;
    let word: u32 = ((state >> ((state >> 28u) + 4u)) ^ state) * 277803737u;
    return (word >> 22u) ^ word;
}

fn custom_hash_u(a: u32, b: u32) -> f32 {
    return f32(custom_pcg(a + custom_pcg(b)) >> 8u) / 16777216.0;
}

fn custom_aces(x: vec3) -> vec3 {
    return clamp((x * (2.51 * x + 0.03)) / (x * (2.43 * x + 0.59) + 0.14), 0.0, 1.0);
}

fn custom_display(c: vec3) -> vec3 {
    let mut col: vec3 = c * pc.frame.ambient.w;
    if HDR {
        return clamp(col, vec3(0.0), vec3(60000.0));
    }
    if pc.frame.sky.w > 0.5 {
        col = custom_aces(col);
        let fc: vec4 = frag_coord();
        let n: f32 = custom_hash_u(u32(fc.x), u32(fc.y)) - 0.5;
        col += n * 2.2 * pow(max(col, vec3(0.0001)), vec3(0.545)) / 255.0;
    }
    return max(col, vec3(0.0));
}

fn custom_fog_transmittance(f: Frame, dir: vec3, dist: f32) -> f32 {
    let start: f32 = f.fog_params.z;
    if dist <= start {
        return 1.0;
    }
    let o: vec3 = f.camera_time.xyz + dir * start;
    let k: f32 = f.fog_color.w * exp(clamp(-f.fog_params.x * (o.y - f.fog_params.y), -80.0, 80.0));
    let len: f32 = dist - start;
    let x: f32 = f.fog_params.x * dir.y * len;
    let optical: f32 = if abs(x) > 0.0001 {
        k * len * (1.0 - exp(clamp(-x, -80.0, 80.0))) / x
    } else {
        k * len
    };
    return exp(-optical);
}

fn custom_fog_radiance(f: Frame, dir: vec3) -> vec3 {
    let mut s: f32 = max(dot(dir, f.sun_dir.xyz), 0.0);
    s *= s;
    s *= s;
    s *= s;
    return f.fog_color.rgb + f.sun_color.rgb * (f.fog_params.w * s);
}

fn custom_ggx(n: vec3, v: vec3, l: vec3, rough: f32) -> f32 {
    let h: vec3 = normalize(v + l);
    let a: f32 = max(rough * rough, 0.002);
    let a2: f32 = a * a;
    let ndh: f32 = max(dot(n, h), 0.0);
    let ndv: f32 = max(dot(n, v), 0.0001);
    let ndl: f32 = max(dot(n, l), 0.0001);
    let den: f32 = ndh * ndh * (a2 - 1.0) + 1.0;
    let k: f32 = a * 0.5;
    return a2 / (CUSTOM_PI * den * den) * 0.25 / ((ndv * (1.0 - k) + k) * (ndl * (1.0 - k) + k));
}

fn custom_sun_shadow(p: vec3, n: vec3) -> f32 {
    let depth: f32 = dot(pc.frame.shadow_axis.xyz, p) + pc.frame.shadow_axis.w;
    let fade: f32 = smoothstep(pc.frame.shadow_fade.x, pc.frame.shadow_fade.y, depth);
    if fade >= 1.0 {
        return 1.0;
    }
    let size: f32 = f32(texture_size(shadow_map, 0).x);
    let count: i32 = i32(pc.frame.shadow_params.x);
    for k in 0..count {
        let texel: f32 = pc.frame.shadow_texel[k];
        let radius: f32 = max(pc.frame.shadow_params.y * pc.frame.shadow_texel.x / texel, 1.0);
        let s: vec4 = pc.frame.shadow_mats[k] * vec4(p + n * (texel * pc.frame.shadow_params.z), 1.0);
        let uv: vec2 = s.xy * 0.5 + 0.5;
        let margin: f32 = (radius + 1.5) / size;
        if all(greater_than(uv, vec2(margin))) && all(less_than(uv, vec2(1.0 - margin))) && s.z <= 1.0 {
            let mut lit: f32 = 0.0;
            for i in 0..4 {
                lit += sample_shadow(shadow_map, vec4(uv + CUSTOM_POISSON[i] * (radius / size), f32(k), s.z));
            }
            return mix(lit * 0.25, 1.0, fade);
        }
    }
    return 1.0;
}

fn custom_gi_ambient(rec: u32, n: vec3) -> vec3 {
    if GI && pc.frame.gi_params.w > 0.5 {
        let d: GiDraws = pc.frame.gi_draws;
        let m: uvec4 = d.d[rec * 3u + 2u];
        if m.w == 1u {
            let h: uvec4 = d.d[rec * 3u];
            let h1: uvec4 = d.d[rec * 3u + 1u];
            let a0: vec2 = unpack_half2x16(h.x);
            let a1: vec2 = unpack_half2x16(h.y);
            let a2: vec2 = unpack_half2x16(h.z);
            let a3: vec2 = unpack_half2x16(h.w);
            let a4: vec2 = unpack_half2x16(h1.x);
            let a5: vec2 = unpack_half2x16(h1.y);
            let a6: vec2 = unpack_half2x16(h1.z);
            let a7: vec2 = unpack_half2x16(h1.w);
            let a8: vec2 = unpack_half2x16(m.x);
            let n2: vec3 = n * n;
            let x: vec3 = if n.x >= 0.0 { vec3(a0, a1.x) } else { vec3(a1.y, a2) };
            let y: vec3 = if n.y >= 0.0 { vec3(a3, a4.x) } else { vec3(a4.y, a5) };
            let z: vec3 = if n.z >= 0.0 { vec3(a6, a7.x) } else { vec3(a7.y, a8) };
            return x * n2.x + y * n2.y + z * n2.z;
        }
    }
    return pc.frame.ambient.rgb;
}

#[stage(fragment)]
fn main() {
    let draw: Draw = pc.draws.items[v_draw];
    let mut n: vec3 = normalize(v_normal);
    let v: vec3 = normalize(pc.frame.camera_time.xyz - v_world);
    #[cfg(TEXTURED)]
    let uv: vec2 = v_uv;
    #[cfg(not(TEXTURED))]
    let uv: vec2 = vec2(0.0);

    let ctx: SurfaceInput = SurfaceInput {
        world_pos: v_world,
        world_normal: n,
        local_pos: v_local,
        uv: uv,
        color: draw.color,
        color2: draw.color2,
        params: draw.params,
        time: pc.frame.camera_time.w,
        camera_pos: pc.frame.camera_time.xyz,
    };
    let s: SurfaceOutput = surface(ctx);
    if s.alpha_discard && s.opacity <= 0.0 {
        discard;
    }
    if dot(n, v) < 0.0 {
        n = -n;
    }

    let rough: f32 = clamp(s.roughness, 0.02, 1.0);
    let metallic: f32 = clamp(s.metallic, 0.0, 1.0);
    let amb: vec3 = custom_gi_ambient(v_draw, n);
    let mut diffuse: vec3 = amb;
    let mut specular: vec3 = vec3(0.0);

    let sun_l: vec3 = pc.frame.sun_dir.xyz;
    let mut ndl: f32 = max(dot(n, sun_l), 0.0);
    if SHADOWS && ndl > 0.0 {
        ndl *= custom_sun_shadow(v_world, n);
    }
    diffuse += pc.frame.sun_color.rgb * ndl;
    specular += pc.frame.sun_color.rgb * ndl * custom_ggx(n, v, sun_l, rough);

    let light_count: i32 = i32(pc.frame.viewport.z);
    for i in 0..light_count {
        let to_light: vec3 = pc.frame.lights[i].pos_range.xyz - v_world;
        let d2: f32 = dot(to_light, to_light);
        let range: f32 = pc.frame.lights[i].pos_range.w;
        if d2 >= range * range {
            continue;
        }
        let d: f32 = sqrt(d2);
        let x: f32 = d / range;
        let win: f32 = clamp(1.0 - x * x * x * x, 0.0, 1.0);
        let rad: vec3 = pc.frame.lights[i].color.rgb * win * win / (d2 + 0.0025);
        let ld: vec3 = to_light / max(d, 0.00001);
        let nl: f32 = max(dot(n, ld), 0.0);
        diffuse += rad * nl;
        specular += rad * nl * custom_ggx(n, v, ld, rough);
    }

    let mut c: vec3 = s.albedo * (1.0 - metallic) * diffuse;
    let mut ambient_part: vec3 = if SSAO { s.albedo * (1.0 - metallic) * amb } else { vec3(0.0) };
    if s.specular > 0.0 {
        let f0: vec3 = mix(vec3(0.04), s.albedo, metallic);
        let m: f32 = 1.0 - max(dot(n, v), 0.0);
        let m2: f32 = m * m;
        let fresnel: vec3 = f0 + (1.0 - f0) * (m2 * m2 * m);
        c += s.specular * fresnel * (specular + amb * (1.0 - 0.7 * rough));
        if SSAO {
            ambient_part += s.specular * fresnel * amb * (1.0 - 0.7 * rough);
        }
    }
    c += s.emissive;

    let alpha: f32 = if BLENDED { clamp(s.opacity, 0.0, 1.0) } else { 1.0 };
    if FOG {
        let d: vec3 = v_world - pc.frame.camera_time.xyz;
        let dist: f32 = length(d);
        let dir: vec3 = d / max(dist, 0.000001);
        let t: f32 = custom_fog_transmittance(pc.frame, dir, dist);
        ambient_part *= t;
        c = c * t + custom_fog_radiance(pc.frame, dir) * ((1.0 - t) * alpha);
    }

    if !BLENDED && SSAO && HDR {
        let luma_w: vec3 = vec3(0.2126, 0.7152, 0.0722);
        out_color = vec4(custom_display(c), clamp(dot(ambient_part, luma_w) * pc.frame.ambient.w, 0.0, 60000.0));
    } else {
        out_color = vec4(custom_display(c), alpha);
    }
}
"#;

const POST_HARNESS: &str = r#"
struct PostInput {
    uv: vec2,
    frag_coord: vec4,
    texel: vec2,
    time: f32,
    params: vec4,
    src_slot: u32,
    src2_slot: u32,
    mode: u32,
}

struct PointLight {
    pos_range: vec4,
    color: vec4,
}

#[buffer(readonly, align = 16)]
struct GiData {
    words: [uvec4],
}

#[buffer(readonly, align = 16)]
struct GiDraws {
    d: [uvec4],
}

#[buffer(readonly, align = 16)]
struct Frame {
    view_proj: mat4,
    camera_time: vec4,
    sun_dir: vec4,
    sun_color: vec4,
    ambient: vec4,
    sky: vec4,
    viewport: vec4,
    lights: [PointLight; 16],
    inv_view_proj: mat4,
    shadow_mats: [mat4; 4],
    shadow_params: vec4,
    shadow_texel: vec4,
    shadow_axis: vec4,
    shadow_fade: vec4,
    fog_color: vec4,
    fog_params: vec4,
    sky_zenith: vec4,
    sky_horizon: vec4,
    sky_ground: vec4,
    sky_params: vec4,
    wind: vec4,
    foliage: vec4,
    gi_params: vec4,
    gi_data: GiData,
    gi_draws: GiDraws,
}

#[binding(0, 1)] uniform textures: [sampler2d];

#[push]
struct Push {
    frame: Frame,
    src: u32,
    src2: u32,
    texel: vec2,
    mode: u32,
    pad: u32,
    params: vec4,
}

#[in(0)] v_uv: vec2;
#[out(0)] out_color: vec4;

fn sample_scene(uv: vec2) -> vec4 {
    return sample_lod(textures[nonuniform(pc.src)], uv, 0.0);
}

fn sample_aux(uv: vec2) -> vec4 {
    if pc.src2 == 0xffffffffu {
        return vec4(0.0);
    }
    return sample_lod(textures[nonuniform(pc.src2)], uv, 0.0);
}

#[stage(fragment)]
fn main() {
    let ctx: PostInput = PostInput {
        uv: v_uv,
        frag_coord: frag_coord(),
        texel: pc.texel,
        time: pc.frame.camera_time.w,
        params: pc.params,
        src_slot: pc.src,
        src2_slot: pc.src2,
        mode: pc.mode,
    };
    out_color = post(ctx);
}
"#;

/// Detects whether a parsed module declares a `#[shader(surface)]` or `#[shader(post)]` entry point.
pub fn detect_custom_shader(ast: &Module) -> Result<Option<CustomShaderKind>, ShaderError> {
    let mut found: Option<(CustomShaderKind, Span)> = None;
    let mut has_stage = false;
    for item in &ast.items {
        if let ItemKind::Fn(f) = &item.kind {
            if f.stage.is_some() {
                has_stage = true;
            }
            if let Some(ck) = f.custom {
                if !item.cfgs.is_empty() {
                    return Err(ShaderError::single(Diagnostic::new(
                        ErrorCode::CustomShader,
                        item.span.clone(),
                        "`#[cfg(...)]` is not allowed on a `#[shader(...)]` entry point",
                    )));
                }
                if f.params.iter().any(|p| !p.cfgs.is_empty()) {
                    return Err(ShaderError::single(Diagnostic::new(
                        ErrorCode::CustomShader,
                        f.span.clone(),
                        "`#[cfg(...)]` is not allowed on parameters of a `#[shader(...)]` entry point",
                    )));
                }
                if found.is_some() {
                    return Err(ShaderError::single(Diagnostic::new(
                        ErrorCode::CustomShader,
                        f.span.clone(),
                        "multiple `#[shader(...)]` entry points in one module",
                    )));
                }
                found = Some((ck, f.span.clone()));
            }
        }
    }
    if let Some((ck, span)) = found {
        if has_stage {
            return Err(ShaderError::single(Diagnostic::new(
                ErrorCode::CustomShader,
                span,
                "cannot mix `#[shader(...)]` and `#[stage(...)]` in the same file",
            )));
        }
        return Ok(Some(ck));
    }
    Ok(None)
}

/// Expands `#[shader(surface)]` or `#[shader(post)]` modules into full engine fragment stages.
/// Non-custom modules are returned unchanged.
pub fn expand_custom_shader(mut ast: Module) -> Result<Module, ShaderError> {
    let Some(kind) = detect_custom_shader(&ast)? else {
        return Ok(ast);
    };

    let harness_src = match kind {
        CustomShaderKind::Surface => SURFACE_HARNESS,
        CustomShaderKind::Post => POST_HARNESS,
    };
    let tokens = lex(&ast.file, harness_src)?;
    let harness = parse(&ast.file, &tokens)?;

    let mut reserved_types = BTreeSet::new();
    let mut reserved_vals = BTreeSet::new();
    for item in &harness.items {
        match &item.kind {
            ItemKind::Struct(s) => { reserved_types.insert(s.name.as_str()); }
            ItemKind::Buffer(b) => { reserved_types.insert(b.name.as_str()); }
            ItemKind::Push(p) => { reserved_types.insert(p.name.as_str()); }
            ItemKind::Binding(b) => { reserved_vals.insert(b.name.as_str()); }
            ItemKind::Io(io) => { reserved_vals.insert(io.name.as_str()); }
            ItemKind::Const(c) => { reserved_vals.insert(c.name.as_str()); }
            _ => {}
        }
    }

    for item in &mut ast.items {
        match &mut item.kind {
            ItemKind::Io(_) | ItemKind::Push(_) | ItemKind::Binding(_) => {
                return Err(ShaderError::single(Diagnostic::new(
                    ErrorCode::CustomShader,
                    item.span.clone(),
                    "custom shaders cannot declare `#[in]`, `#[out]`, `#[push]`, or `#[binding]` items; use the provided `SurfaceInput`/`PostInput` ABI",
                )));
            }
            ItemKind::Struct(s) if reserved_types.contains(s.name.as_str()) => {
                return Err(ShaderError::single(Diagnostic::new(
                    ErrorCode::CustomShader,
                    s.span.clone(),
                    format!("custom shader cannot redeclare harness type `{}`", s.name),
                )));
            }
            ItemKind::Buffer(b) if reserved_types.contains(b.name.as_str()) => {
                return Err(ShaderError::single(Diagnostic::new(
                    ErrorCode::CustomShader,
                    b.span.clone(),
                    format!("custom shader cannot redeclare harness buffer `{}`", b.name),
                )));
            }
            ItemKind::Const(c) if reserved_vals.contains(c.name.as_str()) => {
                return Err(ShaderError::single(Diagnostic::new(
                    ErrorCode::CustomShader,
                    c.span.clone(),
                    format!("custom shader cannot redeclare harness constant `{}`", c.name),
                )));
            }
            ItemKind::Fn(f) => {
                if f.name == "main" {
                    return Err(ShaderError::single(Diagnostic::new(
                        ErrorCode::CustomShader,
                        f.span.clone(),
                        "custom shader cannot define `fn main()`; define `fn surface(...)` or `fn post(...)`",
                    )));
                }
                if let Some(ck) = f.custom {
                    validate_custom_signature(ck, f)?;
                    f.custom = None;
                }
            }
            _ => {}
        }
    }

    // Keep user items before harness `main()`? Actually `check_module` is order-independent,
    // except `use` / `feature` should appear at top for `resolve_module`! Put `Feature`/`Use`
    // first, then harness items, then remaining user items.
    let mut out_items = Vec::with_capacity(harness.items.len() + ast.items.len());
    let mut user_rest = Vec::new();
    for item in ast.items {
        if matches!(item.kind, ItemKind::Feature(_) | ItemKind::Use(_)) {
            out_items.push(item);
        } else {
            user_rest.push(item);
        }
    }
    out_items.extend(harness.items);
    out_items.extend(user_rest);
    Ok(Module { file: ast.file, items: out_items })
}

fn validate_custom_signature(kind: CustomShaderKind, f: &FnDef) -> Result<(), ShaderError> {
    let (expected_name, expected_in, expected_out) = match kind {
        CustomShaderKind::Surface => ("surface", "SurfaceInput", "SurfaceOutput"),
        CustomShaderKind::Post => ("post", "PostInput", "vec4"),
    };
    if f.name != expected_name {
        return Err(ShaderError::single(
            Diagnostic::new(
                ErrorCode::CustomShader,
                f.span.clone(),
                format!("`#[shader({})]` function must be named `{expected_name}`, found `{}`", kind.as_str(), f.name),
            )
            .with_hint(format!("fn {expected_name}(ctx: {expected_in}) -> {expected_out}")),
        ));
    }
    if f.params.iter().any(|p| !p.cfgs.is_empty()) {
        return Err(ShaderError::single(Diagnostic::new(
            ErrorCode::CustomShader,
            f.span.clone(),
            "`#[cfg(...)]` is not allowed on parameters of a `#[shader(...)]` entry point",
        )));
    }
    if f.params.len() != 1 || f.params[0].is_mut {
        return Err(ShaderError::single(
            Diagnostic::new(
                ErrorCode::CustomShader,
                f.span.clone(),
                format!("`{expected_name}` must take a single by-value parameter `(ctx: {expected_in})`"),
            )
            .with_hint(format!("fn {expected_name}(ctx: {expected_in}) -> {expected_out}")),
        ));
    }
    let param_ok = matches!(&f.params[0].ty.kind, TypeExprKind::Named(n) if n == expected_in);
    let ret_ok = matches!(&f.ret, Some(TypeExpr { kind: TypeExprKind::Named(n), .. }) if n == expected_out);
    if !param_ok || !ret_ok {
        return Err(ShaderError::single(
            Diagnostic::new(
                ErrorCode::CustomShader,
                f.span.clone(),
                format!("`{expected_name}` signature must be `fn {expected_name}(ctx: {expected_in}) -> {expected_out}`"),
            ),
        ));
    }
    Ok(())
}
