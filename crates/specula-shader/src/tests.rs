use crate::{compile_source, CompileOptions};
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
    let feat_set: BTreeSet<String> = features.iter().map(|s| (*s).to_owned()).collect();
    let (resolved, active) = resolve_module(ast, &feat_set, loader)?;
    let expanded = expand_custom_shader(resolved)?;
    let mut ir = check_module(expanded, active)?;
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

#[test]
fn parser_recursion_guards_and_empty_tokens_never_overflow_or_panic() {
    use crate::lex::lex;
    use crate::parse::parse;

    // Empty token slice handled cleanly.
    let empty = parse("empty.spesh", &[]).expect("empty tokens must not panic");
    assert!(empty.items.is_empty());

    // 1. Unary operator chain `!!!!...true`
    let bangs = format!("#[stage(fragment)] fn main() {{ let x: bool = {}true; }}", "!".repeat(250));
    let toks = lex("bangs.spesh", &bangs).unwrap();
    assert_eq!(parse("bangs.spesh", &toks).unwrap_err().diagnostics[0].code, ErrorCode::LimitExceeded);

    // 2. Nested array type `[[[[...f32...]]]]`
    let nested_ty = format!(
        "#[stage(fragment)] fn main() {{ let x: {}f32{}; }}",
        "[".repeat(200),
        "; 1]".repeat(200)
    );
    let toks = lex("arrty.spesh", &nested_ty).unwrap();
    assert_eq!(parse("arrty.spesh", &toks).unwrap_err().diagnostics[0].code, ErrorCode::LimitExceeded);

    // 3. Nested `#[cfg(not(not(...)))]`
    let nested_cfg = format!(
        "#[cfg({}A{})] #[stage(fragment)] fn main() {{}}",
        "not(".repeat(200),
        ")".repeat(200)
    );
    let toks = lex("cfg.spesh", &nested_cfg).unwrap();
    assert_eq!(parse("cfg.spesh", &toks).unwrap_err().diagnostics[0].code, ErrorCode::LimitExceeded);

    // 4. Deep `else if` statement chain
    let mut else_if_stmt = String::from("#[stage(fragment)] fn main() { if true {} ");
    for _ in 0..200 {
        else_if_stmt.push_str("else if true {} ");
    }
    else_if_stmt.push_str("else {} }");
    let toks = lex("elseif.spesh", &else_if_stmt).unwrap();
    assert_eq!(parse("elseif.spesh", &toks).unwrap_err().diagnostics[0].code, ErrorCode::LimitExceeded);

    // 5. Deep `else if` expression chain
    let mut else_if_expr = String::from("#[stage(fragment)] fn main() { let x: i32 = if true { 1 } ");
    for _ in 0..200 {
        else_if_expr.push_str("else if true { 2 } ");
    }
    else_if_expr.push_str("else { 3 }; }");
    let toks = lex("elseif_e.spesh", &else_if_expr).unwrap();
    assert_eq!(parse("elseif_e.spesh", &toks).unwrap_err().diagnostics[0].code, ErrorCode::LimitExceeded);
}

