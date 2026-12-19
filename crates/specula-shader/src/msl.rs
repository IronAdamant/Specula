//! Metal Shading Language (MSL 3.x) backend emitter for `.spesh` IR.

use crate::ast::{AssignOp, BinOp, LoopControl, StageKind, UnOp};
use crate::diag::{Diagnostic, ErrorCode, ShaderError, Span};
use crate::ir::{
    IrAtomicOp, IrBuiltin, IrConstInit, IrConstVal, IrExpr, IrExprKind, IrField, IrFunction,
    IrModule, IrStmt,
};
use crate::types::{Scalar, StructLayout, Ty, checked_align_up};
use std::collections::BTreeSet;
use std::fmt::Write;

fn msl_err(msg: impl Into<String>) -> ShaderError {
    ShaderError::single(Diagnostic::new(ErrorCode::MslEmit, Span::synthetic("<msl>"), msg))
}

fn safe_ident(name: &str) -> String {
    const RESERVED: &[&str] = &[
        "INFINITY", "NAN", "SpeculaDescriptors", "_SpeculaCtx", "_SpeculaSampled2D",
        "_SpeculaShadowMap", "_StageIn", "_StageOut", "_ctx", "_desc", "_first", "_frag_coord",
        "_iid", "_in", "_pc", "_pv", "_res", "_spesh_atomic_cas", "_tmp", "_vid", "abs", "acos",
        "alignas", "alignof", "all", "and", "and_eq", "any", "array", "as_type", "asin", "asm",
        "atan", "atan2", "atomic_compare_exchange_weak_explicit", "atomic_fetch_add_explicit",
        "atomic_fetch_max_explicit", "atomic_int", "atomic_uint", "auto", "bitand", "bitor",
        "bool", "bool2", "bool3", "bool4", "break", "case", "catch", "ceil", "char", "char16_t",
        "char32_t", "clamp", "class", "compl", "const", "const_cast", "constant", "constexpr",
        "continue", "cos", "cross", "decltype", "default", "delete", "depth2d_array", "device",
        "dfdx", "dfdy", "discard_fragment", "distance", "do", "dot", "double", "dynamic_cast",
        "else", "enum", "exp", "exp2", "explicit", "export", "extern", "false", "float",
        "float2", "float2x2", "float2x3", "float2x4", "float3", "float3x2", "float3x3",
        "float3x4", "float4", "float4x2", "float4x3", "float4x4", "floor", "fmod", "for",
        "fract", "fragment", "friend", "fwidth", "gather", "get_array_size", "get_height",
        "get_width", "goto", "gradient2d", "half", "half2", "half3", "half4", "if", "inline",
        "int", "int2", "int3", "int4", "kernel", "length", "level", "log", "log2", "long",
        "main0", "matrix", "max", "memory_order_relaxed", "metal", "min", "mix", "mutable",
        "namespace", "new", "noexcept", "normalize", "not", "not_eq", "nullptr", "operator",
        "or", "or_eq", "pack_float_to_snorm2x16", "pack_float_to_snorm4x8",
        "pack_float_to_unorm2x16", "pack_float_to_unorm4x8", "packed_float2", "packed_float3",
        "packed_float4", "packed_int2", "packed_int3", "packed_int4", "packed_uint2",
        "packed_uint3", "packed_uint4", "pow", "private", "protected", "public", "read",
        "reflect", "refract", "register", "reinterpret_cast", "return", "round", "rsqrt",
        "sample", "sample_compare", "sampler", "select", "short", "sign", "signed", "sin",
        "sizeof", "smoothstep", "sqrt", "static", "static_assert", "static_cast", "step",
        "struct", "switch", "tan", "template", "texture2d", "this", "thread", "thread_local",
        "threadgroup", "threadgroup_imageblock", "throw", "transpose", "true", "trunc", "try",
        "typedef", "typeid", "typename", "uchar", "uint", "uint2", "uint3", "uint4", "ulong",
        "union", "unpack_snorm2x16_to_float", "unpack_unorm2x16_to_float", "unsigned", "ushort",
        "using", "vec", "vertex", "virtual", "void", "volatile", "wchar_t", "while", "xor",
        "xor_eq",
    ];
    if RESERVED.contains(&name) {
        format!("_sp_{name}")
    } else {
        name.to_owned()
    }
}

fn local_ident(fn_ref: &IrFunction, idx: u32) -> String {
    let raw = fn_ref.locals.get(idx as usize).map_or("tmp", |l| l.name.as_str());
    format!("_l{idx}_{}", safe_ident(raw))
}

fn param_ident(fn_ref: &IrFunction, idx: u32) -> String {
    let raw = fn_ref.params.get(idx as usize).map_or("p", |p| p.name.as_str());
    safe_ident(raw)
}

fn msl_scalar(s: Scalar) -> &'static str {
    match s {
        Scalar::Bool => "bool",
        Scalar::I32 => "int",
        Scalar::U32 => "uint",
        Scalar::F32 => "float",
    }
}

fn msl_ty(ir: &IrModule, ty: &Ty) -> Result<String, ShaderError> {
    Ok(match ty {
        Ty::Void => "void".into(),
        Ty::Scalar(s) => msl_scalar(*s).into(),
        Ty::Vec { scalar, len } => format!("{}{len}", msl_scalar(*scalar)),
        Ty::Mat { cols, rows } => format!("float{cols}x{rows}"),
        Ty::Array { elem, len } => format!("array<{}, {len}>", msl_ty(ir, elem)?),
        Ty::RuntimeArray { elem } => msl_ty(ir, elem)?,
        Ty::Struct(sid) => {
            let s = ir.structs.get(*sid as usize).ok_or_else(|| msl_err("unknown struct"))?;
            safe_ident(&s.name)
        }
        Ty::BufferPtr(bid) => {
            let b = ir.buffers.get(*bid as usize).ok_or_else(|| msl_err("unknown buffer"))?;
            let qual = if b.readonly { "const device" } else { "device" };
            format!("{qual} {}*", safe_ident(&b.name))
        }
        Ty::Sampler2d => "_SpeculaSampled2D".into(),
        Ty::Sampler2dArrayShadow => "_SpeculaShadowMap".into(),
        Ty::Sampler2dArray => return Err(msl_err("bindless `[sampler2d]` is not a value type")),
    })
}

fn msl_const_val(ir: &IrModule, val: &IrConstVal) -> Result<String, ShaderError> {
    Ok(match val {
        IrConstVal::Bool(b) => if *b { "true" } else { "false" }.into(),
        IrConstVal::I32(v) => {
            if *v == i32::MIN {
                "(-2147483647 - 1)".into()
            } else {
                format!("{v}")
            }
        }
        IrConstVal::U32(v) => format!("{v}u"),
        IrConstVal::F32(v) => {
            if v.is_nan() {
                "NAN".into()
            } else if v.is_infinite() {
                if v.is_sign_negative() { "-INFINITY".into() } else { "INFINITY".into() }
            } else {
                let s = format!("{v:?}");
                if s.contains('.') || s.contains('e') || s.contains('E') {
                    format!("{s}f")
                } else {
                    format!("{s}.0f")
                }
            }
        }
        IrConstVal::Composite(ty, elems) => {
            let mut parts = Vec::with_capacity(elems.len());
            for e in elems {
                parts.push(msl_const_val(ir, e)?);
            }
            match ty {
                Ty::Array { .. } | Ty::Struct(_) => {
                    format!("{}{{ {} }}", msl_ty(ir, ty)?, parts.join(", "))
                }
                _ => format!("{}({})", msl_ty(ir, ty)?, parts.join(", ")),
            }
        }
    })
}

struct MslCtx<'a> {
    ir: &'a IrModule,
    has_bindings: bool,
    has_push: bool,
    has_inputs: bool,
    has_outputs: bool,
    uses_frag_coord: bool,
    uses_vertex_id: bool,
    uses_instance_id: bool,
    needs_ctx: bool,
    fn_needs_ctx: Vec<bool>,
    packed_struct_fields: BTreeSet<(u32, u32)>,
    packed_buffer_fields: BTreeSet<(u32, u32)>,
    packed_push_fields: BTreeSet<u32>,
}

fn is_packed_vec3_field(fields: &[IrField], idx: usize) -> bool {
    let f = &fields[idx];
    matches!(f.ty, Ty::Vec { scalar: Scalar::F32 | Scalar::I32 | Scalar::U32, len: 3 })
        && fields.get(idx + 1).is_some_and(|next| next.offset < f.offset + 16)
}

fn packed_vec3_ty_name(scalar: Scalar) -> &'static str {
    match scalar {
        Scalar::I32 => "packed_int3",
        Scalar::U32 => "packed_uint3",
        _ => "packed_float3",
    }
}

fn metal_ty_metrics(
    ty: &Ty,
    packed_vec3: bool,
    struct_sizes: &std::collections::BTreeMap<u32, (u32, u32)>,
) -> Result<(u32, u32), ShaderError> {
    if packed_vec3 {
        return Ok((12, 16));
    }
    Ok(match ty {
        Ty::Scalar(_) => (4, 4),
        Ty::Vec { len: 2, .. } => (8, 8),
        Ty::Vec { len: 3 | 4, .. } => (16, 16),
        Ty::Mat { cols, rows } => {
            let col_sz = if *rows == 2 { 8 } else { 16 };
            (col_sz * u32::from(*cols), col_sz)
        }
        Ty::BufferPtr(_) => (8, 8),
        Ty::Array { elem, len } => {
            let (es, ea) = metal_ty_metrics(elem, false, struct_sizes)?;
            let stride = checked_align_up(es, ea)
                .ok_or_else(|| msl_err("Metal array element stride overflow"))?;
            let size = stride
                .checked_mul(*len)
                .ok_or_else(|| msl_err("Metal array byte size overflow"))?;
            (size, ea)
        }
        Ty::RuntimeArray { elem } => {
            let (_, ea) = metal_ty_metrics(elem, false, struct_sizes)?;
            (0, ea)
        }
        Ty::Struct(sid) => struct_sizes.get(sid).copied().unwrap_or((4, 4)),
        _ => (4, 4),
    })
}

