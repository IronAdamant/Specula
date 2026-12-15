use crate::ast::{CustomShaderKind, StageKind};
use crate::check::{check_module, MAX_PUSH_BYTES};
use crate::custom::{detect_custom_shader, expand_custom_shader};
use crate::diag::ErrorCode;
use crate::ir::{IrBuiltin, IrConstInit, IrConstVal, IrModule};
use crate::lex::{lex, TokenKind};
use crate::parse::parse;
use crate::resolve::{resolve_module, EmptyLoader, MemoryLoader};
use crate::types::{Scalar, Ty};
use std::collections::BTreeSet;

fn check_src(src: &str, features: &[&str], loader: &dyn crate::resolve::SourceLoader) -> Result<IrModule, crate::diag::ShaderError> {
    let toks = lex("test.spesh", src)?;
    let ast = parse("test.spesh", &toks)?;
    let ck = detect_custom_shader(&ast)?;
    let expanded = expand_custom_shader(ast)?;
    let feat_set: BTreeSet<String> = features.iter().map(|s| (*s).to_owned()).collect();
    let (resolved, active) = resolve_module(expanded, &feat_set, loader)?;
    let mut ir = check_module(resolved, active)?;
    ir.custom_kind = ck;
    Ok(ir)
}

#[test]
fn lex_literals_and_nested_comments() {
    let src = "/* outer /* inner */ outer */ let x: i32 = -2147483648; let y: u32 = 0xffu; let z: f32 = 1.5e2;";
    let toks = lex("t.spesh", src).unwrap();
    assert!(toks.iter().any(|t| matches!(t.kind, TokenKind::IntLit(2147483648))));
    assert!(toks.iter().any(|t| matches!(t.kind, TokenKind::UintLit(255))));
    assert!(toks.iter().any(|t| matches!(t.kind, TokenKind::FloatLit(v) if (v - 150.0).abs() < 1e-6)));
}

#[test]
fn parse_and_prune_local_const_and_uninit_let() {
    let src = r#"
        #[out(0)] out_color: vec4;
        #[stage(fragment)]
        fn main() {
            const GAIN: f32 = 0.5;
            #[cfg(BOOST)]
            const EXTRA: f32 = 1.0;
            let mut acc: f32;
            acc = GAIN;
            #[cfg(BOOST)]
            { acc += EXTRA; }
            out_color = vec4(acc);
        }
    "#;
    let ir_no = check_src(src, &[], &EmptyLoader).unwrap();
    assert_eq!(ir_no.functions[0].locals.len(), 1);
    let ir_yes = check_src(src, &["BOOST"], &EmptyLoader).unwrap();
    assert_eq!(ir_yes.functions[0].locals.len(), 1);
}

#[test]
fn i32_min_fold_and_overflow_reject() {
    let src = r#"
        const MIN_I: i32 = -2147483648;
        #[out(0)] out_color: vec4;
        #[stage(fragment)]
        fn main() {
            let x: i32 = -2147483648;
            let y: i32 = MIN_I;
            out_color = vec4(f32(x == y));
        }
    "#;
    let ir = check_src(src, &[], &EmptyLoader).unwrap();
    assert_eq!(
        match &ir.consts[0].value {
            IrConstInit::Literal(v) => v.clone(),
            _ => panic!("expected literal"),
        },
        IrConstVal::I32(i32::MIN)
    );

    let bad = r#"
        const BAD: i32 = 2147483648;
        #[stage(fragment)]
        fn main() {}
    "#;
    let err = check_src(bad, &[], &EmptyLoader).unwrap_err();
    assert_eq!(err.diagnostics[0].code, ErrorCode::TypeMismatch);
}

#[test]
fn order_independent_imports_and_spec_consts() {
    let mut loader = MemoryLoader::default();
    loader.insert(
        "helper",
        r#"
            const FLAG_ON: bool = (FEATURES & 2u) != 0u;
            fn read_val() -> f32 {
                if FLAG_ON {
                    return pc.scale;
                }
                return 1.0;
            }
        "#,
    );
    let root = r#"
        use helper::*;
        #[spec(0)] const FEATURES: u32 = 0u;
        #[push] struct Push { scale: f32 }
        #[out(0)] out_color: vec4;
        #[stage(fragment)]
        fn main() {
            out_color = vec4(read_val());
        }
    "#;
    let ir = check_src(root, &[], &loader).unwrap();
    assert_eq!(ir.spec_consts.len(), 1);
    assert!(matches!(ir.consts[0].value, IrConstInit::SpecExpr(_)));
    assert_eq!(ir.push.as_ref().unwrap().layout.size, 4);
}

