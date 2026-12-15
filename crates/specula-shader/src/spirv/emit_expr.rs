//! SPIR-V expression, swizzle, unary, and binary lowering.

use crate::ast::{BinOp, UnOp};
use crate::diag::ShaderError;
use crate::ir::{IrAtomicOp, IrExpr, IrExprKind};
use crate::spirv::FnBuilder;
use crate::spirv::constants::*;
use crate::spirv::emit::{PtrTarget, is_param_mut, load_ptr, store_ptr, try_emit_ptr, try_emit_ptr_safe};
use crate::spirv::emit_builtins::{emit_builtin, emit_cast, emit_construct};
use crate::spirv::types::{encode_inst, spirv_err};
use crate::types::{Scalar, Ty};

pub(crate) fn emit_expr(fb: &mut FnBuilder<'_, '_>, expr: &IrExpr) -> Result<u32, ShaderError> {
    match &expr.kind {
        IrExprKind::Const(v) => fb.ctx.emit_const_val(v),
        IrExprKind::SpecConst(idx) => fb
            .ctx
            .spec_const_ids
            .get(*idx as usize)
            .copied()
            .ok_or_else(|| spirv_err(format!("unknown spec_const {idx}"))),
        IrExprKind::GlobalConst(idx) => fb.ctx.emit_global_const(*idx),
        IrExprKind::Local(_)
        | IrExprKind::Input(_)
        | IrExprKind::Output(_)
        | IrExprKind::PushField { .. }
        | IrExprKind::BufferField { .. } => {
            let pt = try_emit_ptr_safe(fb, expr)?
                .ok_or_else(|| spirv_err("expected addressable storage expression"))?;
            load_ptr(fb, &pt)
        }
        IrExprKind::Param(idx) => {
            let pid = fb.param_ids[*idx as usize];
            if is_param_mut(fb, pid) {
                let ty_id = fb.ctx.value_ty(&expr.ty)?;
                Ok(fb.emit_val(OP_LOAD, ty_id, &[pid]))
            } else {
                Ok(pid)
            }
        }
        IrExprKind::Push => Err(spirv_err("push constant block cannot be loaded as a whole value")),
        IrExprKind::Binding(bi) => {
            let bvar = *fb
                .module_vars
                .binding_vars
                .get(*bi as usize)
                .ok_or_else(|| spirv_err(format!("unknown binding {bi}")))?;
            let ty_id = fb.ctx.value_ty(&expr.ty)?;
            Ok(fb.emit_val(OP_LOAD, ty_id, &[bvar]))
        }
        IrExprKind::VertexIndex => {
            let vid = fb
                .module_vars
                .gl_vertex_index
                .ok_or_else(|| spirv_err("missing gl_VertexIndex"))?;
            let ty_id = fb.ctx.i32_ty();
            Ok(fb.emit_val(OP_LOAD, ty_id, &[vid]))
        }
        IrExprKind::InstanceIndex => {
            let vid = fb
                .module_vars
                .gl_instance_index
                .ok_or_else(|| spirv_err("missing gl_InstanceIndex"))?;
            let ty_id = fb.ctx.i32_ty();
            Ok(fb.emit_val(OP_LOAD, ty_id, &[vid]))
        }
        IrExprKind::FragCoord => {
            let vid = fb
                .module_vars
                .gl_frag_coord
                .ok_or_else(|| spirv_err("missing gl_FragCoord"))?;
            let ty_id = fb.ctx.vec_ty(Scalar::F32, 4);
            Ok(fb.emit_val(OP_LOAD, ty_id, &[vid]))
        }
        IrExprKind::SetPosition(inner) => {
            let pos = emit_expr(fb, inner)?;
            let gl_pos = fb
                .module_vars
                .gl_position
                .ok_or_else(|| spirv_err("missing gl_Position"))?;
            fb.emit(encode_inst(OP_STORE, &[gl_pos, pos]));
            Ok(pos)
        }
        IrExprKind::Unary { op, expr: inner } => emit_unary(fb, *op, inner, &expr.ty),
        IrExprKind::Binary { op: BinOp::And, lhs, rhs } if lhs.ty == Ty::Scalar(Scalar::Bool) => {
            emit_short_circuit(fb, true, lhs, rhs)
        }
        IrExprKind::Binary { op: BinOp::Or, lhs, rhs } if lhs.ty == Ty::Scalar(Scalar::Bool) => {
            emit_short_circuit(fb, false, lhs, rhs)
        }
        IrExprKind::Binary { op, lhs, rhs } => {
            let lval = emit_expr(fb, lhs)?;
            let rval = emit_expr(fb, rhs)?;
            emit_binary(fb, *op, &expr.ty, lval, &lhs.ty, rval, &rhs.ty)
        }
        IrExprKind::Cast { expr: inner, to } => emit_cast(fb, inner, to),
        IrExprKind::Construct { ty, args } => emit_construct(fb, ty, args),
        IrExprKind::StructLit { fields, .. } => {
            let ty_id = fb.ctx.value_ty(&expr.ty)?;
            let mut ids = Vec::with_capacity(fields.len());
            for f in fields {
                ids.push(emit_expr(fb, f)?);
            }
            Ok(fb.emit_val(OP_COMPOSITE_CONSTRUCT, ty_id, &ids))
        }
        IrExprKind::ArrayLit(elems) => {
            let ty_id = fb.ctx.value_ty(&expr.ty)?;
            let mut ids = Vec::with_capacity(elems.len());
            for e in elems {
                ids.push(emit_expr(fb, e)?);
            }
            Ok(fb.emit_val(OP_COMPOSITE_CONSTRUCT, ty_id, &ids))
        }
        IrExprKind::Swizzle { base, indices } => {
            let bval = emit_expr(fb, base)?;
            apply_swizzle(fb, bval, &expr.ty, indices)
        }
        IrExprKind::Field { base, field_idx } => {
            if let Some(pt) = try_emit_ptr_safe(fb, expr)? {
                return load_ptr(fb, &pt);
            }
            let bval = emit_expr(fb, base)?;
            let ty_id = fb.ctx.value_ty(&expr.ty)?;
            Ok(fb.emit_val(OP_COMPOSITE_EXTRACT, ty_id, &[bval, *field_idx]))
        }
        IrExprKind::Index { base, index, .. } => {
            if let Some(pt) = try_emit_ptr_safe(fb, expr)? {
                return load_ptr(fb, &pt);
            }
            let bval = emit_expr(fb, base)?;
            let idx_id = emit_expr(fb, index)?;
            let ty_id = fb.ctx.value_ty(&expr.ty)?;
            match &base.ty {
                Ty::Vec { .. } => Ok(fb.emit_val(OP_VECTOR_EXTRACT_DYNAMIC, ty_id, &[bval, idx_id])),
                Ty::Array { .. } | Ty::Mat { .. } => {
                    let base_ty_id = fb.ctx.value_ty(&base.ty)?;
                    let tmp_var = fb.alloc_local_var(base_ty_id);
                    fb.emit(encode_inst(OP_STORE, &[tmp_var, bval]));
                    let elem_ptr_ty = fb.ctx.ptr_ty(SC_FUNCTION, ty_id);
                    let elem_ptr = fb.emit_val(OP_ACCESS_CHAIN, elem_ptr_ty, &[tmp_var, idx_id]);
                    Ok(fb.emit_val(OP_LOAD, ty_id, &[elem_ptr]))
                }
                _ => Err(spirv_err(format!("cannot index `{}`", base.ty))),
            }
        }
        IrExprKind::Select { cond, then_val, else_val } => {
            let cid = emit_expr(fb, cond)?;
            let tid = emit_expr(fb, then_val)?;
            let eid = emit_expr(fb, else_val)?;
            let ty_id = fb.ctx.value_ty(&expr.ty)?;
            Ok(fb.emit_val(OP_SELECT, ty_id, &[cid, tid, eid]))
        }
        IrExprKind::Call { fn_id, args } => {
            let target_fid = *fb
                .fn_ids
                .get(*fn_id as usize)
                .ok_or_else(|| spirv_err(format!("unknown fn_id {fn_id}")))?;
            let ret_ty_id = fb.ctx.value_ty(&expr.ty)?;
            let mut call_ops = vec![target_fid];
            let mut copy_backs: Vec<(u32, PtrTarget)> = Vec::new();
            for a in args {
                if a.is_mut {
                    if let Some(pt) = try_emit_ptr_safe(fb, &a.expr)? {
                        if pt.storage_class == SC_FUNCTION {
                            call_ops.push(pt.ptr_id);
                        } else {
                            let val_ty_id = fb.ctx.value_ty(&pt.pointee_ty)?;
                            let tmp = fb.alloc_local_var(val_ty_id);
                            let cur = load_ptr(fb, &pt)?;
                            fb.emit(encode_inst(OP_STORE, &[tmp, cur]));
                            call_ops.push(tmp);
                            copy_backs.push((tmp, pt));
                        }
                    } else {
                        return Err(spirv_err("`&mut` argument is not an addressable lvalue"));
                    }
                } else {
                    call_ops.push(emit_expr(fb, &a.expr)?);
                }
            }
            let res = fb.emit_val(OP_FUNCTION_CALL, ret_ty_id, &call_ops);
            for (tmp, pt) in copy_backs {
                let val_ty_id = fb.ctx.value_ty(&pt.pointee_ty)?;
                let updated = fb.emit_val(OP_LOAD, val_ty_id, &[tmp]);
                store_ptr(fb, &pt, updated)?;
            }
            Ok(res)
        }
        IrExprKind::Builtin { op, args } => emit_builtin(fb, *op, args, &expr.ty),
        IrExprKind::BufferFromUvec2 { expr: inner, .. } => {
            let u2 = emit_expr(fb, inner)?;
            let ptr_ty = fb.ctx.value_ty(&expr.ty)?;
            Ok(fb.emit_val(OP_BITCAST, ptr_ty, &[u2]))
        }
        IrExprKind::PtrToUvec2 { expr: inner } => {
            let ptr = emit_expr(fb, inner)?;
            let u2_ty = fb.ctx.vec_ty(Scalar::U32, 2);
            Ok(fb.emit_val(OP_BITCAST, u2_ty, &[ptr]))
        }
        IrExprKind::Atomic { op, target, args } => {
            let pt = try_emit_ptr(fb, target)?
                .ok_or_else(|| spirv_err("atomic target must be a storage lvalue"))?;
            let ty_id = fb.ctx.value_ty(&expr.ty)?;
            let scope = fb.ctx.const_u32(SCOPE_DEVICE);
            let sem = fb.ctx.const_u32(SEMANTICS_NONE);
            match op {
                IrAtomicOp::Add => {
                    let val = emit_expr(fb, &args[0])?;
                    Ok(fb.emit_val(OP_ATOMIC_I_ADD, ty_id, &[pt.ptr_id, scope, sem, val]))
                }
                IrAtomicOp::Max => {
                    let val = emit_expr(fb, &args[0])?;
                    let spv_op = if expr.ty == Ty::Scalar(Scalar::I32) {
                        OP_ATOMIC_S_MAX
                    } else {
                        OP_ATOMIC_U_MAX
                    };
                    Ok(fb.emit_val(spv_op, ty_id, &[pt.ptr_id, scope, sem, val]))
                }
                IrAtomicOp::CompareExchange => {
                    let expected = emit_expr(fb, &args[0])?;
                    let desired = emit_expr(fb, &args[1])?;
                    Ok(fb.emit_val(
                        OP_ATOMIC_COMPARE_EXCHANGE,
                        ty_id,
                        &[pt.ptr_id, scope, sem, sem, desired, expected],
                    ))
                }
            }
        }
    }
}