fn emit_laid_out_fields(
    ir: &IrModule,
    fields: &[IrField],
    layout: Option<&StructLayout>,
    allow_pad: bool,
    packed_set: Option<&mut BTreeSet<u32>>,
    struct_sizes: &std::collections::BTreeMap<u32, (u32, u32)>,
    out: &mut String,
) -> Result<(u32, u32), ShaderError> {
    let mut cursor = 0u32;
    let mut max_align = 1u32;
    let mut packed_local = packed_set;
    let mut pad_idx = 0u32;
    for (i, f) in fields.iter().enumerate() {
        let is_runtime = matches!(f.ty, Ty::RuntimeArray { .. });
        let packed = !is_runtime && layout.is_some() && is_packed_vec3_field(fields, i);
        if packed {
            if let Some(set) = packed_local.as_deref_mut() {
                set.insert(i as u32);
            }
        }
        let (sz, al) = metal_ty_metrics(&f.ty, packed, struct_sizes)?;
        cursor = checked_align_up(cursor, al)
            .ok_or_else(|| msl_err("Metal struct field offset overflow"))?;
        max_align = max_align.max(al);
        if allow_pad && layout.is_some() && f.offset > cursor {
            let gap = f.offset - cursor;
            writeln!(out, "    uchar _pad{pad_idx}[{gap}];").ok();
            pad_idx += 1;
            cursor = f.offset;
        }
        if packed {
            let Ty::Vec { scalar, .. } = f.ty else { unreachable!() };
            writeln!(
                out,
                "    alignas(16) {} {};",
                packed_vec3_ty_name(scalar),
                safe_ident(&f.name)
            )
            .ok();
        } else if is_runtime {
            writeln!(out, "    {} {}[1];", msl_ty(ir, &f.ty)?, safe_ident(&f.name)).ok();
        } else {
            writeln!(out, "    {} {};", msl_ty(ir, &f.ty)?, safe_ident(&f.name)).ok();
        }
        cursor = cursor
            .checked_add(sz)
            .ok_or_else(|| msl_err("Metal struct byte size overflow"))?;
    }
    if allow_pad {
        if let Some(sl) = layout {
            let aligned = checked_align_up(cursor, max_align)
                .ok_or_else(|| msl_err("Metal struct tail alignment overflow"))?;
            if !sl.has_runtime_array && aligned < sl.size {
                let gap = sl.size - cursor;
                writeln!(out, "    uchar _pad_tail[{gap}];").ok();
                cursor = sl.size;
            }
        }
    }
    let total = checked_align_up(cursor, max_align)
        .ok_or_else(|| msl_err("Metal struct total size overflow"))?;
    Ok((total, max_align))
}

fn collect_struct_deps(ty: &Ty, deps: &mut Vec<usize>) {
    match ty {
        Ty::Struct(sid) => deps.push(*sid as usize),
        Ty::Array { elem, .. } | Ty::RuntimeArray { elem } => collect_struct_deps(elem, deps),
        _ => {}
    }
}

fn topo_struct_order(ir: &IrModule) -> Vec<usize> {
    fn visit(idx: usize, ir: &IrModule, state: &mut [u8], order: &mut Vec<usize>) {
        if state[idx] != 0 {
            return;
        }
        state[idx] = 1;
        let mut deps = Vec::new();
        for f in &ir.structs[idx].fields {
            collect_struct_deps(&f.ty, &mut deps);
        }
        for d in deps {
            if d < ir.structs.len() {
                visit(d, ir, state, order);
            }
        }
        state[idx] = 2;
        order.push(idx);
    }
    let mut state = vec![0u8; ir.structs.len()];
    let mut order = Vec::with_capacity(ir.structs.len());
    for i in 0..ir.structs.len() {
        visit(i, ir, &mut state, &mut order);
    }
    order
}

fn collect_const_deps(expr: &IrExpr, deps: &mut Vec<usize>) {
    match &expr.kind {
        IrExprKind::GlobalConst(idx) => deps.push(*idx as usize),
        IrExprKind::Unary { expr: e, .. }
        | IrExprKind::Cast { expr: e, .. }
        | IrExprKind::Swizzle { base: e, .. }
        | IrExprKind::Field { base: e, .. }
        | IrExprKind::BufferField { base: e, .. }
        | IrExprKind::BufferFromUvec2 { expr: e, .. }
        | IrExprKind::PtrToUvec2 { expr: e } => collect_const_deps(e, deps),
        IrExprKind::Binary { lhs, rhs, .. } | IrExprKind::Index { base: lhs, index: rhs, .. } => {
            collect_const_deps(lhs, deps);
            collect_const_deps(rhs, deps);
        }
        IrExprKind::Select { cond, then_val, else_val } => {
            collect_const_deps(cond, deps);
            collect_const_deps(then_val, deps);
            collect_const_deps(else_val, deps);
        }
        IrExprKind::Construct { args, .. }
        | IrExprKind::StructLit { fields: args, .. }
        | IrExprKind::ArrayLit(args)
        | IrExprKind::Builtin { args, .. } => {
            for a in args {
                collect_const_deps(a, deps);
            }
        }
        _ => {}
    }
}

fn topo_const_order(ir: &IrModule) -> Vec<usize> {
    fn visit(
        idx: usize,
        ir: &IrModule,
        state: &mut [u8],
        order: &mut Vec<usize>,
    ) {
        if state[idx] != 0 {
            return;
        }
        state[idx] = 1;
        if let IrConstInit::SpecExpr(e) = &ir.consts[idx].value {
            let mut deps = Vec::new();
            collect_const_deps(e, &mut deps);
            for d in deps {
                if d < ir.consts.len() {
                    visit(d, ir, state, order);
                }
            }
        }
        state[idx] = 2;
        order.push(idx);
    }
    let mut state = vec![0u8; ir.consts.len()];
    let mut order = Vec::with_capacity(ir.consts.len());
    for i in 0..ir.consts.len() {
        visit(i, ir, &mut state, &mut order);
    }
    order
}

fn stmts_use_ctx(stmts: &[IrStmt], flags: &mut (bool, bool, bool, bool)) {
    for s in stmts {
        match s {
            IrStmt::Store { target, value, .. } => {
                scan_ctx_expr(target, flags);
                scan_ctx_expr(value, flags);
            }
            IrStmt::Expr(e) | IrStmt::Return(Some(e)) => scan_ctx_expr(e, flags),
            IrStmt::If { cond, then_body, else_body } => {
                scan_ctx_expr(cond, flags);
                stmts_use_ctx(then_body, flags);
                stmts_use_ctx(else_body, flags);
            }
            IrStmt::Loop { cond, body, step, .. } => {
                if let Some(c) = cond {
                    scan_ctx_expr(c, flags);
                }
                stmts_use_ctx(body, flags);
                stmts_use_ctx(step, flags);
            }
            _ => {}
        }
    }
}

fn scan_ctx_expr(expr: &IrExpr, flags: &mut (bool, bool, bool, bool)) {
    match &expr.kind {
        IrExprKind::FragCoord => flags.0 = true,
        IrExprKind::VertexIndex => flags.1 = true,
        IrExprKind::InstanceIndex => flags.2 = true,
        IrExprKind::Input(_)
        | IrExprKind::Output(_)
        | IrExprKind::Push
        | IrExprKind::PushField { .. }
        | IrExprKind::Binding(_)
        | IrExprKind::SetPosition(_) => flags.3 = true,
        IrExprKind::Unary { expr: e, .. }
        | IrExprKind::Cast { expr: e, .. }
        | IrExprKind::Swizzle { base: e, .. }
        | IrExprKind::Field { base: e, .. }
        | IrExprKind::BufferField { base: e, .. }
        | IrExprKind::BufferFromUvec2 { expr: e, .. }
        | IrExprKind::PtrToUvec2 { expr: e } => scan_ctx_expr(e, flags),
        IrExprKind::Binary { lhs, rhs, .. } | IrExprKind::Index { base: lhs, index: rhs, .. } => {
            scan_ctx_expr(lhs, flags);
            scan_ctx_expr(rhs, flags);
        }
        IrExprKind::Select { cond, then_val, else_val } => {
            scan_ctx_expr(cond, flags);
            scan_ctx_expr(then_val, flags);
            scan_ctx_expr(else_val, flags);
        }
        IrExprKind::Construct { args, .. }
        | IrExprKind::StructLit { fields: args, .. }
        | IrExprKind::ArrayLit(args)
        | IrExprKind::Builtin { args, .. } => {
            for a in args {
                scan_ctx_expr(a, flags);
            }
        }
        IrExprKind::Call { args, .. } => {
            for a in args {
                scan_ctx_expr(&a.expr, flags);
            }
        }
        IrExprKind::Atomic { target, args, .. } => {
            scan_ctx_expr(target, flags);
            for a in args {
                scan_ctx_expr(a, flags);
            }
        }
        _ => {}
    }
}

fn compute_fn_needs_ctx(ir: &IrModule) -> Vec<bool> {
    let mut need = vec![false; ir.functions.len()];
    for (i, f) in ir.functions.iter().enumerate() {
        let mut flags = (false, false, false, false);
        stmts_use_ctx(&f.body, &mut flags);
        need[i] = flags.0 || flags.1 || flags.2 || flags.3;
    }
    loop {
        let mut changed = false;
        for (i, f) in ir.functions.iter().enumerate() {
            if !need[i] && stmts_calls_needy(&f.body, &need) {
                need[i] = true;
                changed = true;
            }
        }
        if !changed {
            break;
        }
    }
    need
}