#[test]
fn std430_layout_and_push_limit() {
    let src = r#"
        struct Light { pos: vec3, color: vec4 }
        #[buffer(readonly, align = 16)]
        struct Frame {
            vp: mat4,
            lights: [Light; 2],
            extra: [uvec4],
        }
        #[push]
        struct Push {
            frame: Frame,
            k: u32,
            v: vec3,
        }
        #[out(0)] out_color: vec4;
        #[stage(fragment)]
        fn main() {
            let p: vec3 = pc.frame.lights[0].pos;
            out_color = vec4(p, f32(pc.k));
        }
    "#;
    let ir = check_src(src, &[], &EmptyLoader).unwrap();
    let light_layout = ir.structs[0].layout.as_ref().unwrap();
    assert_eq!(light_layout.field_offsets, vec![0, 16]);
    assert_eq!(light_layout.size, 32);

    let frame_layout = &ir.buffers[0].layout;
    assert_eq!(frame_layout.field_offsets, vec![0, 64, 128]);
    assert!(frame_layout.has_runtime_array);

    let push_layout = &ir.push.as_ref().unwrap().layout;
    // frame (8 bytes @ 0), k (4 bytes @ 8), v (vec3 align 16 -> @ 16, size 12, total align 16 -> 32)
    assert_eq!(push_layout.field_offsets, vec![0, 8, 16]);
    assert_eq!(push_layout.size, 32);

    let too_big = format!(
        r#"
        #[push] struct Big {{ a: [vec4; {}] }}
        #[stage(fragment)] fn main() {{}}
        "#,
        (MAX_PUSH_BYTES / 16) + 1
    );
    let err = check_src(&too_big, &[], &EmptyLoader).unwrap_err();
    assert_eq!(err.diagnostics[0].code, ErrorCode::InvalidLayout);
}

#[test]
fn dead_input_elimination_drops_v_tint() {
    let src = r#"
        #[in(0)] v_world: vec3;
        #[in(4)] v_tint: vec4;
        #[in(5)] v_uv: vec2;
        #[out(0)] out_color: vec4;

        fn unused_helper() -> vec4 {
            return v_tint;
        }

        #[stage(fragment)]
        fn main() {
            out_color = vec4(v_world.x, v_uv.x, v_uv.y, 1.0);
        }
    "#;
    let ir = check_src(src, &[], &EmptyLoader).unwrap();
    let locs: Vec<u32> = ir.inputs.iter().map(|i| i.location).collect();
    assert_eq!(locs, vec![0, 5]);
    assert_eq!(ir.functions.len(), 1);
}