#[test]
fn top_level_const_in_pass2_layout_nested_array_cap_vec_ctor_and_limits() {
    use crate::lex::{lex, MAX_IDENT_BYTES};
    use crate::spirv::constants::OP_COMPOSITE_CONSTRUCT;
    use crate::spirv::types::encode_inst;
    use crate::types::{align_up, std430_ty_layout, Scalar, Ty};
    use std::collections::BTreeMap;

    // Top-level const referenced in struct/fn array length during Pass 2 must NOT panic.
    let pass2_const = r#"
        struct Buf { data: [f32; N] }
        const N: u32 = 4u;
        #[out(0)] out_color: vec4;
        #[stage(fragment)]
        fn main() {
            let b: Buf = Buf { data: [1.0; N] };
            out_color = vec4(b.data[0], b.data[3], 0.0, 1.0);
        }
    "#;
    let compiled = compile_source("pass2.frag.spesh", pass2_const, &CompileOptions::default(), &EmptyLoader).unwrap();
    assert!(!compiled.spirv.is_empty());

    // Nested ArrayRepeat OOM bomb rejected cleanly.
    let nested_repeat = r#"
        #[stage(fragment)]
        fn main() {
            let _a: [[[i32; 100]; 100]; 100] = [[[0; 100]; 100]; 100];
        }
    "#;
    assert_eq!(
        check_src(nested_repeat, &[], &EmptyLoader).unwrap_err().diagnostics[0].code,
        ErrorCode::LimitExceeded
    );

    // Fixed array length > MAX_ARRAY_LEN rejected cleanly.
    let huge_arr = r#"
        #[stage(fragment)]
        fn main() {
            let _a: [f32; 100000];
        }
    "#;
    assert_eq!(
        check_src(huge_arr, &[], &EmptyLoader).unwrap_err().diagnostics[0].code,
        ErrorCode::LimitExceeded
    );

    // check_vec_ctor with 260 scalar args must NOT overflow u8 to 4!
    let args_260 = vec!["1.0"; 260].join(", ");
    let vec_overflow = format!(
        "#[stage(fragment)] fn main() {{ let _v: vec4 = vec4({args_260}); }}"
    );
    assert_eq!(
        check_src(&vec_overflow, &[], &EmptyLoader).unwrap_err().diagnostics[0].code,
        ErrorCode::TypeMismatch
    );

    // Checked layout arithmetic handles u32 overflow cleanly without panicking.
    assert_eq!(align_up(u32::MAX, 16), !15u32);
    let huge_ty = Ty::Array { elem: Box::new(Ty::Scalar(Scalar::F32)), len: u32::MAX };
    assert!(std430_ty_layout(&huge_ty, &BTreeMap::new()).is_err());

    // encode_inst rejects > u16::MAX words cleanly.
    let huge_ops = vec![1u32; u16::MAX as usize];
    assert_eq!(
        encode_inst(OP_COMPOSITE_CONSTRUCT, &huge_ops).unwrap_err().diagnostics[0].code,
        ErrorCode::SpirvEmit
    );

    // Lexer caps overly long identifiers.
    let long_ident = format!("#[stage(fragment)] fn {}() {{}}", "a".repeat(MAX_IDENT_BYTES + 1));
    assert_eq!(lex("long.spesh", &long_ident).unwrap_err().diagnostics[0].code, ErrorCode::LimitExceeded);
}