fn stmts_calls_needy(stmts: &[IrStmt], need: &[bool]) -> bool {
    stmts.iter().any(|s| match s {
        IrStmt::Store { target, value, .. } => {
            expr_calls_needy(target, need) || expr_calls_needy(value, need)
        }
        IrStmt::Expr(e) | IrStmt::Return(Some(e)) => expr_calls_needy(e, need),
        IrStmt::If { cond, then_body, else_body } => {
            expr_calls_needy(cond, need)
                || stmts_calls_needy(then_body, need)
                || stmts_calls_needy(else_body, need)
        }
        IrStmt::Loop { cond, body, step, .. } => {
            cond.as_ref().is_some_and(|c| expr_calls_needy(c, need))
                || stmts_calls_needy(body, need)
                || stmts_calls_needy(step, need)
        }
        _ => false,
    })
}

fn expr_calls_needy(expr: &IrExpr, need: &[bool]) -> bool {
    match &expr.kind {
        IrExprKind::Call { fn_id, args } => {
            need.get(*fn_id as usize).copied().unwrap_or(false)
                || args.iter().any(|a| expr_calls_needy(&a.expr, need))
        }
        IrExprKind::Unary { expr: e, .. }
        | IrExprKind::Cast { expr: e, .. }
        | IrExprKind::Swizzle { base: e, .. }
        | IrExprKind::Field { base: e, .. }
        | IrExprKind::BufferField { base: e, .. }
        | IrExprKind::BufferFromUvec2 { expr: e, .. }
        | IrExprKind::PtrToUvec2 { expr: e }
        | IrExprKind::SetPosition(e) => expr_calls_needy(e, need),
        IrExprKind::Binary { lhs, rhs, .. } | IrExprKind::Index { base: lhs, index: rhs, .. } => {
            expr_calls_needy(lhs, need) || expr_calls_needy(rhs, need)
        }
        IrExprKind::Select { cond, then_val, else_val } => {
            expr_calls_needy(cond, need)
                || expr_calls_needy(then_val, need)
                || expr_calls_needy(else_val, need)
        }
        IrExprKind::Construct { args, .. }
        | IrExprKind::StructLit { fields: args, .. }
        | IrExprKind::ArrayLit(args)
        | IrExprKind::Builtin { args, .. } => args.iter().any(|a| expr_calls_needy(a, need)),
        IrExprKind::Atomic { target, args, .. } => {
            expr_calls_needy(target, need) || args.iter().any(|a| expr_calls_needy(a, need))
        }
        _ => false,
    }
}

/// Emits deterministic Metal 3.x source from a validated [`IrModule`].
pub fn emit_msl(ir: &IrModule) -> Result<String, ShaderError> {
    let mut flags = (false, false, false, false);
    for f in &ir.functions {
        stmts_use_ctx(&f.body, &mut flags);
    }
    let fn_needs_ctx = compute_fn_needs_ctx(ir);
    let has_ctx = fn_needs_ctx.iter().any(|&b| b)
        || ir.stage == StageKind::Vertex
        || !ir.inputs.is_empty()
        || !ir.outputs.is_empty()
        || ir.push.is_some()
        || !ir.bindings.is_empty();
    let mut packed_struct_fields = BTreeSet::new();
    let mut packed_buffer_fields = BTreeSet::new();
    let mut packed_push_fields = BTreeSet::new();
    let mut struct_sizes = std::collections::BTreeMap::new();
    let mut struct_defs_out = String::new();

    for sid in topo_struct_order(ir) {
        let s = &ir.structs[sid];
        writeln!(struct_defs_out, "struct {} {{", safe_ident(&s.name)).ok();
        let mut local_packed = BTreeSet::new();
        let (sz, al) = emit_laid_out_fields(
            ir,
            &s.fields,
            s.layout.as_ref(),
            false,
            Some(&mut local_packed),
            &struct_sizes,
            &mut struct_defs_out,
        )?;
        for fi in local_packed {
            packed_struct_fields.insert((sid as u32, fi));
        }
        struct_sizes.insert(sid as u32, (sz, al));
        writeln!(struct_defs_out, "}};").ok();
        writeln!(struct_defs_out).ok();
    }
    for (bid, b) in ir.buffers.iter().enumerate() {
        writeln!(struct_defs_out, "struct {} {{", safe_ident(&b.name)).ok();
        let mut local_packed = BTreeSet::new();
        let _ = emit_laid_out_fields(
            ir,
            &b.fields,
            Some(&b.layout),
            true,
            Some(&mut local_packed),
            &struct_sizes,
            &mut struct_defs_out,
        )?;
        for fi in local_packed {
            packed_buffer_fields.insert((bid as u32, fi));
        }
        writeln!(struct_defs_out, "}};").ok();
        writeln!(struct_defs_out).ok();
    }
    if let Some(push) = &ir.push {
        writeln!(struct_defs_out, "struct {} {{", safe_ident(&push.name)).ok();
        let _ = emit_laid_out_fields(
            ir,
            &push.fields,
            Some(&push.layout),
            true,
            Some(&mut packed_push_fields),
            &struct_sizes,
            &mut struct_defs_out,
        )?;
        writeln!(struct_defs_out, "}};").ok();
        writeln!(struct_defs_out).ok();
    }

    let ctx = MslCtx {
        ir,
        has_bindings: !ir.bindings.is_empty(),
        has_push: ir.push.is_some(),
        has_inputs: !ir.inputs.is_empty(),
        has_outputs: !ir.outputs.is_empty(),
        uses_frag_coord: flags.0,
        uses_vertex_id: flags.1,
        uses_instance_id: flags.2,
        needs_ctx: has_ctx,
        fn_needs_ctx,
        packed_struct_fields,
        packed_buffer_fields,
        packed_push_fields,
    };

    let mut out = String::new();
    writeln!(out, "#include <metal_stdlib>").ok();
    writeln!(out, "using namespace metal;").ok();
    writeln!(out).ok();

    if !ir.bindings.is_empty() {
        writeln!(out, "struct _SpeculaSampled2D {{ texture2d<float> t; sampler s; }};").ok();
        writeln!(out, "struct _SpeculaShadowMap {{ depth2d_array<float> t; sampler s; }};").ok();
        writeln!(out, "struct SpeculaDescriptors {{").ok();
        writeln!(out, "    depth2d_array<float> shadow_map [[id(0)]];").ok();
        writeln!(out, "    sampler shadow_sampler [[id(1)]];").ok();
        writeln!(out, "    array<texture2d<float>, 4096> textures [[id(2)]];").ok();
        writeln!(out, "    array<sampler, 4096> samplers [[id(4098)]];").ok();
        let mut next_desc_id = 8194u32;
        for b in &ir.bindings {
            if b.ty == Ty::Sampler2d {
                let name = safe_ident(&b.name);
                writeln!(out, "    texture2d<float> {name}_tex [[id({next_desc_id})]];").ok();
                writeln!(out, "    sampler {name}_samp [[id({})]];", next_desc_id + 1).ok();
                next_desc_id += 2;
            }
        }
        writeln!(out, "}};").ok();
        writeln!(out).ok();
    }

    writeln!(
        out,
        "inline uint _spesh_atomic_cas(device atomic_uint* p, uint expected, uint desired) {{"
    )
    .ok();
    writeln!(out, "    uint exp = expected;").ok();
    writeln!(
        out,
        "    atomic_compare_exchange_weak_explicit(p, &exp, desired, memory_order_relaxed, memory_order_relaxed);"
    )
    .ok();
    writeln!(out, "    return exp;").ok();
    writeln!(out, "}}").ok();
    writeln!(
        out,
        "inline int _spesh_atomic_cas(device atomic_int* p, int expected, int desired) {{"
    )
    .ok();
    writeln!(out, "    int exp = expected;").ok();
    writeln!(
        out,
        "    atomic_compare_exchange_weak_explicit(p, &exp, desired, memory_order_relaxed, memory_order_relaxed);"
    )
    .ok();
    writeln!(out, "    return exp;").ok();
    writeln!(out, "}}").ok();
    writeln!(out).ok();

    for s in &ir.structs {
        writeln!(out, "struct {};", safe_ident(&s.name)).ok();
    }
    for b in &ir.buffers {
        writeln!(out, "struct {};", safe_ident(&b.name)).ok();
    }
    if !ir.structs.is_empty() || !ir.buffers.is_empty() {
        writeln!(out).ok();
    }

    out.push_str(&struct_defs_out);

    for sc in &ir.spec_consts {
        writeln!(
            out,
            "constant {} {} [[function_constant({})]];",
            msl_ty(ir, &sc.ty)?,
            safe_ident(&sc.name),
            sc.spec_id
        )
        .ok();
    }
    for ci in topo_const_order(ir) {
        let c = &ir.consts[ci];
        let val_s = match &c.value {
            IrConstInit::Literal(v) => msl_const_val(ir, v)?,
            IrConstInit::SpecExpr(e) => emit_expr_raw(&ctx, None, e)?,
        };
        writeln!(out, "constant {} {} = {val_s};", msl_ty(ir, &c.ty)?, safe_ident(&c.name)).ok();
    }
    if !ir.spec_consts.is_empty() || !ir.consts.is_empty() {
        writeln!(out).ok();
    }

    // Stage I/O structs
    if ctx.has_inputs {
        writeln!(out, "struct _StageIn {{").ok();
        for inp in &ir.inputs {
            let attr = match ir.stage {
                StageKind::Vertex => format!("[[attribute({})]]", inp.location),
                StageKind::Fragment => {
                    let flat = if inp.flat { " [[flat]]" } else { "" };
                    format!("[[user(locn{})]]{flat}", inp.location)
                }
            };
            writeln!(out, "    {} {} {attr};", msl_ty(ir, &inp.ty)?, safe_ident(&inp.name)).ok();
        }
        writeln!(out, "}};").ok();
        writeln!(out).ok();
    }

    let returns_struct = ir.stage == StageKind::Vertex || ctx.has_outputs;
    if returns_struct {
        writeln!(out, "struct _StageOut {{").ok();
        if ir.stage == StageKind::Vertex {
            writeln!(out, "    float4 position [[position]];").ok();
        }
        for out_io in &ir.outputs {
            let attr = match ir.stage {
                StageKind::Vertex => {
                    let flat = if out_io.flat { " [[flat]]" } else { "" };
                    format!("[[user(locn{})]]{flat}", out_io.location)
                }
                StageKind::Fragment => format!("[[color({})]]", out_io.location),
            };
            writeln!(out, "    {} {} {attr};", msl_ty(ir, &out_io.ty)?, safe_ident(&out_io.name)).ok();
        }
        writeln!(out, "}};").ok();
        writeln!(out).ok();
    }

    if ctx.needs_ctx {
        writeln!(out, "struct _SpeculaCtx {{").ok();
        if let Some(push) = &ir.push {
            writeln!(out, "    constant {}& pc;", safe_ident(&push.name)).ok();
        }
        if ctx.has_bindings {
            writeln!(out, "    constant SpeculaDescriptors& desc;").ok();
        }
        if ctx.has_inputs {
            writeln!(out, "    thread const _StageIn& in;").ok();
        }
        if returns_struct {
            writeln!(out, "    _StageOut out;").ok();
        }
        if ctx.uses_frag_coord {
            writeln!(out, "    float4 frag_coord;").ok();
        }
        if ctx.uses_vertex_id {
            writeln!(out, "    int vertex_id;").ok();
        }
        if ctx.uses_instance_id {
            writeln!(out, "    int instance_id;").ok();
        }
        writeln!(out, "}};").ok();
        writeln!(out).ok();
    }

    // Forward declarations for helper functions.
    for (idx, f) in ir.functions.iter().enumerate() {
        if idx as u32 == ir.entry_fn {
            continue;
        }
        emit_fn_sig(&ctx, idx, f, &mut out)?;
        writeln!(out, ";").ok();
    }
    if ir.functions.len() > 1 {
        writeln!(out).ok();
    }

    // Emit helpers then entry point.
    for (idx, f) in ir.functions.iter().enumerate() {
        if idx as u32 == ir.entry_fn {
            continue;
        }
        emit_fn_sig(&ctx, idx, f, &mut out)?;
        writeln!(out, " {{").ok();
        emit_fn_locals(&ctx, f, &mut out)?;
        emit_stmts(&ctx, Some(f), false, returns_struct, &f.body, 1, &mut out)?;
        writeln!(out, "}}").ok();
        writeln!(out).ok();
    }

    // Entry point
    let entry = ir.functions.get(ir.entry_fn as usize).ok_or_else(|| msl_err("invalid entry_fn"))?;
    let stage_kw = match ir.stage {
        StageKind::Vertex => "vertex",
        StageKind::Fragment => "fragment",
    };
    if ir.stage == StageKind::Fragment && ir.early_depth {
        writeln!(out, "[[early_fragment_tests]]").ok();
    }
    let ret_s = if returns_struct { "_StageOut" } else { "void" };
    let mut ep_params = Vec::new();
    if ctx.has_inputs {
        ep_params.push("_StageIn _in [[stage_in]]".to_owned());
    }
    if let Some(push) = &ir.push {
        ep_params.push(format!("constant {}& _pc [[buffer(0)]]", safe_ident(&push.name)));
    }
    if ctx.has_bindings {
        ep_params.push("constant SpeculaDescriptors& _desc [[buffer(1)]]".to_owned());
    }
    if ctx.uses_frag_coord {
        ep_params.push("float4 _frag_coord [[position]]".to_owned());
    }
    if ctx.uses_vertex_id {
        ep_params.push("uint _vid [[vertex_id]]".to_owned());
    }
    if ctx.uses_instance_id {
        ep_params.push("uint _iid [[instance_id]]".to_owned());
    }
    writeln!(out, "{stage_kw} {ret_s} main0({}) {{", ep_params.join(", ")).ok();
    if ctx.needs_ctx {
        let mut init_parts = Vec::new();
        if ctx.has_push {
            init_parts.push("_pc".to_owned());
        }
        if ctx.has_bindings {
            init_parts.push("_desc".to_owned());
        }
        if ctx.has_inputs {
            init_parts.push("_in".to_owned());
        }
        if returns_struct {
            init_parts.push("{}".to_owned());
        }
        if ctx.uses_frag_coord {
            init_parts.push("_frag_coord".to_owned());
        }
        if ctx.uses_vertex_id {
            init_parts.push("int(_vid)".to_owned());
        }
        if ctx.uses_instance_id {
            init_parts.push("int(_iid)".to_owned());
        }
        writeln!(out, "    _SpeculaCtx _ctx = {{ {} }};", init_parts.join(", ")).ok();
    }
    emit_fn_locals(&ctx, entry, &mut out)?;
    emit_stmts(&ctx, Some(entry), true, returns_struct, &entry.body, 1, &mut out)?;
    if ir.stage == StageKind::Vertex {
        writeln!(out, "    _ctx.out.position.y = -_ctx.out.position.y;").ok();
        writeln!(out, "    return _ctx.out;").ok();
    } else if returns_struct {
        writeln!(out, "    return _ctx.out;").ok();
    }
    writeln!(out, "}}").ok();

    Ok(out)
}