#[test]
fn operators_builtins_and_dmath_folding() {
    let src = r#"
        const PI_SIN: f32 = sin(0.0);
        const POW_VAL: f32 = pow(2.0, 3.0);
        #[binding(0, 0)] uniform shadow_map: sampler2d_array_shadow;
        #[binding(0, 1)] uniform textures: [sampler2d];
        #[push] struct Push { src: u32, m: mat4 }
        #[in(0)] v_uv: vec2;
        #[out(0)] out_color: vec4;
        #[stage(fragment)]
        fn main() {
            let g: vec4 = gather_offset(textures[pc.src], v_uv, ivec2(-1, -1), 3);
            let g2: vec4 = gather_offset(textures[nonuniform(pc.src)], v_uv, ivec2(1, 1), 0);
            let q: vec2 = mod(v_uv, 0.5);
            let p: vec3 = pow(vec3(2.0), vec3(1.0, 2.0, 3.0));
            let sm: vec3 = smoothstep(0.0, 1.0, p);
            let cl: vec3 = clamp(sm, 0.0, 1.0);
            let st: vec3 = step(0.5, cl);
            let sel: vec3 = mix(st, vec3(1.0), greater_than(st, vec3(0.2)));
            let sz2: ivec2 = texture_size(textures[pc.src], 0);
            let sz3: ivec3 = texture_size(shadow_map, 0);
            let mut m3: mat3 = mat3(pc.m);
            let m4: mat4 = pc.m * 2.0 + pc.m;
            let eq: bool = vec3(uvec3(1u, 2u, 3u)) == vec3(1.0, 2.0, 3.0);
            let inv_bits: u32 = ~pc.src;
            let mut cov: [f32; 2] = [0.0, 0.0];
            let axis: usize_bad = 0;
        }
    "#;
    // Test valid version without `usize_bad`
    let valid = src.replace("let axis: usize_bad = 0;", "let axis: i32 = 0; cov[axis] += f32(sz2.x + sz3.z) + f32(eq) + f32(inv_bits) + m4[0].x + m3[0].x + g.x + g2.x + q.x + sel.x + PI_SIN + POW_VAL; out_color = vec4(cov[0]);");
    let ir = check_src(&valid, &[], &EmptyLoader).unwrap();
    assert_eq!(ir.stage, StageKind::Fragment);
    assert!(matches!(ir.consts[0].value, IrConstInit::Literal(IrConstVal::F32(v)) if v == 0.0));
    if let IrConstInit::Literal(IrConstVal::F32(v)) = ir.consts[1].value {
        assert!((v - 8.0).abs() < 1e-6);
    } else {
        panic!("expected folded pow");
    }

    // Verify GatherOffset and Mod are present in IR
    let body_debug = format!("{:?}", ir.functions[0].body);
    assert!(body_debug.contains("GatherOffset"));
    assert!(body_debug.contains("Mod"));
    assert!(body_debug.contains("Select"));
    let _ = (IrBuiltin::GatherOffset, IrBuiltin::Mod, Ty::Scalar(Scalar::F32));
}

#[test]
fn errors_recursion_mutability_swizzle_and_stage() {
    let rec = r#"
        fn a() { b(); }
        fn b() { a(); }
        #[stage(fragment)] fn main() { a(); }
    "#;
    assert_eq!(check_src(rec, &[], &EmptyLoader).unwrap_err().diagnostics[0].code, ErrorCode::Recursion);

    let alias = r#"
        fn swap(a: &mut f32, b: &mut f32) { let t: f32 = a; a = b; b = t; }
        #[stage(fragment)] fn main() {
            let mut x: f32 = 1.0;
            swap(&mut x, &mut x);
        }
    "#;
    assert_eq!(check_src(alias, &[], &EmptyLoader).unwrap_err().diagnostics[0].code, ErrorCode::Mutability);

    let dup_swiz = r#"
        #[stage(fragment)] fn main() {
            let mut v: vec4 = vec4(0.0);
            v.xx = vec2(1.0);
        }
    "#;
    assert_eq!(check_src(dup_swiz, &[], &EmptyLoader).unwrap_err().diagnostics[0].code, ErrorCode::InvalidSwizzle);

    let bad_stage = r#"
        #[stage(vertex)] fn main() { discard; }
    "#;
    assert_eq!(check_src(bad_stage, &[], &EmptyLoader).unwrap_err().diagnostics[0].code, ErrorCode::InvalidStage);
}

#[test]
fn readonly_buffer_blocks_writes_and_atomics() {
    let ro = r#"
        #[buffer(readonly, align = 4)] struct Buf { v: [u32] }
        #[push] struct Push { b: Buf }
        #[stage(fragment)] fn main() {
            let _x: u32 = atomic_add(&mut pc.b.v[0], 1u);
        }
    "#;
    assert_eq!(check_src(ro, &[], &EmptyLoader).unwrap_err().diagnostics[0].code, ErrorCode::Mutability);

    let rw = r#"
        #[buffer(align = 4)] struct Buf { v: [u32] }
        #[push] struct Push { b: Buf }
        #[stage(fragment)] fn main() {
            let _x: u32 = atomic_add(&mut pc.b.v[0], 1u);
            let _y: u32 = atomic_max(&mut pc.b.v[0], 2u);
            let _z: u32 = atomic_cas(&mut pc.b.v[0], 2u, 3u);
        }
    "#;
    let ir = check_src(rw, &[], &EmptyLoader).unwrap();
    assert!(!ir.buffers[0].readonly);
}