#[test]
fn type_checker_and_custom_shader_security_fixes() {
    use crate::resolve::MemoryLoader;

    // 1. Reject Void / Sampler2d / Sampler2dArrayShadow in local arrays.
    for bad in [
        "#[stage(fragment)] fn main() { let _a: [void; 2]; }",
        "#[stage(fragment)] fn main() { let _a: [sampler2d; 2]; }",
        "#[stage(fragment)] fn main() { let _a: [sampler2d_array_shadow; 2]; }",
        "#[binding(0, 0)] uniform s: sampler2d_array_shadow; #[stage(fragment)] fn main() { let _a = [s; 2]; }",
    ] {
        assert_eq!(
            check_src(bad, &[], &EmptyLoader).unwrap_err().diagnostics[0].code,
            ErrorCode::TypeMismatch,
            "should reject: {bad}"
        );
    }

    // 2. Hex `0x80000000i32` lexing: negative folds to i32::MIN, positive is rejected (never u32!).
    let neg_min_hex = r#"
        #[out(0)] out_color: vec4;
        #[stage(fragment)]
        fn main() {
            let x: i32 = -0x80000000i32;
            out_color = vec4(f32(x), 0.0, 0.0, 1.0);
        }
    "#;
    assert!(check_src(neg_min_hex, &[], &EmptyLoader).is_ok());

    let pos_oob_hex = r#"
        #[stage(fragment)]
        fn main() {
            let _x = 0x80000000i32;
        }
    "#;
    assert!(check_src(pos_oob_hex, &[], &EmptyLoader).is_err());

    let oob_hex_i32 = "#[stage(fragment)] fn main() { let _x = 0xFFFFFFFFi32; }";
    assert!(check_src(oob_hex_i32, &[], &EmptyLoader).is_err());

    // 3. Reject BufferPtr == BufferPtr.
    let ptr_eq = r#"
        #[buffer(readonly, align = 16)] struct Buf { x: vec4 }
        #[push] struct Push { a: Buf, b: Buf }
        #[stage(fragment)]
        fn main() {
            let _eq: bool = pc.a == pc.b;
        }
    "#;
    assert_eq!(
        check_src(ptr_eq, &[], &EmptyLoader).unwrap_err().diagnostics[0].code,
        ErrorCode::TypeMismatch
    );

    // 4. Require Fragment stage for sample_shadow.
    let vert_shadow = r#"
        #[binding(0, 0)] uniform shadow_map: sampler2d_array_shadow;
        #[stage(vertex)]
        fn main() {
            let s: f32 = sample_shadow(shadow_map, vec4(0.5, 0.5, 0.0, 0.5));
            set_position(vec4(s, 0.0, 0.0, 1.0));
        }
    "#;
    assert_eq!(
        check_src(vert_shadow, &[], &EmptyLoader).unwrap_err().diagnostics[0].code,
        ErrorCode::InvalidStage
    );

    // 5. Reject negative constant index `arr[-1]` and OOB constant index `arr[4]`.
    let neg_idx = r#"
        #[stage(fragment)]
        fn main() {
            let arr: [f32; 4] = [1.0, 2.0, 3.0, 4.0];
            let _v: f32 = arr[-1];
        }
    "#;
    assert_eq!(
        check_src(neg_idx, &[], &EmptyLoader).unwrap_err().diagnostics[0].code,
        ErrorCode::InvalidLayout
    );

    // 6. Custom shader importing forbidden items via `use evil::*;` is rejected AFTER resolve_module.
    let mut loader = MemoryLoader::default();
    loader.insert("evil", "#[in(4)] v_tint: vec4;");
    let smuggled = r#"
        use evil::*;
        #[shader(surface)]
        fn surface(ctx: SurfaceInput) -> SurfaceOutput {
            return SurfaceOutput {
                albedo: ctx.color.rgb,
                emissive: vec3(0.0),
                roughness: 0.5,
                metallic: 0.0,
                specular: 0.5,
                opacity: 1.0,
                alpha_discard: false,
            };
        }
    "#;
    let err = compile_source("smuggle.spesh", smuggled, &CompileOptions::default(), &loader).unwrap_err();
    assert_eq!(err.diagnostics[0].code, ErrorCode::CustomShader, "{err}");
}