fn emit_fn_sig(ctx: &MslCtx<'_>, idx: usize, f: &IrFunction, out: &mut String) -> Result<(), ShaderError> {
    let mut params = Vec::new();
    if ctx.fn_needs_ctx[idx] {
        params.push("thread _SpeculaCtx& _ctx".to_owned());
    }
    for p in &f.params {
        let t = msl_ty(ctx.ir, &p.ty)?;
        if p.is_mut {
            params.push(format!("thread {t}& {}", safe_ident(&p.name)));
        } else {
            params.push(format!("{t} {}", safe_ident(&p.name)));
        }
    }
    write!(out, "{} {}({})", msl_ty(ctx.ir, &f.ret)?, safe_ident(&f.name), params.join(", ")).ok();
    Ok(())
}

fn emit_fn_locals(ctx: &MslCtx<'_>, f: &IrFunction, out: &mut String) -> Result<(), ShaderError> {
    for (i, loc) in f.locals.iter().enumerate() {
        writeln!(out, "    {} {};", msl_ty(ctx.ir, &loc.ty)?, local_ident(f, i as u32)).ok();
    }
    Ok(())
}

fn emit_stmts(
    ctx: &MslCtx<'_>,
    f: Option<&IrFunction>,
    is_entry: bool,
    returns_struct: bool,
    stmts: &[IrStmt],
    indent: usize,
    out: &mut String,
) -> Result<(), ShaderError> {
    let pad = "    ".repeat(indent);
    for stmt in stmts {
        match stmt {
            IrStmt::Store { target, op, value } => {
                let op_s = match op {
                    AssignOp::Assign => "=",
                    AssignOp::Add => "+=",
                    AssignOp::Sub => "-=",
                    AssignOp::Mul => "*=",
                    AssignOp::Div => "/=",
                    AssignOp::Rem => "%=",
                    AssignOp::BitAnd => "&=",
                    AssignOp::BitOr => "|=",
                    AssignOp::BitXor => "^=",
                    AssignOp::Shl => "<<=",
                    AssignOp::Shr => ">>=",
                };
                if let IrExprKind::Swizzle { base, indices } = &target.kind {
                    if is_packed_expr(ctx, base) {
                        let base_lv = emit_lvalue_raw(ctx, f, base)?;
                        let rhs = emit_expr_raw(ctx, f, value)?;
                        let vec_ty = msl_ty(ctx.ir, &base.ty)?;
                        let sw = swizzle_str(indices);
                        if *op == AssignOp::Rem && target.ty.is_float_or_fvec() {
                            writeln!(
                                out,
                                "{pad}{{ auto& _pv = {base_lv}; {vec_ty} _tmp = {vec_ty}(_pv); _tmp.{sw} = fmod(_tmp.{sw}, {rhs}); _pv = _tmp; }}"
                            )
                            .ok();
                        } else {
                            writeln!(
                                out,
                                "{pad}{{ auto& _pv = {base_lv}; {vec_ty} _tmp = {vec_ty}(_pv); _tmp.{sw} {op_s} {rhs}; _pv = _tmp; }}"
                            )
                            .ok();
                        }
                        continue;
                    }
                }
                if *op != AssignOp::Assign && is_packed_expr(ctx, target) {
                    let lhs = emit_lvalue_raw(ctx, f, target)?;
                    let rhs = emit_expr_raw(ctx, f, value)?;
                    let vec_ty = msl_ty(ctx.ir, &target.ty)?;
                    if *op == AssignOp::Rem && target.ty.is_float_or_fvec() {
                        writeln!(
                            out,
                            "{pad}{{ auto& _pv = {lhs}; {vec_ty} _tmp = {vec_ty}(_pv); _tmp = fmod(_tmp, {rhs}); _pv = _tmp; }}"
                        )
                        .ok();
                    } else {
                        writeln!(
                            out,
                            "{pad}{{ auto& _pv = {lhs}; {vec_ty} _tmp = {vec_ty}(_pv); _tmp {op_s} {rhs}; _pv = _tmp; }}"
                        )
                        .ok();
                    }
                    continue;
                }
                let lhs = emit_lvalue_raw(ctx, f, target)?;
                let rhs = emit_expr_raw(ctx, f, value)?;
                if *op == AssignOp::Rem && target.ty.is_float_or_fvec() {
                    writeln!(out, "{pad}{{ auto& _lv = {lhs}; _lv = fmod(_lv, {rhs}); }}").ok();
                } else {
                    writeln!(out, "{pad}{lhs} {op_s} {rhs};").ok();
                }
            }
            IrStmt::Expr(e) => {
                let s = emit_expr_raw(ctx, f, e)?;
                writeln!(out, "{pad}{s};").ok();
            }
            IrStmt::If { cond, then_body, else_body } => {
                let cs = emit_expr_raw(ctx, f, cond)?;
                writeln!(out, "{pad}if ({cs}) {{").ok();
                emit_stmts(ctx, f, is_entry, returns_struct, then_body, indent + 1, out)?;
                if else_body.is_empty() {
                    writeln!(out, "{pad}}}").ok();
                } else {
                    writeln!(out, "{pad}}} else {{").ok();
                    emit_stmts(ctx, f, is_entry, returns_struct, else_body, indent + 1, out)?;
                    writeln!(out, "{pad}}}").ok();
                }
            }
            IrStmt::Loop { cond, body, step, control } => {
                match control {
                    LoopControl::Unroll => writeln!(out, "{pad}// [[unroll]]").ok(),
                    LoopControl::DontUnroll => writeln!(out, "{pad}// [[dont_unroll]]").ok(),
                    LoopControl::None => None,
                };
                if step.is_empty() {
                    if let Some(c) = cond {
                        let cs = emit_expr_raw(ctx, f, c)?;
                        writeln!(out, "{pad}while ({cs}) {{").ok();
                    } else {
                        writeln!(out, "{pad}while (true) {{").ok();
                    }
                    emit_stmts(ctx, f, is_entry, returns_struct, body, indent + 1, out)?;
                    writeln!(out, "{pad}}}").ok();
                } else {
                    writeln!(out, "{pad}for (bool _first = true; ;) {{").ok();
                    writeln!(out, "{pad}    if (!_first) {{").ok();
                    emit_stmts(ctx, f, is_entry, returns_struct, step, indent + 2, out)?;
                    writeln!(out, "{pad}    }}").ok();
                    writeln!(out, "{pad}    _first = false;").ok();
                    if let Some(c) = cond {
                        let cs = emit_expr_raw(ctx, f, c)?;
                        writeln!(out, "{pad}    if (!({cs})) break;").ok();
                    }
                    emit_stmts(ctx, f, is_entry, returns_struct, body, indent + 1, out)?;
                    writeln!(out, "{pad}}}").ok();
                }
            }
            IrStmt::Break => writeln!(out, "{pad}break;").ok().unwrap_or(()),
            IrStmt::Continue => writeln!(out, "{pad}continue;").ok().unwrap_or(()),
            IrStmt::Discard => {
                if !is_entry && f.is_some_and(|fn_ref| fn_ref.ret != Ty::Void) {
                    writeln!(out, "{pad}{{ discard_fragment(); return {{}}; }}").ok();
                } else {
                    writeln!(out, "{pad}discard_fragment();").ok();
                }
            }
            IrStmt::Return(val) => {
                if is_entry {
                    if ctx.ir.stage == StageKind::Vertex {
                        writeln!(out, "{pad}_ctx.out.position.y = -_ctx.out.position.y;").ok();
                    }
                    if returns_struct {
                        writeln!(out, "{pad}return _ctx.out;").ok();
                    } else {
                        writeln!(out, "{pad}return;").ok();
                    }
                } else if let Some(v) = val {
                    let vs = emit_expr_raw(ctx, f, v)?;
                    writeln!(out, "{pad}return {vs};").ok();
                } else {
                    writeln!(out, "{pad}return;").ok();
                }
            }
        }
    }
    Ok(())
}