#[test]
fn custom_surface_and_post_expansion() {
    let surf = r#"
        #[shader(surface)]
        fn surface(ctx: SurfaceInput) -> SurfaceOutput {
            return SurfaceOutput {
                albedo: ctx.color.rgb * (0.5 + 0.5 * sin(ctx.time)),
                emissive: vec3(0.0),
                roughness: ctx.params.z,
                metallic: ctx.params.y,
                specular: ctx.params.w,
                opacity: ctx.color.a,
                alpha_discard: false,
            };
        }
    "#;
    let ir_untex = check_src(surf, &[], &EmptyLoader).unwrap();
    assert_eq!(ir_untex.custom_kind, Some(CustomShaderKind::Surface));
    assert!(ir_untex.inputs.iter().all(|i| i.location != 4), "v_tint location 4 must never exist");
    assert!(ir_untex.inputs.iter().all(|i| i.location != 5));

    let ir_tex = check_src(surf, &["TEXTURED"], &EmptyLoader).unwrap();
    assert!(ir_tex.inputs.iter().all(|i| i.location != 4));
    assert!(ir_tex.inputs.iter().any(|i| i.location == 5));

    let post = r#"
        #[shader(post)]
        fn post(ctx: PostInput) -> vec4 {
            let s: vec4 = sample_scene(ctx.uv);
            let a: vec4 = sample_aux(ctx.uv);
            return s + a * 0.1;
        }
    "#;
    let ir_post = check_src(post, &[], &EmptyLoader).unwrap();
    assert_eq!(ir_post.custom_kind, Some(CustomShaderKind::Post));
    assert_eq!(ir_post.push.as_ref().unwrap().layout.size, 48);

    let bad_sig = r#"
        #[shader(surface)]
        fn surface(ctx: PostInput) -> SurfaceOutput {
            return SurfaceOutput { albedo: vec3(1.0), emissive: vec3(0.0), roughness: 0.5, metallic: 0.0, specular: 0.5, opacity: 1.0, alpha_discard: false };
        }
    "#;
    assert_eq!(check_src(bad_sig, &[], &EmptyLoader).unwrap_err().diagnostics[0].code, ErrorCode::CustomShader);
}

#[test]
fn compile_source_end_to_end_spirv_and_msl() {
    let surf = r#"
        #[shader(surface)]
        fn surface(ctx: SurfaceInput) -> SurfaceOutput {
            return SurfaceOutput {
                albedo: ctx.color.rgb,
                emissive: vec3(0.0),
                roughness: 0.5,
                metallic: 0.0,
                specular: 0.5,
                opacity: ctx.color.a,
                alpha_discard: false,
            };
        }
    "#;
    let opts = crate::CompileOptions {
        features: ["TEXTURED".to_owned()].into_iter().collect(),
        emit_msl: true,
        validate_spirv: true,
    };
    let compiled = crate::compile_source("custom_surf.spesh", surf, &opts, &EmptyLoader).unwrap();
    assert!(!compiled.spirv.is_empty());
    assert!(compiled.spirv_summary.bound > 0);
    assert!(compiled.msl.as_deref().unwrap().contains("fragment "));
    crate::check_raptorlake_guards("mesh_tex.frag", &compiled.spirv).unwrap();
}

#[test]
fn resolver_cycle_and_schema_doc_hygiene() {
    let mut loader = MemoryLoader::default();
    loader.insert("a", "use b::*; const A: u32 = 1u;");
    loader.insert("b", "use a::*; const B: u32 = 2u;");
    let root = "use a::*; #[stage(fragment)] fn main() {}";
    let err = check_src(root, &[], &loader).unwrap_err();
    assert_eq!(err.diagnostics[0].code, ErrorCode::Cycle);

    let doc = crate::schema_doc();
    assert!(doc.len() < 64 * 1024);
    assert!(!doc.contains(".md"));
    assert!(doc.contains("SurfaceInput"));
    assert!(doc.contains("PostInput"));
}

#[test]
fn mat_div_assign_lowers_to_mul_and_validates() {
    let src = r#"
        #[push] struct Push { m: mat3, s: f32 }
        #[out(0)] out_color: vec4;
        #[stage(fragment)]
        fn main() {
            let mut m: mat3 = pc.m;
            m /= pc.s;
            out_color = vec4(m[0], 1.0);
        }
    "#;
    let opts = crate::CompileOptions { features: BTreeSet::new(), emit_msl: true, validate_spirv: true };
    let compiled = crate::compile_source("mat_div.spesh", src, &opts, &EmptyLoader).unwrap();
    let msl = compiled.msl.as_deref().unwrap();
    assert!(!msl.contains("/="), "mat /= f32 must lower to *= (1.0 / s), got:\n{msl}");
}