fn emit_short_circuit(
    fb: &mut FnBuilder<'_, '_>,
    is_and: bool,
    lhs: &IrExpr,
    rhs: &IrExpr,
) -> Result<u32, ShaderError> {
    let lhs_val = emit_expr(fb, lhs)?;
    let lhs_end_lbl = fb.cur_label();
    let rhs_idx = fb.new_block();
    let merge_idx = fb.new_block();
    let rhs_lbl = fb.blocks[rhs_idx].label;
    let merge_lbl = fb.blocks[merge_idx].label;

    fb.emit(encode_inst(OP_SELECTION_MERGE, &[merge_lbl, SEL_CTRL_NONE]));
    if is_and {
        fb.emit_term(
            encode_inst(OP_BRANCH_CONDITIONAL, &[lhs_val, rhs_lbl, merge_lbl]),
            &[rhs_idx, merge_idx],
        );
    } else {
        fb.emit_term(
            encode_inst(OP_BRANCH_CONDITIONAL, &[lhs_val, merge_lbl, rhs_lbl]),
            &[merge_idx, rhs_idx],
        );
    }

    fb.switch_to(rhs_idx);
    let rhs_val = emit_expr(fb, rhs)?;
    let rhs_end_lbl = fb.cur_label();
    fb.emit_term(encode_inst(OP_BRANCH, &[merge_lbl]), &[merge_idx]);

    fb.switch_to(merge_idx);
    let bool_ty = fb.ctx.bool_ty();
    let short_val = fb.ctx.const_bool(!is_and);
    Ok(fb.emit_val(
        OP_PHI,
        bool_ty,
        &[short_val, lhs_end_lbl, rhs_val, rhs_end_lbl],
    ))
}