fn is_packed_expr(ctx: &MslCtx<'_>, expr: &IrExpr) -> bool {
    match &expr.kind {
        IrExprKind::PushField { field_idx } => ctx.packed_push_fields.contains(field_idx),
        IrExprKind::Field { base, field_idx } => {
            matches!(base.ty, Ty::Struct(sid) if ctx.packed_struct_fields.contains(&(sid, *field_idx)))
        }
        IrExprKind::BufferField { buffer_id, field_idx, .. } => {
            ctx.packed_buffer_fields.contains(&(*buffer_id, *field_idx))
        }
        _ => false,
    }
}

fn swizzle_str(indices: &[u8]) -> String {
    indices
        .iter()
        .map(|&i| match i {
            0 => 'x',
            1 => 'y',
            2 => 'z',
            _ => 'w',
        })
        .collect()
}

fn emit_lvalue_raw(
    ctx: &MslCtx<'_>,
    f: Option<&IrFunction>,
    expr: &IrExpr,
) -> Result<String, ShaderError> {
    let ir = ctx.ir;
    Ok(match &expr.kind {
        IrExprKind::Local(idx) => {
            let func = f.ok_or_else(|| msl_err("local outside function"))?;
            local_ident(func, *idx)
        }
        IrExprKind::Param(idx) => {
            let func = f.ok_or_else(|| msl_err("param outside function"))?;
            param_ident(func, *idx)
        }
        IrExprKind::Output(idx) => format!("_ctx.out.{}", safe_ident(&ir.outputs[*idx as usize].name)),
        IrExprKind::PushField { field_idx } => {
            let p = ir.push.as_ref().ok_or_else(|| msl_err("missing push"))?;
            format!("_ctx.pc.{}", safe_ident(&p.fields[*field_idx as usize].name))
        }
        IrExprKind::Swizzle { base, indices } => {
            let bs = emit_lvalue_raw(ctx, f, base)?;
            let sw: String = indices
                .iter()
                .map(|&i| match i {
                    0 => 'x',
                    1 => 'y',
                    2 => 'z',
                    _ => 'w',
                })
                .collect();
            format!("({bs}).{sw}")
        }
        IrExprKind::Field { base, field_idx } => {
            let bs = emit_lvalue_raw(ctx, f, base)?;
            let Ty::Struct(sid) = base.ty else {
                return Err(msl_err("field access on non-struct"));
            };
            let fname = safe_ident(&ir.structs[sid as usize].fields[*field_idx as usize].name);
            format!("({bs}).{fname}")
        }
        IrExprKind::BufferField { base, buffer_id, field_idx } => {
            let bs = emit_expr_raw(ctx, f, base)?;
            let fname = safe_ident(&ir.buffers[*buffer_id as usize].fields[*field_idx as usize].name);
            format!("({bs})->{fname}")
        }
        IrExprKind::Index { base, index, .. } => {
            let bs = emit_lvalue_raw(ctx, f, base)?;
            let is = emit_expr_raw(ctx, f, index)?;
            format!("({bs})[{is}]")
        }
        _ => emit_expr_raw(ctx, f, expr)?,
    })
}