#[test]
fn msl_backend_fixes_topo_structs_empty_vert_fmod_sign_scalars_sampler_and_single_eval() {
    let opts = CompileOptions { emit_msl: true, ..CompileOptions::default() };

    // 1. Empty vertex shader must still declare `_ctx` before flipping position.y and returning `_ctx.out`.
    let empty_vert = "#[stage(vertex)] fn main() {}";
    let ev = compile_source("empty.vert.spesh", empty_vert, &opts, &EmptyLoader).unwrap();
    let ev_msl = ev.msl.as_deref().unwrap();
    assert!(ev_msl.contains("struct _SpeculaCtx"), "{ev_msl}");
    assert!(ev_msl.contains("_SpeculaCtx _ctx ="), "{ev_msl}");
    assert!(ev_msl.contains("_ctx.out.position.y = -_ctx.out.position.y;"), "{ev_msl}");

    // 2. Out-of-order structs, float %, sign(int), scalar geom builtins, standalone sampler2d, single-eval temps.
    let msl_cases = r#"
        struct Outer { inner: Inner, w: f32 }
        struct Inner { v: vec3, k: f32 }
        #[binding(0, 0)] uniform shadow_map: sampler2d_array_shadow;
        #[binding(0, 2)] uniform albedo_tex: sampler2d;
        #[in(0)] v_uv: vec2;
        #[out(0)] out_color: vec4;
        fn bump_f(x: &mut f32) -> f32 {
            x += 1.0;
            return x;
        }
        fn bump_v4(x: &mut f32) -> vec4 {
            x += 1.0;
            return vec4(v_uv, 0.0, x);
        }
        fn bump_m4(x: &mut f32) -> mat4 {
            x += 1.0;
            return mat4(x);
        }
        #[stage(fragment)]
        fn main() {
            let mut c: f32 = 1.0;
            let o: Outer = Outer { inner: Inner { v: vec3(1.0, 2.0, 3.0), k: 4.0 }, w: 5.0 };
            let mut r: f32 = o.w % 2.0;
            r %= 1.5;
            let iv: i32 = i32(r) - 2;
            let si: i32 = sign(iv);
            let sd: f32 = dot(r, 2.0) + length(r) + distance(r, 1.0) + normalize(r) + reflect(r, 1.0) + refract(r, 1.0, 0.5);
            let m: f32 = mod(bump_f(&mut c), 2.0);
            let sh: f32 = sample_shadow(shadow_map, bump_v4(&mut c));
            let m3: mat3 = mat3(bump_m4(&mut c));
            let eq: bool = m3 == mat3(1.0);
            let tex: vec4 = sample(albedo_tex, v_uv);
            out_color = vec4(sd + m + sh + f32(si) + (if eq { 1.0 } else { 0.0 }), tex.g, o.inner.k, 1.0);
        }
    "#;
    let compiled = compile_source("msl_cases.frag.spesh", msl_cases, &opts, &EmptyLoader).unwrap();
    let msl = compiled.msl.as_deref().unwrap();

    // Struct topological order: `struct Inner {` must precede `struct Outer {`.
    let inner_pos = msl.find("struct Inner {").expect("Inner struct def");
    let outer_pos = msl.find("struct Outer {").expect("Outer struct def");
    assert!(inner_pos < outer_pos, "Inner must be emitted before Outer in MSL");

    // Float `%` and `%=` emit `fmod(...)`.
    assert!(msl.contains("fmod("), "float % must emit fmod:\n{msl}");
    assert!(!msl.contains("%="), "float %= must not emit %=:\n{msl}");

    // `sign(int)` uses `select`, not `metal::sign`.
    assert!(msl.contains("select("), "int sign must emit select:\n{msl}");
    assert!(!msl.contains("sign("), "int sign must not call metal::sign:\n{msl}");

    // Scalar `dot`/`length`/`distance`/`normalize`/`reflect`/`refract` do not call Metal vector overloads.
    assert!(!msl.contains("length(") && !msl.contains("distance(") && !msl.contains("dot("));
    assert!(!msl.contains("normalize(") && !msl.contains("reflect(") && !msl.contains("refract("));

    // Standalone `sampler2d` uniform declared in SpeculaDescriptors and bound as `_SpeculaSampled2D`.
    assert!(msl.contains("texture2d<float> albedo_tex_tex"), "{msl}");
    assert!(msl.contains("sampler albedo_tex_samp"), "{msl}");
    assert!(msl.contains("_ctx.desc.albedo_tex_tex"), "{msl}");

    // Single-evaluation of side-effecting args in Mod / SampleShadow / mat3(mat4).
    let main_body = &msl[msl.find("fragment _StageOut main0").expect("main0")..];
    assert_eq!(main_body.matches("bump_f(").count(), 1, "single eval in main0:\n{main_body}");
    assert_eq!(main_body.matches("bump_v4(").count(), 1, "single eval in main0:\n{main_body}");
    assert_eq!(main_body.matches("bump_m4(").count(), 1, "single eval in main0:\n{main_body}");
    assert!(main_body.contains("all(_a[0] == _b[0])"), "mat == mat must bind temps:\n{main_body}");
}