#[test]
fn clamp_inverted_and_nan_bounds_do_not_panic() {
    let src = r#"
        #[out(0)] out_color: vec4;
        #[stage(fragment)]
        fn main() {
            let a: f32 = clamp(1.0, 2.0, 0.0);
            let b: i32 = clamp(5, 10, 2);
            let c: u32 = clamp(5u, 10u, 2u);
            let nan_f: f32 = clamp(1.0, 0.0 / 0.0, 1.0);
            out_color = vec4(a, f32(b), f32(c), nan_f);
        }
    "#;
    let ir = check_src(src, &[], &EmptyLoader).unwrap();
    assert_eq!(ir.stage, StageKind::Fragment);
}

#[test]
fn swizzle_lvalue_rejected_in_mut_args_and_atomics() {
    let mut_swiz = r#"
        fn bump(x: &mut f32) { x += 1.0; }
        #[stage(fragment)]
        fn main() {
            let mut v: vec4 = vec4(0.0);
            bump(&mut v.x);
        }
    "#;
    assert_eq!(check_src(mut_swiz, &[], &EmptyLoader).unwrap_err().diagnostics[0].code, ErrorCode::Mutability);

    let atomic_swiz = r#"
        #[buffer(align = 4)] struct Buf { v: [uvec2] }
        #[push] struct Push { b: Buf }
        #[stage(fragment)]
        fn main() {
            let _x: u32 = atomic_add(&mut pc.b.v[0].x, 1u);
        }
    "#;
    assert_eq!(check_src(atomic_swiz, &[], &EmptyLoader).unwrap_err().diagnostics[0].code, ErrorCode::Mutability);
}

#[test]
fn non_void_discard_without_return_is_rejected() {
    let bad = r#"
        fn pick(c: bool) -> f32 {
            if c {
                return 1.0;
            } else {
                discard;
            }
        }
        #[out(0)] out_color: vec4;
        #[stage(fragment)]
        fn main() {
            out_color = vec4(pick(true));
        }
    "#;
    assert_eq!(check_src(bad, &[], &EmptyLoader).unwrap_err().diagnostics[0].code, ErrorCode::TypeMismatch);
}

#[test]
fn integer_fragment_input_requires_flat() {
    let bad = r#"
        #[in(0)] v_id: u32;
        #[out(0)] out_color: vec4;
        #[stage(fragment)]
        fn main() {
            out_color = vec4(f32(v_id));
        }
    "#;
    assert_eq!(check_src(bad, &[], &EmptyLoader).unwrap_err().diagnostics[0].code, ErrorCode::InvalidStage);

    let good = r#"
        #[in(0)] #[flat] v_id: ivec2;
        #[out(0)] out_color: vec4;
        #[stage(fragment)]
        fn main() {
            out_color = vec4(f32(v_id.x));
        }
    "#;
    assert!(check_src(good, &[], &EmptyLoader).is_ok());
}

#[test]
fn custom_shader_rejects_cfg_on_entry_or_param() {
    let cfg_fn = r#"
        #[cfg(FOO)]
        #[shader(surface)]
        fn surface(ctx: SurfaceInput) -> SurfaceOutput {
            return SurfaceOutput { albedo: ctx.color.rgb, emissive: vec3(0.0), roughness: 0.5, metallic: 0.0, specular: 0.5, opacity: 1.0, alpha_discard: false };
        }
    "#;
    assert_eq!(check_src(cfg_fn, &[], &EmptyLoader).unwrap_err().diagnostics[0].code, ErrorCode::CustomShader);

    let cfg_param = r#"
        #[shader(post)]
        fn post(#[cfg(FOO)] ctx: PostInput) -> vec4 {
            return sample_scene(ctx.uv);
        }
    "#;
    assert_eq!(check_src(cfg_param, &[], &EmptyLoader).unwrap_err().diagnostics[0].code, ErrorCode::CustomShader);
}