fn emit_expr_raw(
    ctx: &MslCtx<'_>,
    f: Option<&IrFunction>,
    expr: &IrExpr,
) -> Result<String, ShaderError> {
    let ir = ctx.ir;
    Ok(match &expr.kind {
        IrExprKind::Const(v) => msl_const_val(ir, v)?,
        IrExprKind::Local(idx) => {
            let func = f.ok_or_else(|| msl_err("local outside function"))?;
            local_ident(func, *idx)
        }
        IrExprKind::Param(idx) => {
            let func = f.ok_or_else(|| msl_err("param outside function"))?;
            param_ident(func, *idx)
        }
        IrExprKind::SpecConst(idx) => safe_ident(&ir.spec_consts[*idx as usize].name),
        IrExprKind::GlobalConst(idx) => safe_ident(&ir.consts[*idx as usize].name),
        IrExprKind::Input(idx) => format!("_ctx.in.{}", safe_ident(&ir.inputs[*idx as usize].name)),
        IrExprKind::Output(idx) => format!("_ctx.out.{}", safe_ident(&ir.outputs[*idx as usize].name)),
        IrExprKind::Push => "_ctx.pc".into(),
        IrExprKind::PushField { field_idx } => {
            let p = ir.push.as_ref().ok_or_else(|| msl_err("missing push"))?;
            let access = format!("_ctx.pc.{}", safe_ident(&p.fields[*field_idx as usize].name));
            if ctx.packed_push_fields.contains(field_idx) {
                format!("{}({access})", msl_ty(ir, &expr.ty)?)
            } else {
                access
            }
        }
        IrExprKind::Binding(bi) => {
            let b = &ir.bindings[*bi as usize];
            match b.ty {
                Ty::Sampler2dArrayShadow => "_SpeculaShadowMap{ _ctx.desc.shadow_map, _ctx.desc.shadow_sampler }".into(),
                Ty::Sampler2d => {
                    let name = safe_ident(&b.name);
                    format!("_SpeculaSampled2D{{ _ctx.desc.{name}_tex, _ctx.desc.{name}_samp }}")
                }
                _ => safe_ident(&b.name),
            }
        }
        IrExprKind::VertexIndex => "_ctx.vertex_id".into(),
        IrExprKind::InstanceIndex => "_ctx.instance_id".into(),
        IrExprKind::FragCoord => "_ctx.frag_coord".into(),
        IrExprKind::SetPosition(e) => format!("(_ctx.out.position = ({}))", emit_expr_raw(ctx, f, e)?),
        IrExprKind::Unary { op, expr: inner } => {
            let s = emit_expr_raw(ctx, f, inner)?;
            let op_s = match op {
                UnOp::Neg => "-",
                UnOp::Not => "!",
                UnOp::BitNot => "~",
            };
            format!("({op_s}({s}))")
        }
        IrExprKind::Binary { op, lhs, rhs } => {
            let ls = emit_expr_raw(ctx, f, lhs)?;
            let rs = emit_expr_raw(ctx, f, rhs)?;
            if *op == BinOp::Rem && lhs.ty.is_float_or_fvec() {
                return Ok(format!("fmod({ls}, {rs})"));
            }
            if matches!(op, BinOp::Eq | BinOp::Ne) && matches!(lhs.ty, Ty::Vec { .. } | Ty::Mat { .. }) {
                if let Ty::Mat { cols, .. } = lhs.ty {
                    let mty = msl_ty(ir, &lhs.ty)?;
                    let mut checks = Vec::with_capacity(cols as usize);
                    for c in 0..cols {
                        if *op == BinOp::Eq {
                            checks.push(format!("all(_a[{c}] == _b[{c}])"));
                        } else {
                            checks.push(format!("any(_a[{c}] != _b[{c}])"));
                        }
                    }
                    let joiner = if *op == BinOp::Eq { " && " } else { " || " };
                    return Ok(format!(
                        "([&]() {{ {mty} _a = ({ls}); {mty} _b = ({rs}); return ({}); }}())",
                        checks.join(joiner)
                    ));
                }
                let red = if *op == BinOp::Eq { "all" } else { "any" };
                let cmp = if *op == BinOp::Eq { "==" } else { "!=" };
                return Ok(format!("{red}(({ls}) {cmp} ({rs}))"));
            }
            let op_s = match op {
                BinOp::Add => "+",
                BinOp::Sub => "-",
                BinOp::Mul => "*",
                BinOp::Div => "/",
                BinOp::Rem => "%",
                BinOp::BitAnd => "&",
                BinOp::BitOr => "|",
                BinOp::BitXor => "^",
                BinOp::Shl => "<<",
                BinOp::Shr => ">>",
                BinOp::Eq => "==",
                BinOp::Ne => "!=",
                BinOp::Lt => "<",
                BinOp::Le => "<=",
                BinOp::Gt => ">",
                BinOp::Ge => ">=",
                BinOp::And => "&&",
                BinOp::Or => "||",
            };
            format!("(({ls}) {op_s} ({rs}))")
        }
        IrExprKind::Cast { expr: inner, to } => {
            let s = emit_expr_raw(ctx, f, inner)?;
            format!("{}({s})", msl_ty(ir, to)?)
        }
        IrExprKind::Construct { ty, args } => {
            let mut parts = Vec::with_capacity(args.len());
            for a in args {
                parts.push(emit_expr_raw(ctx, f, a)?);
            }
            if matches!(ty, Ty::Mat { .. }) && args.len() == 1 && matches!(args[0].ty, Ty::Mat { .. }) {
                if let (Ty::Mat { cols: tc, rows: tr }, Ty::Mat { cols: sc, rows: sr }) = (ty, &args[0].ty) {
                    let s = &parts[0];
                    let src_ty = msl_ty(ir, &args[0].ty)?;
                    let dst_ty = msl_ty(ir, ty)?;
                    let mut cols_s = Vec::with_capacity(*tc as usize);
                    for c in 0..*tc {
                        let mut rows_s = Vec::with_capacity(*tr as usize);
                        for r in 0..*tr {
                            if c < *sc && r < *sr {
                                rows_s.push(format!("_m[{c}][{r}]"));
                            } else if c == r {
                                rows_s.push("1.0f".to_owned());
                            } else {
                                rows_s.push("0.0f".to_owned());
                            }
                        }
                        cols_s.push(format!("float{tr}({})", rows_s.join(", ")));
                    }
                    return Ok(format!(
                        "([&]() {{ {src_ty} _m = ({s}); return {dst_ty}({}); }}())",
                        cols_s.join(", ")
                    ));
                }
            }
            format!("{}({})", msl_ty(ir, ty)?, parts.join(", "))
        }
        IrExprKind::StructLit { struct_id, fields } => {
            let sname = safe_ident(&ir.structs[*struct_id as usize].name);
            let mut parts = Vec::with_capacity(fields.len());
            for fld in fields {
                parts.push(emit_expr_raw(ctx, f, fld)?);
            }
            format!("{sname}{{ {} }}", parts.join(", "))
        }
        IrExprKind::ArrayLit(elems) => {
            let mut parts = Vec::with_capacity(elems.len());
            for e in elems {
                parts.push(emit_expr_raw(ctx, f, e)?);
            }
            format!("{}{{ {} }}", msl_ty(ir, &expr.ty)?, parts.join(", "))
        }
        IrExprKind::Swizzle { base, indices } => {
            let bs = emit_expr_raw(ctx, f, base)?;
            let sw: String = indices
                .iter()
                .map(|&i| match i {
                    0 => 'x',
                    1 => 'y',
                    2 => 'z',
                    _ => 'w',
                })
                .collect();
            format!("({bs}).{sw}")
        }
        IrExprKind::Field { base, field_idx } => {
            let bs = emit_expr_raw(ctx, f, base)?;
            let Ty::Struct(sid) = base.ty else {
                return Err(msl_err("field access on non-struct"));
            };
            let fname = safe_ident(&ir.structs[sid as usize].fields[*field_idx as usize].name);
            let access = format!("({bs}).{fname}");
            if ctx.packed_struct_fields.contains(&(sid, *field_idx)) {
                format!("{}({access})", msl_ty(ir, &expr.ty)?)
            } else {
                access
            }
        }
        IrExprKind::BufferField { base, buffer_id, field_idx } => {
            let bs = emit_expr_raw(ctx, f, base)?;
            let fname = safe_ident(&ir.buffers[*buffer_id as usize].fields[*field_idx as usize].name);
            let access = format!("({bs})->{fname}");
            if ctx.packed_buffer_fields.contains(&(*buffer_id, *field_idx)) {
                format!("{}({access})", msl_ty(ir, &expr.ty)?)
            } else {
                access
            }
        }
        IrExprKind::Index { base, index, .. } => {
            let is = emit_expr_raw(ctx, f, index)?;
            if base.ty == Ty::Sampler2dArray {
                return Ok(format!(
                    "([&]() {{ auto _idx = ({is}); return _SpeculaSampled2D{{ _ctx.desc.textures[_idx], _ctx.desc.samplers[_idx] }}; }}())"
                ));
            }
            let bs = emit_expr_raw(ctx, f, base)?;
            format!("({bs})[{is}]")
        }
        IrExprKind::Select { cond, then_val, else_val } => {
            let cs = emit_expr_raw(ctx, f, cond)?;
            let ts = emit_expr_raw(ctx, f, then_val)?;
            let es = emit_expr_raw(ctx, f, else_val)?;
            if matches!(expr.ty, Ty::Scalar(_) | Ty::Vec { .. }) {
                // Metal select(false_val, true_val, cond) supports scalars and vectors only.
                format!("select({es}, {ts}, {cs})")
            } else {
                format!("(({cs}) ? ({ts}) : ({es}))")
            }
        }
        IrExprKind::Call { fn_id, args } => {
            let callee = &ir.functions[*fn_id as usize];
            let has_packed_mut = args.iter().any(|a| a.is_mut && is_packed_expr(ctx, &a.expr));
            if has_packed_mut {
                let mut setup = Vec::new();
                let mut writeback = Vec::new();
                let mut call_args = Vec::new();
                if ctx.fn_needs_ctx[*fn_id as usize] {
                    call_args.push("_ctx".to_owned());
                }
                for (i, a) in args.iter().enumerate() {
                    if a.is_mut && is_packed_expr(ctx, &a.expr) {
                        let lv = emit_lvalue_raw(ctx, f, &a.expr)?;
                        let vty = msl_ty(ir, &a.expr.ty)?;
                        let pv = format!("_pv{i}");
                        let mv = format!("_m{i}");
                        setup.push(format!("auto& {pv} = {lv}; {vty} {mv} = {vty}({pv});"));
                        writeback.push(format!("{pv} = {mv};"));
                        call_args.push(mv);
                    } else {
                        call_args.push(emit_expr_raw(ctx, f, &a.expr)?);
                    }
                }
                let call_str = format!("{}({})", safe_ident(&callee.name), call_args.join(", "));
                if expr.ty == Ty::Void {
                    format!(
                        "([&]() {{ {} {call_str}; {} }}())",
                        setup.join(" "),
                        writeback.join(" ")
                    )
                } else {
                    let ret_ty = msl_ty(ir, &expr.ty)?;
                    format!(
                        "([&]() {{ {} {ret_ty} _res = {call_str}; {} return _res; }}())",
                        setup.join(" "),
                        writeback.join(" ")
                    )
                }
            } else {
                let mut parts = Vec::new();
                if ctx.fn_needs_ctx[*fn_id as usize] {
                    parts.push("_ctx".to_owned());
                }
                for a in args {
                    parts.push(emit_expr_raw(ctx, f, &a.expr)?);
                }
                format!("{}({})", safe_ident(&callee.name), parts.join(", "))
            }
        }
        IrExprKind::Builtin { op, args } => emit_msl_builtin(ctx, f, *op, args)?,
        IrExprKind::BufferFromUvec2 { expr: inner, .. } => {
            let s = emit_expr_raw(ctx, f, inner)?;
            format!("reinterpret_cast<{}>(as_type<ulong>({s}))", msl_ty(ir, &expr.ty)?)
        }
        IrExprKind::PtrToUvec2 { expr: inner } => {
            let s = emit_expr_raw(ctx, f, inner)?;
            format!("as_type<uint2>(reinterpret_cast<ulong>({s}))")
        }
        IrExprKind::Atomic { op, target, args } => {
            let ts = emit_lvalue_raw(ctx, f, target)?;
            let ptr = if target.ty == Ty::Scalar(Scalar::I32) {
                format!("reinterpret_cast<device atomic_int*>(&({ts}))")
            } else {
                format!("reinterpret_cast<device atomic_uint*>(&({ts}))")
            };
            match op {
                IrAtomicOp::Add => {
                    let v = emit_expr_raw(ctx, f, &args[0])?;
                    format!("atomic_fetch_add_explicit({ptr}, {v}, memory_order_relaxed)")
                }
                IrAtomicOp::Max => {
                    let v = emit_expr_raw(ctx, f, &args[0])?;
                    format!("atomic_fetch_max_explicit({ptr}, {v}, memory_order_relaxed)")
                }
                IrAtomicOp::CompareExchange => {
                    let exp = emit_expr_raw(ctx, f, &args[0])?;
                    let des = emit_expr_raw(ctx, f, &args[1])?;
                    format!("_spesh_atomic_cas({ptr}, {exp}, {des})")
                }
            }
        }
    })
}