pub(crate) fn apply_swizzle(
    fb: &mut FnBuilder<'_, '_>,
    base_val: u32,
    out_ty: &Ty,
    indices: &[u8],
) -> Result<u32, ShaderError> {
    let ty_id = fb.ctx.value_ty(out_ty)?;
    if indices.len() == 1 {
        Ok(fb.emit_val(OP_COMPOSITE_EXTRACT, ty_id, &[base_val, u32::from(indices[0])]))
    } else {
        let mut ops = Vec::with_capacity(2 + indices.len());
        ops.push(base_val);
        ops.push(base_val);
        for &i in indices {
            ops.push(u32::from(i));
        }
        Ok(fb.emit_val(OP_VECTOR_SHUFFLE, ty_id, &ops))
    }
}

pub(crate) fn merge_swizzle(
    fb: &mut FnBuilder<'_, '_>,
    cur_vec: u32,
    vec_ty: &Ty,
    indices: &[u8],
    rhs_val: u32,
    vec_len: u8,
) -> Result<u32, ShaderError> {
    let vec_ty_id = fb.ctx.value_ty(vec_ty)?;
    if indices.len() == 1 {
        return Ok(fb.emit_val(
            OP_COMPOSITE_INSERT,
            vec_ty_id,
            &[rhs_val, cur_vec, u32::from(indices[0])],
        ));
    }
    let mut rhs_id = rhs_val;
    if (indices.len() as u8) != vec_len {
        let mut ops = Vec::with_capacity(2 + vec_len as usize);
        ops.push(cur_vec);
        ops.push(rhs_val);
        for c in 0..vec_len {
            if let Some(pos) = indices.iter().position(|&idx| idx == c) {
                ops.push(u32::from(vec_len) + pos as u32);
            } else {
                ops.push(u32::from(c));
            }
        }
        rhs_id = fb.emit_val(OP_VECTOR_SHUFFLE, vec_ty_id, &ops);
    } else if *indices != [0, 1, 2, 3][..vec_len as usize] {
        let mut ops = Vec::with_capacity(2 + vec_len as usize);
        ops.push(rhs_val);
        ops.push(rhs_val);
        for c in 0..vec_len {
            let pos = indices.iter().position(|&idx| idx == c).unwrap_or(0);
            ops.push(pos as u32);
        }
        rhs_id = fb.emit_val(OP_VECTOR_SHUFFLE, vec_ty_id, &ops);
    }
    Ok(rhs_id)
}

