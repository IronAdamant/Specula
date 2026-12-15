//! SPIR-V statement, lvalue/pointer-chain, and layout conversion lowering.

use crate::ast::{AssignOp, BinOp};
use crate::diag::ShaderError;
use crate::ir::{IrExpr, IrExprKind, IrStmt};
use crate::spirv::constants::*;
use crate::spirv::emit_expr::{apply_swizzle, emit_binary, emit_expr, merge_swizzle};
use crate::spirv::types::{encode_inst, spirv_err};
use crate::spirv::{FnBuilder, LoopTargets};
use crate::types::{Scalar, Ty};

pub(crate) struct PtrTarget {
    pub(crate) ptr_id: u32,
    pub(crate) storage_class: u32,
    pub(crate) pointee_ty: Ty,
    pub(crate) is_layout: bool,
    pub(crate) align: u32,
    pub(crate) nonuniform: bool,
}

fn gcd_pow2(cur_align: u32, step: u32) -> u32 {
    if step == 0 {
        cur_align
    } else {
        let step_align = 1u32 << step.trailing_zeros();
        if cur_align == 0 { step_align } else { cur_align.min(step_align) }
    }
}

fn expr_has_cfg(expr: &IrExpr) -> bool {
    match &expr.kind {
        IrExprKind::Binary { op: BinOp::And | BinOp::Or, lhs, rhs } => {
            lhs.ty == Ty::Scalar(Scalar::Bool) || expr_has_cfg(lhs) || expr_has_cfg(rhs)
        }
        IrExprKind::Unary { expr: e, .. }
        | IrExprKind::Cast { expr: e, .. }
        | IrExprKind::Swizzle { base: e, .. }
        | IrExprKind::Field { base: e, .. }
        | IrExprKind::BufferField { base: e, .. }
        | IrExprKind::BufferFromUvec2 { expr: e, .. }
        | IrExprKind::PtrToUvec2 { expr: e } => expr_has_cfg(e),
        IrExprKind::Binary { lhs, rhs, .. } | IrExprKind::Index { base: lhs, index: rhs, .. } => {
            expr_has_cfg(lhs) || expr_has_cfg(rhs)
        }
        IrExprKind::Select { cond, then_val, else_val } => {
            expr_has_cfg(cond) || expr_has_cfg(then_val) || expr_has_cfg(else_val)
        }
        IrExprKind::Construct { args, .. }
        | IrExprKind::StructLit { fields: args, .. }
        | IrExprKind::ArrayLit(args)
        | IrExprKind::Builtin { args, .. } => args.iter().any(expr_has_cfg),
        IrExprKind::Call { args, .. } => args.iter().any(|a| expr_has_cfg(&a.expr)),
        IrExprKind::Atomic { target, args, .. } => {
            expr_has_cfg(target) || args.iter().any(expr_has_cfg)
        }
        _ => false,
    }
}

pub(crate) fn emit_stmts(fb: &mut FnBuilder<'_, '_>, stmts: &[IrStmt]) -> Result<(), ShaderError> {
    for stmt in stmts {
        if fb.is_terminated() {
            break;
        }
        emit_stmt(fb, stmt)?;
    }
    Ok(())
}