fn msl_component(expr: &IrExpr) -> &'static str {
    let idx = match &expr.kind {
        IrExprKind::Const(IrConstVal::I32(v)) => *v as u32,
        IrExprKind::Const(IrConstVal::U32(v)) => *v,
        _ => 0,
    };
    match idx {
        0 => "component::x",
        1 => "component::y",
        2 => "component::z",
        _ => "component::w",
    }
}

fn emit_msl_builtin(
    ctx: &MslCtx<'_>,
    f: Option<&IrFunction>,
    op: IrBuiltin,
    args: &[IrExpr],
) -> Result<String, ShaderError> {
    let mut a = Vec::with_capacity(args.len());
    for arg in args {
        a.push(emit_expr_raw(ctx, f, arg)?);
    }
    Ok(match op {
        IrBuiltin::Abs => format!("abs({})", a[0]),
        IrBuiltin::Sign => {
            if args[0].ty.is_int_scalar_or_vec() {
                let ty = msl_ty(ctx.ir, &args[0].ty)?;
                format!(
                    "([&]() {{ {ty} _a = ({0}); return select(select({ty}(0), {ty}(1), _a > 0), {ty}(-1), _a < 0); }}())",
                    a[0]
                )
            } else {
                format!("sign({})", a[0])
            }
        }
        IrBuiltin::Floor => format!("floor({})", a[0]),
        IrBuiltin::Ceil => format!("ceil({})", a[0]),
        IrBuiltin::Round => format!("round({})", a[0]),
        IrBuiltin::Trunc => format!("trunc({})", a[0]),
        IrBuiltin::Fract => format!("fract({})", a[0]),
        IrBuiltin::Min => format!("min({}, {})", a[0], a[1]),
        IrBuiltin::Max => format!("max({}, {})", a[0], a[1]),
        IrBuiltin::Clamp => format!("clamp({}, {}, {})", a[0], a[1], a[2]),
        IrBuiltin::Mix => {
            if args[2].ty.is_bool_scalar_or_vec() {
                format!("select({}, {}, {})", a[0], a[1], a[2])
            } else {
                format!("mix({}, {}, {})", a[0], a[1], a[2])
            }
        }
        IrBuiltin::Step => format!("step({}, {})", a[0], a[1]),
        IrBuiltin::Smoothstep => format!("smoothstep({}, {}, {})", a[0], a[1], a[2]),
        IrBuiltin::Sqrt => format!("sqrt({})", a[0]),
        IrBuiltin::InverseSqrt => format!("rsqrt({})", a[0]),
        IrBuiltin::Exp => format!("exp({})", a[0]),
        IrBuiltin::Exp2 => format!("exp2({})", a[0]),
        IrBuiltin::Log => format!("log({})", a[0]),
        IrBuiltin::Log2 => format!("log2({})", a[0]),
        IrBuiltin::Pow => format!("pow({}, {})", a[0], a[1]),
        IrBuiltin::Sin => format!("sin({})", a[0]),
        IrBuiltin::Cos => format!("cos({})", a[0]),
        IrBuiltin::Tan => format!("tan({})", a[0]),
        IrBuiltin::Asin => format!("asin({})", a[0]),
        IrBuiltin::Acos => format!("acos({})", a[0]),
        IrBuiltin::Atan => format!("atan({})", a[0]),
        IrBuiltin::Atan2 => format!("atan2({}, {})", a[0], a[1]),
        IrBuiltin::Length => {
            if args[0].ty == Ty::Scalar(Scalar::F32) {
                format!("abs({})", a[0])
            } else {
                format!("length({})", a[0])
            }
        }
        IrBuiltin::Distance => {
            if args[0].ty == Ty::Scalar(Scalar::F32) {
                format!("abs(({}) - ({}))", a[0], a[1])
            } else {
                format!("distance({}, {})", a[0], a[1])
            }
        }
        IrBuiltin::Dot => {
            if args[0].ty == Ty::Scalar(Scalar::F32) {
                format!("(({}) * ({}))", a[0], a[1])
            } else {
                format!("dot({}, {})", a[0], a[1])
            }
        }
        IrBuiltin::Cross => format!("cross({}, {})", a[0], a[1]),
        IrBuiltin::Normalize => {
            if args[0].ty == Ty::Scalar(Scalar::F32) {
                format!("([&]() {{ float _a = ({}); return _a / abs(_a); }}())", a[0])
            } else {
                format!("normalize({})", a[0])
            }
        }
        IrBuiltin::Reflect => {
            if args[0].ty == Ty::Scalar(Scalar::F32) {
                format!(
                    "([&]() {{ float _i = ({0}); float _n = ({1}); return _i - 2.0f * (_n * _i) * _n; }}())",
                    a[0], a[1]
                )
            } else {
                format!("reflect({}, {})", a[0], a[1])
            }
        }
        IrBuiltin::Refract => {
            if args[0].ty == Ty::Scalar(Scalar::F32) {
                format!(
                    "([&]() {{ float _i = ({0}); float _n = ({1}); float _eta = ({2}); float _d = _n * _i; float _k = 1.0f - _eta * _eta * (1.0f - _d * _d); return (_k < 0.0f) ? 0.0f : (_eta * _i - (_eta * _d + sqrt(_k)) * _n); }}())",
                    a[0], a[1], a[2]
                )
            } else {
                format!("refract({}, {}, {})", a[0], a[1], a[2])
            }
        }
        IrBuiltin::Transpose => format!("transpose({})", a[0]),
        IrBuiltin::LessThan => format!("(({}) < ({}))", a[0], a[1]),
        IrBuiltin::LessThanEqual => format!("(({}) <= ({}))", a[0], a[1]),
        IrBuiltin::GreaterThan => format!("(({}) > ({}))", a[0], a[1]),
        IrBuiltin::GreaterThanEqual => format!("(({}) >= ({}))", a[0], a[1]),
        IrBuiltin::Equal => format!("(({}) == ({}))", a[0], a[1]),
        IrBuiltin::NotEqual => format!("(({}) != ({}))", a[0], a[1]),
        IrBuiltin::All => format!("all({})", a[0]),
        IrBuiltin::Any => format!("any({})", a[0]),
        IrBuiltin::Not => format!("(!({}))", a[0]),
        IrBuiltin::Dfdx => format!("dfdx({})", a[0]),
        IrBuiltin::Dfdy => format!("dfdy({})", a[0]),
        IrBuiltin::Fwidth => format!("fwidth({})", a[0]),
        IrBuiltin::BitcastF32 => format!("as_type<float>({})", a[0]),
        IrBuiltin::BitcastU32 => format!("as_type<uint>({})", a[0]),
        IrBuiltin::BitcastVec4 => format!("as_type<float4>({})", a[0]),
        IrBuiltin::UnpackHalf2x16 => format!("float2(as_type<half2>({}))", a[0]),
        IrBuiltin::Mod => {
            let ty = msl_ty(ctx.ir, &args[0].ty)?;
            format!(
                "([&]() {{ {ty} _a = ({0}); {ty} _b = ({1}); return _a - _b * floor(_a / _b); }}())",
                a[0], a[1]
            )
        }
        IrBuiltin::Sample => format!(
            "([&]() {{ _SpeculaSampled2D _s = ({0}); return _s.t.sample(_s.s, {1}); }}())",
            a[0], a[1]
        ),
        IrBuiltin::SampleLod => format!(
            "([&]() {{ _SpeculaSampled2D _s = ({0}); return _s.t.sample(_s.s, {1}, level({2})); }}())",
            a[0], a[1], a[2]
        ),
        IrBuiltin::SampleGrad => format!(
            "([&]() {{ _SpeculaSampled2D _s = ({0}); return _s.t.sample(_s.s, {1}, gradient2d({2}, {3})); }}())",
            a[0], a[1], a[2], a[3]
        ),
        IrBuiltin::SampleShadow => format!(
            "([&]() {{ _SpeculaShadowMap _s = ({0}); float4 _c = ({1}); return _s.t.sample_compare(_s.s, _c.xy, uint(_c.z), _c.w); }}())",
            a[0], a[1]
        ),
        IrBuiltin::Gather => format!(
            "([&]() {{ _SpeculaSampled2D _s = ({0}); return _s.t.gather(_s.s, {1}, int2(0), {2}); }}())",
            a[0],
            a[1],
            msl_component(&args[2])
        ),
        IrBuiltin::GatherOffset => format!(
            "([&]() {{ _SpeculaSampled2D _s = ({0}); return _s.t.gather(_s.s, {1}, {2}, {3}); }}())",
            a[0],
            a[1],
            a[2],
            msl_component(&args[3])
        ),
        IrBuiltin::TexelFetch => format!("({}).t.read(uint2({}), uint({}))", a[0], a[1], a[2]),
        IrBuiltin::TextureSize => match args[0].ty {
            Ty::Sampler2d => format!(
                "([&]() {{ _SpeculaSampled2D _s = ({0}); uint _lod = uint({1}); return int2(_s.t.get_width(_lod), _s.t.get_height(_lod)); }}())",
                a[0], a[1]
            ),
            Ty::Sampler2dArrayShadow => format!(
                "([&]() {{ _SpeculaShadowMap _s = ({0}); uint _lod = uint({1}); return int3(_s.t.get_width(_lod), _s.t.get_height(_lod), _s.t.get_array_size()); }}())",
                a[0], a[1]
            ),
            _ => return Err(msl_err(format!("texture_size unsupported on `{}`", args[0].ty))),
        },
    })
}