fn emit_unary(
    fb: &mut FnBuilder<'_, '_>,
    op: UnOp,
    inner: &IrExpr,
    out_ty: &Ty,
) -> Result<u32, ShaderError> {
    let val = emit_expr(fb, inner)?;
    let ty_id = fb.ctx.value_ty(out_ty)?;
    match op {
        UnOp::Neg => {
            if let Ty::Mat { cols, rows } = out_ty {
                let col_ty = fb.ctx.vec_ty(Scalar::F32, *rows);
                let mut neg_cols = Vec::with_capacity(*cols as usize);
                for c in 0..*cols {
                    let col = fb.emit_val(OP_COMPOSITE_EXTRACT, col_ty, &[val, u32::from(c)]);
                    neg_cols.push(fb.emit_val(OP_F_NEGATE, col_ty, &[col]));
                }
                return Ok(fb.emit_val(OP_COMPOSITE_CONSTRUCT, ty_id, &neg_cols));
            }
            let spv = if inner.ty.is_float_or_fvec() { OP_F_NEGATE } else { OP_S_NEGATE };
            Ok(fb.emit_val(spv, ty_id, &[val]))
        }
        UnOp::Not => Ok(fb.emit_val(OP_LOGICAL_NOT, ty_id, &[val])),
        UnOp::BitNot => Ok(fb.emit_val(OP_NOT, ty_id, &[val])),
    }
}