fn emit_stmt(fb: &mut FnBuilder<'_, '_>, stmt: &IrStmt) -> Result<(), ShaderError> {
    match stmt {
        IrStmt::Store { target, op, value } => emit_store(fb, target, *op, value),
        IrStmt::Expr(expr) => {
            let _ = emit_expr(fb, expr)?;
            Ok(())
        }
        IrStmt::If { cond, then_body, else_body } => {
            let cond_id = emit_expr(fb, cond)?;
            let then_idx = fb.new_block();
            let merge_idx = fb.new_block();
            let then_lbl = fb.blocks[then_idx].label;
            let merge_lbl = fb.blocks[merge_idx].label;

            if else_body.is_empty() {
                fb.emit(encode_inst(OP_SELECTION_MERGE, &[merge_lbl, SEL_CTRL_NONE]));
                fb.emit_term(
                    encode_inst(OP_BRANCH_CONDITIONAL, &[cond_id, then_lbl, merge_lbl]),
                    &[then_idx, merge_idx],
                );
                fb.switch_to(then_idx);
                emit_stmts(fb, then_body)?;
                if !fb.is_terminated() {
                    fb.emit_term(encode_inst(OP_BRANCH, &[merge_lbl]), &[merge_idx]);
                }
                fb.switch_to(merge_idx);
            } else {
                let else_idx = fb.new_block();
                let else_lbl = fb.blocks[else_idx].label;
                fb.emit(encode_inst(OP_SELECTION_MERGE, &[merge_lbl, SEL_CTRL_NONE]));
                fb.emit_term(
                    encode_inst(OP_BRANCH_CONDITIONAL, &[cond_id, then_lbl, else_lbl]),
                    &[then_idx, else_idx],
                );
                fb.switch_to(then_idx);
                emit_stmts(fb, then_body)?;
                if !fb.is_terminated() {
                    fb.emit_term(encode_inst(OP_BRANCH, &[merge_lbl]), &[merge_idx]);
                }
                fb.switch_to(else_idx);
                emit_stmts(fb, else_body)?;
                if !fb.is_terminated() {
                    fb.emit_term(encode_inst(OP_BRANCH, &[merge_lbl]), &[merge_idx]);
                }
                fb.switch_to(merge_idx);
                if !fb.blocks[merge_idx].has_pred {
                    fb.emit_term(encode_inst(OP_UNREACHABLE, &[]), &[]);
                }
            }
            Ok(())
        }
        IrStmt::Loop { cond, body, step, control } => {
            let header_idx = fb.new_block();
            let body_idx = fb.new_block();
            let cont_idx = fb.new_block();
            let merge_idx = fb.new_block();
            let header_lbl = fb.blocks[header_idx].label;
            let body_lbl = fb.blocks[body_idx].label;
            let cont_lbl = fb.blocks[cont_idx].label;
            let merge_lbl = fb.blocks[merge_idx].label;

            fb.emit_term(encode_inst(OP_BRANCH, &[header_lbl]), &[header_idx]);
            fb.switch_to(header_idx);

            let loop_ctrl = match control {
                crate::ast::LoopControl::None => LOOP_CTRL_NONE,
                crate::ast::LoopControl::Unroll => LOOP_CTRL_UNROLL,
                crate::ast::LoopControl::DontUnroll => LOOP_CTRL_DONT_UNROLL,
            };

            match cond {
                Some(c) if !expr_has_cfg(c) => {
                    let cond_id = emit_expr(fb, c)?;
                    fb.emit(encode_inst(OP_LOOP_MERGE, &[merge_lbl, cont_lbl, loop_ctrl]));
                    fb.emit_term(
                        encode_inst(OP_BRANCH_CONDITIONAL, &[cond_id, body_lbl, merge_lbl]),
                        &[body_idx, merge_idx],
                    );
                    fb.switch_to(body_idx);
                }
                Some(c) => {
                    fb.emit(encode_inst(OP_LOOP_MERGE, &[merge_lbl, cont_lbl, loop_ctrl]));
                    fb.emit_term(encode_inst(OP_BRANCH, &[body_lbl]), &[body_idx]);
                    fb.switch_to(body_idx);
                    let cond_id = emit_expr(fb, c)?;
                    let rest_idx = fb.new_block();
                    let rest_lbl = fb.blocks[rest_idx].label;
                    fb.emit(encode_inst(OP_SELECTION_MERGE, &[rest_lbl, SEL_CTRL_NONE]));
                    fb.emit_term(
                        encode_inst(OP_BRANCH_CONDITIONAL, &[cond_id, rest_lbl, merge_lbl]),
                        &[rest_idx, merge_idx],
                    );
                    fb.switch_to(rest_idx);
                }
                None => {
                    fb.emit(encode_inst(OP_LOOP_MERGE, &[merge_lbl, cont_lbl, loop_ctrl]));
                    fb.emit_term(encode_inst(OP_BRANCH, &[body_lbl]), &[body_idx]);
                    fb.switch_to(body_idx);
                }
            }

            fb.loop_stack.push(LoopTargets {
                continue_lbl: cont_lbl,
                merge_lbl,
            });
            emit_stmts(fb, body)?;
            if !fb.is_terminated() {
                fb.emit_term(encode_inst(OP_BRANCH, &[cont_lbl]), &[cont_idx]);
            }
            fb.loop_stack.pop();

            fb.switch_to(cont_idx);
            if fb.blocks[cont_idx].has_pred {
                emit_stmts(fb, step)?;
            }
            if !fb.is_terminated() {
                fb.emit_term(encode_inst(OP_BRANCH, &[header_lbl]), &[header_idx]);
            }

            fb.switch_to(merge_idx);
            if !fb.blocks[merge_idx].has_pred {
                fb.emit_term(encode_inst(OP_UNREACHABLE, &[]), &[]);
            }
            Ok(())
        }
        IrStmt::Break => {
            let targets = fb
                .loop_stack
                .last()
                .ok_or_else(|| spirv_err("`break` outside a loop"))?;
            let merge_lbl = targets.merge_lbl;
            let merge_idx = fb.blocks.iter().position(|b| b.label == merge_lbl).unwrap_or(0);
            fb.emit_term(encode_inst(OP_BRANCH, &[merge_lbl]), &[merge_idx]);
            Ok(())
        }
        IrStmt::Continue => {
            let targets = fb
                .loop_stack
                .last()
                .ok_or_else(|| spirv_err("`continue` outside a loop"))?;
            let cont_lbl = targets.continue_lbl;
            let cont_idx = fb.blocks.iter().position(|b| b.label == cont_lbl).unwrap_or(0);
            fb.emit_term(encode_inst(OP_BRANCH, &[cont_lbl]), &[cont_idx]);
            Ok(())
        }
        IrStmt::Discard => {
            fb.emit(encode_inst(OP_DEMOTE_TO_HELPER_INVOCATION, &[]));
            Ok(())
        }
        IrStmt::Return(None) => {
            fb.emit_term(encode_inst(OP_RETURN, &[]), &[]);
            Ok(())
        }
        IrStmt::Return(Some(expr)) => {
            let val = emit_expr(fb, expr)?;
            fb.emit_term(encode_inst(OP_RETURN_VALUE, &[val]), &[]);
            Ok(())
        }
    }
}

