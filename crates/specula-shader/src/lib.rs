//! Zero-dependency Rust shader compiler for `.spesh` -> SPIR-V 1.6 & MSL 3.x.

#![forbid(unsafe_code)]

pub mod ast;
pub mod check;
pub mod custom;
pub mod diag;
pub mod ir;
pub mod lex;
pub mod msl;
pub mod parse;
mod parse_expr;
pub mod resolve;
pub mod spirv;
pub mod spirv_val;
pub mod types;

#[cfg(test)]
mod tests;

use crate::diag::{Diagnostic, ErrorCode, ShaderError, Span};
use crate::ir::{IrModule, Reflection};
use crate::resolve::{DirLoader, SourceLoader};
pub use crate::spirv_val::SpirvSummary;
use std::collections::BTreeSet;
use std::path::Path;

/// Options controlling `.spesh` compilation.
#[derive(Clone, Debug)]
pub struct CompileOptions {
    pub features: BTreeSet<String>,
    pub emit_msl: bool,
    pub validate_spirv: bool,
}

impl Default for CompileOptions {
    fn default() -> Self {
        Self {
            features: BTreeSet::new(),
            emit_msl: false,
            validate_spirv: true,
        }
    }
}

/// Complete compiled output for a single `.spesh` shader stage.
#[derive(Clone, Debug)]
pub struct CompiledShader {
    pub ir: IrModule,
    pub reflection: Reflection,
    pub spirv: Vec<u8>,
    pub msl: Option<String>,
    pub spirv_summary: SpirvSummary,
}

/// Compiles `.spesh` source text into typed IR, SPIR-V 1.6, and optionally MSL 3.x.
pub fn compile_source(
    file: &str,
    src: &str,
    opts: &CompileOptions,
    loader: &dyn SourceLoader,
) -> Result<CompiledShader, ShaderError> {
    let tokens = lex::lex(file, src)?;
    let ast = parse::parse(file, &tokens)?;
    let custom_kind = custom::detect_custom_shader(&ast)?;
    let expanded = custom::expand_custom_shader(ast)?;
    let (resolved, active_features) = resolve::resolve_module(expanded, &opts.features, loader)?;
    let mut ir = check::check_module(resolved, active_features)?;
    ir.custom_kind = custom_kind;
    let reflection = ir.reflection();
    let spirv = spirv::emit_spirv(&ir)?;
    let spirv_summary = if opts.validate_spirv {
        spirv_val::spirv_validate(&spirv)?
    } else {
        spirv_val::spirv_validate(&spirv).unwrap_or(SpirvSummary {
            version_major: 1,
            version_minor: 6,
            ..SpirvSummary::default()
        })
    };
    let msl = if opts.emit_msl { Some(msl::emit_msl(&ir)?) } else { None };
    Ok(CompiledShader {
        ir,
        reflection,
        spirv,
        msl,
        spirv_summary,
    })
}

/// Reads and compiles a `.spesh` file on disk using its parent directory for `use` imports.
pub fn compile_file(path: &Path, opts: &CompileOptions) -> Result<CompiledShader, ShaderError> {
    let file_name = path.file_name().and_then(|s| s.to_str()).unwrap_or("shader.spesh");
    let src = std::fs::read_to_string(path).map_err(|e| {
        ShaderError::single(Diagnostic::new(
            ErrorCode::Import,
            Span::synthetic(file_name),
            format!("could not read shader `{file_name}`: {e}"),
        ))
    })?;
    let root = path.parent().unwrap_or_else(|| Path::new("."));
    let loader = DirLoader::new(root);
    compile_source(file_name, &src, opts, &loader)
}

/// Validates a SPIR-V 1.6 binary structurally without external tools.
pub fn spirv_validate(bytes: &[u8]) -> Result<SpirvSummary, ShaderError> {
    spirv_val::spirv_validate(bytes)
}

/// Enforces Intel RaptorLake iGPU structural invariants (`v_tint` isolation, GI `DontUnroll`).
pub fn check_raptorlake_guards(name: &str, bytes: &[u8]) -> Result<(), ShaderError> {
    spirv_val::check_raptorlake_guards(name, bytes)
}

/// Unconditionally enforces Intel RaptorLake `v_tint` (location 4) absence on custom surface shaders.
pub fn check_custom_surface_guards(bytes: &[u8]) -> Result<(), ShaderError> {
    spirv_val::check_custom_surface_guards(bytes)
}

/// Concise `.spesh` language reference and custom shader ABI for agent tools (`shader_schema`).
pub fn schema_doc() -> &'static str {
    SCHEMA_DOC
}

const SCHEMA_DOC: &str = r#"# Specula Shader Language (.spesh)