pub(crate) fn splat_if_needed(
    fb: &mut FnBuilder<'_, '_>,
    val: u32,
    val_ty: &Ty,
    target_ty: &Ty,
) -> Result<u32, ShaderError> {
    if val_ty == target_ty {
        return Ok(val);
    }
    if let (Ty::Scalar(_), Ty::Vec { len, .. }) = (val_ty, target_ty) {
        let vec_ty_id = fb.ctx.value_ty(target_ty)?;
        let elems = vec![val; *len as usize];
        return Ok(fb.emit_val(OP_COMPOSITE_CONSTRUCT, vec_ty_id, &elems));
    }
    Ok(val)
}

pub(crate) fn emit_binary(
    fb: &mut FnBuilder<'_, '_>,
    op: BinOp,
    out_ty: &Ty,
    lval: u32,
    lty: &Ty,
    rval: u32,
    rty: &Ty,
) -> Result<u32, ShaderError> {
    let out_ty_id = fb.ctx.value_ty(out_ty)?;

    match (op, lty, rty) {
        (BinOp::Mul, Ty::Mat { .. }, Ty::Mat { .. }) => {
            return Ok(fb.emit_val(OP_MATRIX_TIMES_MATRIX, out_ty_id, &[lval, rval]));
        }
        (BinOp::Mul, Ty::Mat { .. }, Ty::Vec { .. }) => {
            return Ok(fb.emit_val(OP_MATRIX_TIMES_VECTOR, out_ty_id, &[lval, rval]));
        }
        (BinOp::Mul, Ty::Vec { .. }, Ty::Mat { .. }) => {
            return Ok(fb.emit_val(OP_VECTOR_TIMES_MATRIX, out_ty_id, &[lval, rval]));
        }
        (BinOp::Mul, Ty::Mat { .. }, Ty::Scalar(_)) => {
            return Ok(fb.emit_val(OP_MATRIX_TIMES_SCALAR, out_ty_id, &[lval, rval]));
        }
        (BinOp::Mul, Ty::Scalar(_), Ty::Mat { .. }) => {
            return Ok(fb.emit_val(OP_MATRIX_TIMES_SCALAR, out_ty_id, &[rval, lval]));
        }
        (BinOp::Add | BinOp::Sub, Ty::Mat { cols, rows }, Ty::Mat { .. }) => {
            let col_ty = fb.ctx.vec_ty(Scalar::F32, *rows);
            let spv = if op == BinOp::Add { OP_F_ADD } else { OP_F_SUB };
            let mut out_cols = Vec::with_capacity(*cols as usize);
            for c in 0..*cols {
                let lc = fb.emit_val(OP_COMPOSITE_EXTRACT, col_ty, &[lval, u32::from(c)]);
                let rc = fb.emit_val(OP_COMPOSITE_EXTRACT, col_ty, &[rval, u32::from(c)]);
                out_cols.push(fb.emit_val(spv, col_ty, &[lc, rc]));
            }
            return Ok(fb.emit_val(OP_COMPOSITE_CONSTRUCT, out_ty_id, &out_cols));
        }
        (BinOp::Mul, Ty::Vec { scalar: Scalar::F32, .. }, Ty::Scalar(Scalar::F32)) => {
            return Ok(fb.emit_val(OP_VECTOR_TIMES_SCALAR, out_ty_id, &[lval, rval]));
        }
        (BinOp::Mul, Ty::Scalar(Scalar::F32), Ty::Vec { scalar: Scalar::F32, .. }) => {
            return Ok(fb.emit_val(OP_VECTOR_TIMES_SCALAR, out_ty_id, &[rval, lval]));
        }
        _ => {}
    }

    if matches!(op, BinOp::Eq | BinOp::Ne | BinOp::Lt | BinOp::Le | BinOp::Gt | BinOp::Ge) {
        if let Ty::Mat { cols, rows } = lty {
            let col_ty = fb.ctx.vec_ty(Scalar::F32, *rows);
            let bvec_ty = fb.ctx.vec_ty(Scalar::Bool, *rows);
            let bool_ty = fb.ctx.bool_ty();
            let spv = if op == BinOp::Eq { OP_F_ORD_EQUAL } else { OP_F_ORD_NOT_EQUAL };
            let mut acc: Option<u32> = None;
            for c in 0..*cols {
                let lc = fb.emit_val(OP_COMPOSITE_EXTRACT, col_ty, &[lval, u32::from(c)]);
                let rc = fb.emit_val(OP_COMPOSITE_EXTRACT, col_ty, &[rval, u32::from(c)]);
                let cmp = fb.emit_val(spv, bvec_ty, &[lc, rc]);
                let red = if op == BinOp::Eq {
                    fb.emit_val(OP_ALL, bool_ty, &[cmp])
                } else {
                    fb.emit_val(OP_ANY, bool_ty, &[cmp])
                };
                acc = Some(match acc {
                    None => red,
                    Some(prev) => fb.emit_val(
                        if op == BinOp::Eq { OP_LOGICAL_AND } else { OP_LOGICAL_OR },
                        bool_ty,
                        &[prev, red],
                    ),
                });
            }
            return Ok(acc.unwrap_or_else(|| fb.ctx.const_bool(op == BinOp::Eq)));
        }
        let scalar = lty
            .scalar_of()
            .ok_or_else(|| spirv_err(format!("cannot compare `{lty}`")))?;
        let spv = cmp_opcode(op, scalar)?;
        if let Ty::Vec { len, .. } = lty {
            let bvec_ty = fb.ctx.vec_ty(Scalar::Bool, *len);
            let r_splat = splat_if_needed(fb, rval, rty, lty)?;
            let cmp = fb.emit_val(spv, bvec_ty, &[lval, r_splat]);
            let red = if op == BinOp::Eq { OP_ALL } else { OP_ANY };
            return Ok(fb.emit_val(red, out_ty_id, &[cmp]));
        }
        return Ok(fb.emit_val(spv, out_ty_id, &[lval, rval]));
    }

    let l_adj = splat_if_needed(fb, lval, lty, out_ty)?;
    let r_adj = splat_if_needed(fb, rval, rty, out_ty)?;
    let scalar = out_ty
        .scalar_of()
        .ok_or_else(|| spirv_err(format!("invalid binary result type `{out_ty}`")))?;
    let spv = bin_opcode(op, scalar)?;
    Ok(fb.emit_val(spv, out_ty_id, &[l_adj, r_adj]))
}