fn assign_to_binop(op: AssignOp) -> BinOp {
    match op {
        AssignOp::Assign | AssignOp::Add => BinOp::Add,
        AssignOp::Sub => BinOp::Sub,
        AssignOp::Mul => BinOp::Mul,
        AssignOp::Div => BinOp::Div,
        AssignOp::Rem => BinOp::Rem,
        AssignOp::BitAnd => BinOp::BitAnd,
        AssignOp::BitOr => BinOp::BitOr,
        AssignOp::BitXor => BinOp::BitXor,
        AssignOp::Shl => BinOp::Shl,
        AssignOp::Shr => BinOp::Shr,
    }
}

fn emit_store(
    fb: &mut FnBuilder<'_, '_>,
    target: &IrExpr,
    op: AssignOp,
    value: &IrExpr,
) -> Result<(), ShaderError> {
    if let IrExprKind::Swizzle { base, indices } = &target.kind {
        let pt = try_emit_ptr(fb, base)?
            .ok_or_else(|| spirv_err("swizzle assignment target is not an addressable lvalue"))?;
        let vec_len = pt
            .pointee_ty
            .vec_len()
            .ok_or_else(|| spirv_err("swizzle target must be a vector"))?;
        let cur_vec = load_ptr(fb, &pt)?;
        let rhs_val = emit_expr(fb, value)?;
        let write_val = if op == AssignOp::Assign {
            rhs_val
        } else {
            let cur_sub = apply_swizzle(fb, cur_vec, &target.ty, indices)?;
            emit_binary(fb, assign_to_binop(op), &target.ty, cur_sub, &target.ty, rhs_val, &value.ty)?
        };
        let merged = merge_swizzle(fb, cur_vec, &pt.pointee_ty, indices, write_val, vec_len)?;
        return store_ptr(fb, &pt, merged);
    }

    let pt = try_emit_ptr(fb, target)?
        .ok_or_else(|| spirv_err("assignment target is not an addressable lvalue"))?;
    let rhs_val = emit_expr(fb, value)?;
    let new_val = if op == AssignOp::Assign {
        rhs_val
    } else {
        let cur_val = load_ptr(fb, &pt)?;
        emit_binary(fb, assign_to_binop(op), &target.ty, cur_val, &target.ty, rhs_val, &value.ty)?
    };
    store_ptr(fb, &pt, new_val)
}