## 1. Types
- Scalars: bool, i32, u32, f32 (strictly typed; explicit casts via `f32(x)`, `i32(x)`, `u32(x)`, `x as f32`)
- Vectors: bvec2/3/4, ivec2/3/4, uvec2/3/4, vec2/3/4
- Matrices (column-major): mat2, mat3, mat4
- Composites: `struct Name { ... }`, fixed `[T; N]`, trailing buffer `[T]`
- Buffer Device Address: `#[buffer(readonly, align = 4|8|16)] struct Buf { ... }` (`Buf::from_uvec2(v)`, `ptr_to_uvec2(p)`)
- Descriptors: `sampler2d`, `sampler2d_array_shadow`, `[sampler2d]` (indexed via `textures[idx]` or `textures[nonuniform(idx)]`)

## 2. Declarations & Attributes
- `feature NAME;` and `#[cfg(NAME)]` / `#[cfg(not(NAME))]` / `#[cfg(all(...))]` / `#[cfg(any(...))]`
- `use module::*;` or `use module::{A, B};`
- `const NAME: T = expr;` (top-level or block-local)
- `#[spec(0)] const FEATURES: u32 = 0u;`
- `#[push] struct Push { ... }` (<= 128 bytes std430, accessed via `pc.field`)
- `#[binding(set, binding)] uniform name: sampler2d_array_shadow | [sampler2d];`
- `#[in(loc)] [#[flat]] name: T;`, `#[out(loc)] [#[flat]] name: T;`
- `#[stage(vertex)] fn main() { ... }`, `#[stage(fragment)] fn main() { ... }`, `#[stage(fragment, early_depth)] fn main() { ... }`

## 3. Custom Project Shaders (assets/shaders/<name>.spesh)
### Surface shader (`#[shader(surface)]`)
```spesh
#[shader(surface)]
fn surface(ctx: SurfaceInput) -> SurfaceOutput {
    let pulse: f32 = 0.5 + 0.5 * sin(ctx.time * 2.0 + ctx.world_pos.x);
    return SurfaceOutput {
        albedo: mix(ctx.color.rgb, ctx.color2.rgb, pulse),
        emissive: vec3(0.0),
        roughness: clamp(ctx.params.z, 0.04, 1.0),
        metallic: ctx.params.y,
        specular: ctx.params.w,
        opacity: ctx.color.a,
        alpha_discard: false,
    };
}
```
`SurfaceInput`: `world_pos: vec3`, `world_normal: vec3`, `local_pos: vec3`, `uv: vec2`, `color: vec4`, `color2: vec4`, `params: vec4`, `time: f32`, `camera_pos: vec3`.
`SurfaceOutput`: `albedo: vec3`, `emissive: vec3`, `roughness: f32`, `metallic: f32`, `specular: f32`, `opacity: f32`, `alpha_discard: bool`.

### Post-process shader (`#[shader(post)]`)
```spesh
#[shader(post)]
fn post(ctx: PostInput) -> vec4 {
    let col: vec4 = sample_scene(ctx.uv);
    let vignette: f32 = 1.0 - dot(ctx.uv - 0.5, ctx.uv - 0.5) * 0.5;
    return vec4(col.rgb * vignette, col.a);
}
```
`PostInput`: `uv: vec2`, `frag_coord: vec4`, `texel: vec2`, `time: f32`, `params: vec4`, `src_slot: u32`, `src2_slot: u32`, `mode: u32`.
Helpers: `sample_scene(uv: vec2) -> vec4`, `sample_aux(uv: vec2) -> vec4`.

## 4. Builtins
- Stage: `vertex_index() -> i32`, `instance_index() -> i32`, `set_position(v: vec4)`, `frag_coord() -> vec4`
- Math: `abs`, `sign`, `floor`, `ceil`, `round`, `trunc`, `fract`, `mod`, `min`, `max`, `clamp`, `mix`, `step`, `smoothstep`, `sqrt`, `inversesqrt`, `exp`, `exp2`, `log`, `log2`, `pow`, `sin`, `cos`, `tan`, `asin`, `acos`, `atan`, `atan2`, `length`, `distance`, `dot`, `cross`, `normalize`, `reflect`, `refract`, `transpose`
- Vector bools: `less_than`, `less_than_equal`, `greater_than`, `greater_than_equal`, `equal`, `not_equal`, `all`, `any`, `not`, `select`
- Fragment derivatives: `dfdx`, `dfdy`, `fwidth`
- Bits & packing: `bitcast_f32`, `bitcast_u32`, `bitcast_vec4`, `unpack_half2x16`
- Textures: `sample`, `sample_lod`, `sample_grad`, `sample_shadow`, `gather`, `gather_offset`, `texel_fetch`, `texture_size`
- Atomics: `atomic_add(&mut dst, v)`, `atomic_max(&mut dst, v)`, `atomic_cas(&mut dst, expected, desired)`
"#;