fn cmp_opcode(op: BinOp, scalar: Scalar) -> Result<u16, ShaderError> {
    Ok(match (op, scalar) {
        (BinOp::Eq, Scalar::Bool) => OP_LOGICAL_EQUAL,
        (BinOp::Ne, Scalar::Bool) => OP_LOGICAL_NOT_EQUAL,
        (BinOp::Eq, Scalar::I32 | Scalar::U32) => OP_I_EQUAL,
        (BinOp::Ne, Scalar::I32 | Scalar::U32) => OP_I_NOT_EQUAL,
        (BinOp::Eq, Scalar::F32) => OP_F_ORD_EQUAL,
        (BinOp::Ne, Scalar::F32) => OP_F_ORD_NOT_EQUAL,
        (BinOp::Lt, Scalar::I32) => OP_S_LESS_THAN,
        (BinOp::Le, Scalar::I32) => OP_S_LESS_THAN_EQUAL,
        (BinOp::Gt, Scalar::I32) => OP_S_GREATER_THAN,
        (BinOp::Ge, Scalar::I32) => OP_S_GREATER_THAN_EQUAL,
        (BinOp::Lt, Scalar::U32) => OP_U_LESS_THAN,
        (BinOp::Le, Scalar::U32) => OP_U_LESS_THAN_EQUAL,
        (BinOp::Gt, Scalar::U32) => OP_U_GREATER_THAN,
        (BinOp::Ge, Scalar::U32) => OP_U_GREATER_THAN_EQUAL,
        (BinOp::Lt, Scalar::F32) => OP_F_ORD_LESS_THAN,
        (BinOp::Le, Scalar::F32) => OP_F_ORD_LESS_THAN_EQUAL,
        (BinOp::Gt, Scalar::F32) => OP_F_ORD_GREATER_THAN,
        (BinOp::Ge, Scalar::F32) => OP_F_ORD_GREATER_THAN_EQUAL,
        _ => return Err(spirv_err(format!("unsupported comparison {op:?} on {scalar:?}"))),
    })
}