pub(crate) fn try_emit_ptr(
    fb: &mut FnBuilder<'_, '_>,
    expr: &IrExpr,
) -> Result<Option<PtrTarget>, ShaderError> {
    match &expr.kind {
        IrExprKind::Local(idx) => {
            let ptr_id = *fb
                .local_vars
                .get(*idx as usize)
                .ok_or_else(|| spirv_err(format!("unknown local {idx}")))?;
            Ok(Some(PtrTarget {
                ptr_id,
                storage_class: SC_FUNCTION,
                pointee_ty: expr.ty.clone(),
                is_layout: false,
                align: 0,
                nonuniform: false,
            }))
        }
        IrExprKind::Param(idx) => {
            let ptr_id = *fb
                .param_ids
                .get(*idx as usize)
                .ok_or_else(|| spirv_err(format!("unknown param {idx}")))?;
            if !is_param_mut(fb, ptr_id) {
                return Ok(None);
            }
            Ok(Some(PtrTarget {
                ptr_id,
                storage_class: SC_FUNCTION,
                pointee_ty: expr.ty.clone(),
                is_layout: false,
                align: 0,
                nonuniform: false,
            }))
        }
        IrExprKind::Output(idx) => {
            let ptr_id = *fb
                .module_vars
                .output_vars
                .get(*idx as usize)
                .ok_or_else(|| spirv_err(format!("unknown output {idx}")))?;
            Ok(Some(PtrTarget {
                ptr_id,
                storage_class: SC_OUTPUT,
                pointee_ty: expr.ty.clone(),
                is_layout: false,
                align: 0,
                nonuniform: false,
            }))
        }
        IrExprKind::Input(idx) => {
            let ptr_id = *fb
                .module_vars
                .input_vars
                .get(*idx as usize)
                .ok_or_else(|| spirv_err(format!("unknown input {idx}")))?;
            Ok(Some(PtrTarget {
                ptr_id,
                storage_class: SC_INPUT,
                pointee_ty: expr.ty.clone(),
                is_layout: false,
                align: 0,
                nonuniform: false,
            }))
        }
        IrExprKind::Push => {
            let ptr_id = fb
                .module_vars
                .push_var
                .ok_or_else(|| spirv_err("missing push constant block"))?;
            Ok(Some(PtrTarget {
                ptr_id,
                storage_class: SC_PUSH_CONSTANT,
                pointee_ty: expr.ty.clone(),
                is_layout: true,
                align: 0,
                nonuniform: false,
            }))
        }
        IrExprKind::PushField { field_idx } => {
            let push_var = fb
                .module_vars
                .push_var
                .ok_or_else(|| spirv_err("missing push constant block"))?;
            let elem_ty_id = fb.ctx.layout_ty(&expr.ty)?;
            let ptr_ty = fb.ctx.ptr_ty(SC_PUSH_CONSTANT, elem_ty_id);
            let idx_id = fb.ctx.const_i32(*field_idx as i32);
            let ptr_id = fb.emit_val(OP_ACCESS_CHAIN, ptr_ty, &[push_var, idx_id]);
            Ok(Some(PtrTarget {
                ptr_id,
                storage_class: SC_PUSH_CONSTANT,
                pointee_ty: expr.ty.clone(),
                is_layout: true,
                align: 0,
                nonuniform: false,
            }))
        }
        IrExprKind::BufferField { base, buffer_id, field_idx } => {
            let buf_ptr_id = emit_expr(fb, base)?;
            let bdef = fb
                .ctx
                .ir
                .buffers
                .get(*buffer_id as usize)
                .ok_or_else(|| spirv_err(format!("unknown buffer {buffer_id}")))?;
            let field = bdef
                .fields
                .get(*field_idx as usize)
                .ok_or_else(|| spirv_err(format!("unknown buffer field {field_idx}")))?;
            let align = gcd_pow2(bdef.align, field.offset);
            let field_ty = field.ty.clone();
            let elem_ty_id = fb.ctx.layout_ty(&field_ty)?;
            let ptr_ty = fb.ctx.ptr_ty(SC_PHYSICAL_STORAGE_BUFFER, elem_ty_id);
            let idx_id = fb.ctx.const_i32(*field_idx as i32);
            let ptr_id = fb.emit_val(OP_ACCESS_CHAIN, ptr_ty, &[buf_ptr_id, idx_id]);
            Ok(Some(PtrTarget {
                ptr_id,
                storage_class: SC_PHYSICAL_STORAGE_BUFFER,
                pointee_ty: field_ty,
                is_layout: true,
                align,
                nonuniform: false,
            }))
        }
        IrExprKind::Field { base, field_idx } => {
            let Some(mut pt) = try_emit_ptr(fb, base)? else {
                return Ok(None);
            };
            let Ty::Struct(sid) = pt.pointee_ty else {
                return Err(spirv_err("field access on non-struct pointer"));
            };
            let sdef = fb
                .ctx
                .ir
                .structs
                .get(sid as usize)
                .ok_or_else(|| spirv_err(format!("unknown struct {sid}")))?;
            let field = sdef
                .fields
                .get(*field_idx as usize)
                .ok_or_else(|| spirv_err(format!("unknown field {field_idx}")))?;
            let field_ty = field.ty.clone();
            let field_off = field.offset;
            if pt.storage_class == SC_PHYSICAL_STORAGE_BUFFER {
                pt.align = gcd_pow2(pt.align, field_off);
            }
            let elem_ty_id = if pt.is_layout {
                fb.ctx.layout_ty(&field_ty)?
            } else {
                fb.ctx.value_ty(&field_ty)?
            };
            let ptr_ty = fb.ctx.ptr_ty(pt.storage_class, elem_ty_id);
            let idx_id = fb.ctx.const_i32(*field_idx as i32);
            let ptr_id = fb.emit_val(OP_ACCESS_CHAIN, ptr_ty, &[pt.ptr_id, idx_id]);
            Ok(Some(PtrTarget {
                ptr_id,
                storage_class: pt.storage_class,
                pointee_ty: field_ty,
                is_layout: pt.is_layout,
                align: pt.align,
                nonuniform: false,
            }))
        }
        IrExprKind::Index { base, index, nonuniform } => {
            if base.ty == Ty::Sampler2dArray {
                let IrExprKind::Binding(bi) = base.kind else {
                    return Err(spirv_err("bindless texture indexing must root at a binding"));
                };
                let bvar = *fb
                    .module_vars
                    .binding_vars
                    .get(bi as usize)
                    .ok_or_else(|| spirv_err(format!("unknown binding {bi}")))?;
                let raw_idx_id = emit_expr(fb, index)?;
                let idx_id = if *nonuniform {
                    let idx_ty = fb.ctx.value_ty(&index.ty)?;
                    let copy_id = fb.emit_val(OP_COPY_OBJECT, idx_ty, &[raw_idx_id]);
                    fb.ctx.add_decorate(copy_id, DEC_NON_UNIFORM, &[]);
                    copy_id
                } else {
                    raw_idx_id
                };
                let sampled_ty = fb.ctx.sampled_2d_ty();
                let ptr_ty = fb.ctx.ptr_ty(SC_UNIFORM_CONSTANT, sampled_ty);
                let ptr_id = fb.emit_val(OP_ACCESS_CHAIN, ptr_ty, &[bvar, idx_id]);
                if *nonuniform {
                    fb.ctx.add_decorate(ptr_id, DEC_NON_UNIFORM, &[]);
                }
                return Ok(Some(PtrTarget {
                    ptr_id,
                    storage_class: SC_UNIFORM_CONSTANT,
                    pointee_ty: Ty::Sampler2d,
                    is_layout: false,
                    align: 0,
                    nonuniform: *nonuniform,
                }));
            }
            let Some(mut pt) = try_emit_ptr(fb, base)? else {
                return Ok(None);
            };
            let elem_ty = match &pt.pointee_ty {
                Ty::Array { elem, .. } | Ty::RuntimeArray { elem } => {
                    if pt.storage_class == SC_PHYSICAL_STORAGE_BUFFER {
                        let (_, stride, _) = fb.ctx.field_layout_info(&pt.pointee_ty)?;
                        pt.align = gcd_pow2(pt.align, stride);
                    }
                    elem.as_ref().clone()
                }
                Ty::Mat { rows, .. } => {
                    if pt.storage_class == SC_PHYSICAL_STORAGE_BUFFER {
                        let mat_stride = if *rows == 2 { 8 } else { 16 };
                        pt.align = gcd_pow2(pt.align, mat_stride);
                    }
                    Ty::vec(Scalar::F32, *rows)
                }
                Ty::Vec { scalar, .. } => {
                    if pt.storage_class == SC_PHYSICAL_STORAGE_BUFFER {
                        pt.align = gcd_pow2(pt.align, 4);
                    }
                    Ty::Scalar(*scalar)
                }
                _ => return Err(spirv_err(format!("cannot index `{}`", pt.pointee_ty))),
            };
            let idx_id = emit_expr(fb, index)?;
            let elem_ty_id = if pt.is_layout {
                fb.ctx.layout_ty(&elem_ty)?
            } else {
                fb.ctx.value_ty(&elem_ty)?
            };
            let ptr_ty = fb.ctx.ptr_ty(pt.storage_class, elem_ty_id);
            let ptr_id = fb.emit_val(OP_ACCESS_CHAIN, ptr_ty, &[pt.ptr_id, idx_id]);
            Ok(Some(PtrTarget {
                ptr_id,
                storage_class: pt.storage_class,
                pointee_ty: elem_ty,
                is_layout: pt.is_layout,
                align: pt.align,
                nonuniform: false,
            }))
        }
        _ => Ok(None),
    }
}