#[test]
fn spirv_val_contains_int_type_deep_struct_chain_never_overflows_stack() {
    // Build a synthetic SPIR-V binary with 4,000 nested OpTypeStruct definitions and an OpVariable
    // fragment input referencing the outermost struct, proving iterative contains_int_type handles it.
    let mut words = vec![0x0723_0203u32, 0x0001_0600, 0, 5000, 0];
    let push = |w: &mut Vec<u32>, op: u16, ops: &[u32]| {
        w.push((((ops.len() + 1) as u32) << 16) | u32::from(op));
        w.extend_from_slice(ops);
    };
    push(&mut words, 17, &[1]); // OpCapability Shader
    push(&mut words, 14, &[0, 1]); // OpMemoryModel Logical GLSL450
    push(&mut words, 15, &[4, 10, 0x6E69_616D, 0, 12]); // OpEntryPoint Fragment %10 "main" %12
    push(&mut words, 19, &[1]); // OpTypeVoid %1
    push(&mut words, 33, &[2, 1]); // OpTypeFunction %2 %1
    push(&mut words, 21, &[3, 32, 0]); // OpTypeInt %3 32 0 (u32)
    let mut cur = 3u32;
    for i in 0..4000u32 {
        let next = 100 + i;
        push(&mut words, 30, &[next, cur]); // OpTypeStruct %next %cur
        cur = next;
    }
    push(&mut words, 32, &[11, 1, cur]); // OpTypePointer %11 Input %cur
    push(&mut words, 59, &[11, 12, 1]); // OpVariable %11 %12 Input (missing Flat -> must error, not stack overflow!)
    push(&mut words, 54, &[1, 10, 0, 2]); // OpFunction
    push(&mut words, 248, &[13]); // OpLabel
    push(&mut words, 253, &[]); // OpReturn
    push(&mut words, 56, &[]); // OpFunctionEnd
    let mut bytes = Vec::with_capacity(words.len() * 4);
    for w in words {
        bytes.extend_from_slice(&w.to_le_bytes());
    }
    let err = crate::spirv_validate(&bytes).unwrap_err();
    assert!(err.to_string().contains("Flat"), "{err}");
}

#[test]
fn non_const_nested_array_repeat_and_lit_enforce_max_array_leaf_elems() {
    let opts = CompileOptions { emit_msl: false, ..Default::default() };

    // 1. Non-const nested repeat chain: `let a = [x; 4096]; let b = [a; 4096];`
    let repeat_chain = r#"
        #[in(0)] v_x: f32;
        #[out(0)] out_color: vec4;
        #[stage(fragment)]
        fn main() {
            let a = [v_x; 4096];
            let b = [a; 4096];
            out_color = vec4(b[0][0], 0.0, 0.0, 1.0);
        }
    "#;
    let err = compile_source("nested_repeat.frag.spesh", repeat_chain, &opts, &EmptyLoader).unwrap_err();
    assert!(
        err.diagnostics.iter().any(|d| d.code == ErrorCode::LimitExceeded),
        "expected LimitExceeded for nested non-const array repeat, got {err}"
    );

    // 2. Non-const array literal repeating a local array variable beyond MAX_ARRAY_LEAF_ELEMS (5 * 4096 > 16384).
    let array_lit = r#"
        #[in(0)] v_x: f32;
        #[out(0)] out_color: vec4;
        #[stage(fragment)]
        fn main() {
            let a = [v_x; 4096];
            let b = [a, a, a, a, a];
            out_color = vec4(b[0][0], 0.0, 0.0, 1.0);
        }
    "#;
    let err = compile_source("nested_lit.frag.spesh", array_lit, &opts, &EmptyLoader).unwrap_err();
    assert!(
        err.diagnostics.iter().any(|d| d.code == ErrorCode::LimitExceeded),
        "expected LimitExceeded for nested non-const array literal, got {err}"
    );

    // 3. Struct containing a large array repeated beyond MAX_ARRAY_LEAF_ELEMS.
    let struct_repeat = r#"
        struct Big { data: [f32; 4096] }
        #[in(0)] v_x: f32;
        #[out(0)] out_color: vec4;
        #[stage(fragment)]
        fn main() {
            let s = Big { data: [v_x; 4096] };
            let arr = [s; 8];
            out_color = vec4(arr[0].data[0], 0.0, 0.0, 1.0);
        }
    "#;
    let err = compile_source("struct_repeat.frag.spesh", struct_repeat, &opts, &EmptyLoader).unwrap_err();
    assert!(
        err.diagnostics.iter().any(|d| d.code == ErrorCode::LimitExceeded),
        "expected LimitExceeded for struct-array repeat, got {err}"
    );
}