fn bin_opcode(op: BinOp, scalar: Scalar) -> Result<u16, ShaderError> {
    Ok(match (op, scalar) {
        (BinOp::Add, Scalar::F32) => OP_F_ADD,
        (BinOp::Sub, Scalar::F32) => OP_F_SUB,
        (BinOp::Mul, Scalar::F32) => OP_F_MUL,
        (BinOp::Div, Scalar::F32) => OP_F_DIV,
        (BinOp::Rem, Scalar::F32) => OP_F_REM,
        (BinOp::Add, Scalar::I32 | Scalar::U32) => OP_I_ADD,
        (BinOp::Sub, Scalar::I32 | Scalar::U32) => OP_I_SUB,
        (BinOp::Mul, Scalar::I32 | Scalar::U32) => OP_I_MUL,
        (BinOp::Div, Scalar::I32) => OP_S_DIV,
        (BinOp::Div, Scalar::U32) => OP_U_DIV,
        (BinOp::Rem, Scalar::I32) => OP_S_REM,
        (BinOp::Rem, Scalar::U32) => OP_U_MOD,
        (BinOp::BitAnd, Scalar::I32 | Scalar::U32) => OP_BITWISE_AND,
        (BinOp::BitOr, Scalar::I32 | Scalar::U32) => OP_BITWISE_OR,
        (BinOp::BitXor, Scalar::I32 | Scalar::U32) => OP_BITWISE_XOR,
        (BinOp::Shl, Scalar::I32 | Scalar::U32) => OP_SHIFT_LEFT_LOGICAL,
        (BinOp::Shr, Scalar::I32) => OP_SHIFT_RIGHT_ARITHMETIC,
        (BinOp::Shr, Scalar::U32) => OP_SHIFT_RIGHT_LOGICAL,
        (BinOp::And, Scalar::Bool) => OP_LOGICAL_AND,
        (BinOp::Or, Scalar::Bool) => OP_LOGICAL_OR,
        _ => return Err(spirv_err(format!("unsupported binary op {op:?} on {scalar:?}"))),
    })
}