pub(crate) fn is_param_mut(fb: &FnBuilder<'_, '_>, param_id: u32) -> bool {
    if let Some(pos) = fb.param_ids.iter().position(|&id| id == param_id) {
        for (fi, &fid) in fb.fn_ids.iter().enumerate() {
            if fid == fb.fn_id {
                return fb.ctx.ir.functions[fi]
                    .params
                    .get(pos)
                    .is_some_and(|p| p.is_mut);
            }
        }
    }
    false
}

pub(crate) fn try_emit_ptr_safe(fb: &mut FnBuilder<'_, '_>, expr: &IrExpr) -> Result<Option<PtrTarget>, ShaderError> {
    if let IrExprKind::Param(idx) = expr.kind {
        let pid = fb.param_ids[idx as usize];
        if !is_param_mut(fb, pid) {
            return Ok(None);
        }
    }
    match &expr.kind {
        IrExprKind::Field { base, .. } | IrExprKind::Index { base, .. } => {
            if has_value_param_root(fb, base) {
                return Ok(None);
            }
            try_emit_ptr(fb, expr)
        }
        _ => try_emit_ptr(fb, expr),
    }
}

fn has_value_param_root(fb: &FnBuilder<'_, '_>, expr: &IrExpr) -> bool {
    match &expr.kind {
        IrExprKind::Param(idx) => !is_param_mut(fb, fb.param_ids[*idx as usize]),
        IrExprKind::Field { base, .. } | IrExprKind::Index { base, .. } => {
            base.ty != Ty::Sampler2dArray && has_value_param_root(fb, base)
        }
        _ => false,
    }
}