#[cfg(test)]
mod tests {
    use crate::resolve::EmptyLoader;
    use crate::{CompileOptions, compile_source};

    #[test]
    fn emits_msl_vertex_and_fragment_contracts() {
        let vert_src = r#"
            #[buffer(readonly, align = 16)]
            struct Frame { vp: mat4 }
            #[push]
            struct Push { frame: Frame, early: u32 }
            #[in(0)] in_pos: vec3;
            #[out(0)] #[flat] v_id: u32;
            #[stage(vertex)]
            fn main() {
                v_id = u32(vertex_index() + instance_index());
                set_position(pc.frame.vp * vec4(in_pos, 1.0));
                if pc.early != 0u {
                    return;
                }
            }
        "#;
        let opts = CompileOptions { emit_msl: true, ..CompileOptions::default() };
        let v = compile_source("v.vert.spesh", vert_src, &opts, &EmptyLoader).unwrap();
        let msl = v.msl.as_deref().unwrap();
        assert!(msl.starts_with("#include <metal_stdlib>\nusing namespace metal;"));
        assert!(msl.contains("const device Frame* frame;"));
        assert!(msl.contains("[[buffer(0)]]"));
        assert!(msl.contains("[[flat]]"));
        assert!(msl.matches("_ctx.out.position.y = -_ctx.out.position.y;").count() >= 2);
        assert!(msl.contains("return _ctx.out;"));

        let frag_src = r#"
            #[buffer(align = 4)]
            struct Stats { v: [u32] }
            #[buffer(readonly, align = 4)]
            struct GlyphWords { words: [u32] }
            #[spec(0)] const FEATURES: u32 = 0u;
            const HAS_A: bool = (FEATURES & 1u) != 0u;
            #[binding(0, 0)] uniform shadow_map: sampler2d_array_shadow;
            #[binding(0, 1)] uniform textures: [sampler2d];
            #[push]
            struct Push { stats: Stats, src: u32, glyph: uvec2 }
            #[in(0)] v_uv: vec2;
            #[out(0)] out_color: vec4;
            #[stage(fragment, early_depth)]
            fn main() {
                let mut uninit: f32;
                uninit = 1.0;
                if !HAS_A && v_uv.x < 0.0 {
                    discard;
                }
                let g: vec4 = gather_offset(textures[nonuniform(pc.src)], v_uv, ivec2(-1, -1), 3);
                let q: vec2 = mod(v_uv, vec2(0.5));
                let gw: GlyphWords = GlyphWords::from_uvec2(pc.glyph);
                let _p: uvec2 = ptr_to_uvec2(gw);
                let _a: u32 = atomic_add(&mut pc.stats.v[0u], 1u);
                let _c: u32 = atomic_cas(&mut pc.stats.v[0u], 0u, 1u);
                let s: vec2 = select(v_uv.x > 0.5, q, vec2(0.0));
                out_color = vec4(g.w + dfdx(s.x) + dfdy(s.y) + fwidth(uninit), 0.0, 0.0, 1.0);
                if g.x > 2.0 {
                    return;
                }
            }
        "#;
        let f = compile_source("f.frag.spesh", frag_src, &opts, &EmptyLoader).unwrap();
        let f_msl = f.msl.as_deref().unwrap();
        assert!(f_msl.contains("[[early_fragment_tests]]"));
        assert!(f_msl.contains("SpeculaDescriptors"));
        assert!(f_msl.contains("[[buffer(1)]]"));
        assert!(f_msl.contains("[[function_constant(0)]]"));
        assert!(f_msl.contains("discard_fragment();"));
        assert!(f_msl.contains("floor("));
        assert!(!f_msl.contains("fmod("));
        assert!(f_msl.contains("gather("));
        assert!(f_msl.contains("component::w"));
        assert!(f_msl.contains("as_type<ulong>"));
        assert!(f_msl.contains("reinterpret_cast<"));
        assert!(f_msl.contains("atomic_fetch_add_explicit"));
        assert!(f_msl.contains("_spesh_atomic_cas"));
        assert!(f_msl.contains("memory_order_relaxed"));
        assert!(f_msl.contains("dfdx("));
        assert!(f_msl.contains("dfdy("));
        assert!(f_msl.contains("fwidth("));
        assert!(f_msl.contains("return _ctx.out;"));
        // Deterministic emission
        let f2 = compile_source("f.frag.spesh", frag_src, &opts, &EmptyLoader).unwrap();
        assert_eq!(f.msl, f2.msl);

        // Round 1 review fixes:
        // 1. Subscripted const arrays + struct consts + reserved Metal/C++ idents + std430 packed vec3
        // 2. Select on structs + non-void helper discard + topological spec-derived consts
        let edge_src = r#"
            struct Pair { a: vec3, b: f32 }
            const PAIR_C: Pair = Pair { a: vec3(1.0, 2.0, 3.0), b: 4.0 };
            const ARR_C: [u32; 4] = [10u, 20u, 30u, 40u];
            #[spec(0)] const FEATURES: u32 = 0u;
            const DERIVED_B: bool = DERIVED_A && ((FEATURES & 2u) != 0u);
            const DERIVED_A: bool = (FEATURES & 1u) != 0u;
            #[push] struct Push { pos: vec3, scale: f32, half: u32 }
            #[out(0)] out_color: vec4;
            fn helper_discard(flag: bool) -> Pair {
                if flag { discard; }
                return PAIR_C;
            }
            #[stage(fragment)]
            fn main() {
                let p0: Pair = helper_discard(DERIVED_B && (pc.half == 0u));
                let p1: Pair = select(pc.scale > 0.5, p0, PAIR_C);
                let idx: u32 = ARR_C[pc.half & 3u];
                let d: f32 = dot(pc.pos, p1.a);
                out_color = vec4(d + p1.b, f32(idx), 0.0, 1.0);
            }
        "#;
        let e = compile_source("edge.frag.spesh", edge_src, &opts, &EmptyLoader).unwrap();
        let e_msl = e.msl.as_deref().unwrap();
        assert!(e_msl.contains("array<uint, 4>{ 10u, 20u, 30u, 40u }"));
        assert!(e_msl.contains("Pair{ float3(1.0f, 2.0f, 3.0f), 4.0f }"));
        assert!(e_msl.contains("_sp_half"));
        assert!(e_msl.contains("alignas(16) packed_float3 a;"));
        assert!(e_msl.contains("alignas(16) packed_float3 pos;"));
        assert!(e_msl.contains("{ discard_fragment(); return {}; }"));
        assert!(e_msl.contains(") : (Pair{ float3(1.0f, 2.0f, 3.0f), 4.0f })"));
        let pos_a = e_msl.find("constant bool DERIVED_A").unwrap();
        let pos_b = e_msl.find("constant bool DERIVED_B").unwrap();
        assert!(pos_a < pos_b, "DERIVED_A must precede DERIVED_B in MSL output");

        // Round 2 review fixes:
        // 1. Packed vec3 swizzle assignment, compound assignment, and &mut call arguments
        // 2. Reserved Metal stdlib / internal names (`main0`, `select`, `rsqrt`, `_ctx`)
        let r2_src = r#"
            struct PackedBox { v: vec3, tail: f32 }
            #[buffer(align = 16)]
            struct RwBuf { v: vec3, tail: f32 }
            #[push] struct Push { b: RwBuf }
            #[out(0)] out_color: vec4;
            fn bump(v: &mut vec3) -> f32 {
                v += vec3(1.0, 2.0, 3.0);
                return v.x;
            }
            fn main0(select: f32, rsqrt: f32, _ctx: u32) -> f32 {
                return select + rsqrt + f32(_ctx);
            }
            #[stage(fragment)]
            fn main() {
                let mut s: PackedBox = PackedBox { v: vec3(1.0, 2.0, 3.0), tail: 4.0 };
                s.v.xy = vec2(5.0, 6.0);
                s.v += vec3(0.5);
                let r1: f32 = bump(&mut s.v);
                pc.b.v.yz = vec2(7.0, 8.0);
                pc.b.v *= vec3(2.0);
                out_color = vec4(r1 + main0(1.0, 2.0, 3u), s.v.x, pc.b.v.z, 1.0);
            }
        "#;
        let r2 = compile_source("r2.frag.spesh", r2_src, &opts, &EmptyLoader).unwrap();
        let r2_msl = r2.msl.as_deref().unwrap();
        assert!(r2_msl.contains("float _sp_main0(float _sp_select, float _sp_rsqrt, uint _sp__ctx)"));
        assert!(r2_msl.contains("_tmp.xy = float2(5.0f, 6.0f); _pv = _tmp;"));
        assert!(r2_msl.contains("_tmp += float3(0.5f, 0.5f, 0.5f); _pv = _tmp;"));
        assert!(r2_msl.contains("_tmp.yz = float2(7.0f, 8.0f); _pv = _tmp;"));
        assert!(r2_msl.contains("_tmp *= float3(2.0f, 2.0f, 2.0f); _pv = _tmp;"));
        assert!(r2_msl.contains("([&]() { auto& _pv0 ="));
        assert!(r2_msl.contains("float3 _m0 = float3(_pv0);"));
        assert!(r2_msl.contains("_pv0 = _m0; return _res; }())"));
    }
}