pub(crate) fn load_ptr(fb: &mut FnBuilder<'_, '_>, pt: &PtrTarget) -> Result<u32, ShaderError> {
    let loaded_ty_id = if pt.is_layout {
        fb.ctx.layout_ty(&pt.pointee_ty)?
    } else {
        fb.ctx.value_ty(&pt.pointee_ty)?
    };
    let loaded = if pt.storage_class == SC_PHYSICAL_STORAGE_BUFFER {
        fb.emit_val(OP_LOAD, loaded_ty_id, &[pt.ptr_id, MEM_ACCESS_ALIGNED, pt.align.max(4)])
    } else {
        fb.emit_val(OP_LOAD, loaded_ty_id, &[pt.ptr_id])
    };
    if pt.nonuniform {
        fb.ctx.add_decorate(loaded, DEC_NON_UNIFORM, &[]);
    }
    if pt.is_layout {
        convert_layout_to_value(fb, &pt.pointee_ty, loaded)
    } else {
        Ok(loaded)
    }
}

pub(crate) fn store_ptr(
    fb: &mut FnBuilder<'_, '_>,
    pt: &PtrTarget,
    val_id: u32,
) -> Result<(), ShaderError> {
    let store_val = if pt.is_layout {
        convert_value_to_layout(fb, &pt.pointee_ty, val_id)?
    } else {
        val_id
    };
    if pt.storage_class == SC_PHYSICAL_STORAGE_BUFFER {
        fb.emit(encode_inst(
            OP_STORE,
            &[pt.ptr_id, store_val, MEM_ACCESS_ALIGNED, pt.align.max(4)],
        ));
    } else {
        fb.emit(encode_inst(OP_STORE, &[pt.ptr_id, store_val]));
    }
    Ok(())
}

fn convert_layout_to_value(
    fb: &mut FnBuilder<'_, '_>,
    ty: &Ty,
    val_id: u32,
) -> Result<u32, ShaderError> {
    if !fb.ctx.ty_needs_layout_convert(ty) {
        return Ok(val_id);
    }
    match ty {
        Ty::Struct(sid) => {
            let field_tys: Vec<Ty> = fb.ctx.ir.structs[*sid as usize]
                .fields
                .iter()
                .map(|f| f.ty.clone())
                .collect();
            let mut conv_fields = Vec::with_capacity(field_tys.len());
            for (i, fty) in field_tys.iter().enumerate() {
                let f_layout_ty = fb.ctx.layout_ty(fty)?;
                let extracted = fb.emit_val(OP_COMPOSITE_EXTRACT, f_layout_ty, &[val_id, i as u32]);
                conv_fields.push(convert_layout_to_value(fb, fty, extracted)?);
            }
            let val_struct_ty = fb.ctx.value_ty(ty)?;
            Ok(fb.emit_val(OP_COMPOSITE_CONSTRUCT, val_struct_ty, &conv_fields))
        }
        Ty::Array { elem, len } => {
            let elem_layout_ty = fb.ctx.layout_ty(elem)?;
            let mut elems = Vec::with_capacity(*len as usize);
            for i in 0..*len {
                let extracted = fb.emit_val(OP_COMPOSITE_EXTRACT, elem_layout_ty, &[val_id, i]);
                elems.push(convert_layout_to_value(fb, elem, extracted)?);
            }
            let val_arr_ty = fb.ctx.value_ty(ty)?;
            Ok(fb.emit_val(OP_COMPOSITE_CONSTRUCT, val_arr_ty, &elems))
        }
        _ => Ok(val_id),
    }
}

fn convert_value_to_layout(
    fb: &mut FnBuilder<'_, '_>,
    ty: &Ty,
    val_id: u32,
) -> Result<u32, ShaderError> {
    if !fb.ctx.ty_needs_layout_convert(ty) {
        return Ok(val_id);
    }
    match ty {
        Ty::Struct(sid) => {
            let field_tys: Vec<Ty> = fb.ctx.ir.structs[*sid as usize]
                .fields
                .iter()
                .map(|f| f.ty.clone())
                .collect();
            let mut conv_fields = Vec::with_capacity(field_tys.len());
            for (i, fty) in field_tys.iter().enumerate() {
                let f_val_ty = fb.ctx.value_ty(fty)?;
                let extracted = fb.emit_val(OP_COMPOSITE_EXTRACT, f_val_ty, &[val_id, i as u32]);
                conv_fields.push(convert_value_to_layout(fb, fty, extracted)?);
            }
            let layout_struct_ty = fb.ctx.layout_ty(ty)?;
            Ok(fb.emit_val(OP_COMPOSITE_CONSTRUCT, layout_struct_ty, &conv_fields))
        }
        Ty::Array { elem, len } => {
            let elem_val_ty = fb.ctx.value_ty(elem)?;
            let mut elems = Vec::with_capacity(*len as usize);
            for i in 0..*len {
                let extracted = fb.emit_val(OP_COMPOSITE_EXTRACT, elem_val_ty, &[val_id, i]);
                elems.push(convert_value_to_layout(fb, elem, extracted)?);
            }
            let layout_arr_ty = fb.ctx.layout_ty(ty)?;
            Ok(fb.emit_val(OP_COMPOSITE_CONSTRUCT, layout_arr_ty, &elems))
        }
        _ => Ok(val_id),
    }
}
