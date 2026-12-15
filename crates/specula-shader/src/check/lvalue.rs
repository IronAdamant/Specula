//! Lvalue, mutability, and `&mut` aliasing helpers.

use super::fn_check::{FnChecker, ScopeSym};
use super::{err, GlobalVal};
use crate::ast::{AssignOp, BinOp, Expr, ExprKind};
use crate::diag::{ErrorCode, ShaderError};
use crate::ir::{IrExpr, IrExprKind, IrStmt};
use crate::types::{parse_swizzle, Scalar, Ty};

#[derive(Clone, Copy, PartialEq, Eq, PartialOrd, Ord)]
pub(crate) enum RootVar {
    Local(u32),
    Param(u32),
    Output(u32),
}

impl<'a, 'e> FnChecker<'a, 'e> {
    pub(crate) fn check_lvalue(&mut self, expr: &Expr, out: &mut Vec<IrStmt>) -> Result<IrExpr, ShaderError> {
        match &expr.kind {
            ExprKind::Ident(name) => {
                for scope in self.scopes.iter().rev() {
                    if let Some(sym) = scope.get(name) {
                        return match sym {
                            ScopeSym::Local(id) => {
                                if !self.locals[*id as usize].is_mut {
                                    return Err(err(ErrorCode::Mutability, &expr.span, format!("cannot mutate immutable local `{name}`")));
                                }
                                Ok(IrExpr { ty: self.locals[*id as usize].ty.clone(), kind: IrExprKind::Local(*id) })
                            }
                            ScopeSym::Param(id) => {
                                if !self.params[*id as usize].is_mut {
                                    return Err(err(ErrorCode::Mutability, &expr.span, format!("cannot mutate immutable parameter `{name}`")));
                                }
                                Ok(IrExpr { ty: self.params[*id as usize].ty.clone(), kind: IrExprKind::Param(*id) })
                            }
                            ScopeSym::ConstVal { .. } | ScopeSym::SpecConstExpr { .. } => {
                                Err(err(ErrorCode::Mutability, &expr.span, format!("cannot mutate `const {name}`")))
                            }
                        };
                    }
                }
                match self.env.env().global_vals.get(name) {
                    Some(GlobalVal::Output(id, ty)) => Ok(IrExpr { ty: ty.clone(), kind: IrExprKind::Output(*id) }),
                    Some(_) => Err(err(ErrorCode::Mutability, &expr.span, format!("cannot mutate global `{name}`"))),
                    None => Err(err(ErrorCode::UnknownSymbol, &expr.span, format!("unknown identifier `{name}`"))),
                }
            }
            ExprKind::Field { base, name } => {
                let mut tmp_stmts = Vec::new();
                if let Ok(b_ir) = self.check_expr_with_stmts(base, &mut tmp_stmts) {
                    if let Ty::BufferPtr(bid) = b_ir.ty {
                        out.extend(tmp_stmts);
                        let buf = &self.env.env().buffers[bid as usize];
                        if buf.readonly {
                            return Err(err(
                                ErrorCode::Mutability,
                                &expr.span,
                                format!("cannot write to `#[buffer(readonly)]` `{}`", buf.name),
                            ));
                        }
                        let Some((idx, field)) = buf.fields.iter().enumerate().find(|(_, f)| f.name == *name) else {
                            return Err(err(ErrorCode::UnknownSymbol, &expr.span, format!("buffer `{}` has no field `{name}`", buf.name)));
                        };
                        return Ok(IrExpr {
                            ty: field.ty.clone(),
                            kind: IrExprKind::BufferField { base: Box::new(b_ir), buffer_id: bid, field_idx: idx as u32 },
                        });
                    }
                }
                let base_lv = self.check_lvalue(base, out)?;
                match &base_lv.ty {
                    Ty::Struct(sid) => {
                        let st = &self.env.env().structs[*sid as usize];
                        let Some((idx, field)) = st.fields.iter().enumerate().find(|(_, f)| f.name == *name) else {
                            return Err(err(ErrorCode::UnknownSymbol, &expr.span, format!("struct `{}` has no field `{name}`", st.name)));
                        };
                        Ok(IrExpr { ty: field.ty.clone(), kind: IrExprKind::Field { base: Box::new(base_lv), field_idx: idx as u32 } })
                    }
                    Ty::Vec { scalar, len } => {
                        let (indices, unique) = parse_swizzle(name, *len).map_err(|m| err(ErrorCode::InvalidSwizzle, &expr.span, m))?;
                        if !unique {
                            return Err(err(
                                ErrorCode::InvalidSwizzle,
                                &expr.span,
                                format!("swizzle `.{name}` writes the same component more than once"),
                            ));
                        }
                        let out_ty = if indices.len() == 1 { Ty::Scalar(*scalar) } else { Ty::vec(*scalar, indices.len() as u8) };
                        Ok(IrExpr { ty: out_ty, kind: IrExprKind::Swizzle { base: Box::new(base_lv), indices } })
                    }
                    other => Err(err(ErrorCode::Mutability, &expr.span, format!("cannot assign field `.{name}` on `{other}`"))),
                }
            }
            ExprKind::Index { base, index } => {
                let base_lv = self.check_lvalue(base, out)?;
                let idx_ir = self.check_expr_with_stmts(index, out)?;
                if !matches!(idx_ir.ty, Ty::Scalar(Scalar::I32 | Scalar::U32)) {
                    return Err(err(ErrorCode::TypeMismatch, &index.span, format!("index must be `i32` or `u32`, got `{}`", idx_ir.ty)));
                }
                let elem_ty = match &base_lv.ty {
                    Ty::Array { elem, .. } | Ty::RuntimeArray { elem } => (**elem).clone(),
                    Ty::Vec { scalar, .. } => Ty::Scalar(*scalar),
                    Ty::Mat { rows, .. } => Ty::Vec { scalar: Scalar::F32, len: *rows },
                    other => return Err(err(ErrorCode::Mutability, &expr.span, format!("cannot index-assign `{other}`"))),
                };
                Ok(IrExpr { ty: elem_ty, kind: IrExprKind::Index { base: Box::new(base_lv), index: Box::new(idx_ir), nonuniform: false } })
            }
            _ => Err(err(ErrorCode::Mutability, &expr.span, "expression is not an assignable lvalue")),
        }
    }
}

pub(crate) fn assign_to_bin(op: AssignOp) -> BinOp {
    match op {
        AssignOp::Assign => unreachable!(),
        AssignOp::Add => BinOp::Add,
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

pub(crate) fn bin_to_assign(op: BinOp) -> AssignOp {
    match op {
        BinOp::Add => AssignOp::Add,
        BinOp::Sub => AssignOp::Sub,
        BinOp::Mul => AssignOp::Mul,
        BinOp::Div => AssignOp::Div,
        BinOp::Rem => AssignOp::Rem,
        BinOp::BitAnd => AssignOp::BitAnd,
        BinOp::BitOr => AssignOp::BitOr,
        BinOp::BitXor => AssignOp::BitXor,
        BinOp::Shl => AssignOp::Shl,
        BinOp::Shr => AssignOp::Shr,
        _ => unreachable!(),
    }
}

pub(crate) fn has_swizzle(expr: &IrExpr) -> bool {
    match &expr.kind {
        IrExprKind::Swizzle { .. } => true,
        IrExprKind::Field { base, .. } | IrExprKind::Index { base, .. } => has_swizzle(base),
        _ => false,
    }
}

pub(crate) fn lvalue_root(expr: &IrExpr) -> Option<RootVar> {
    match &expr.kind {
        IrExprKind::Local(id) => Some(RootVar::Local(*id)),
        IrExprKind::Param(id) => Some(RootVar::Param(*id)),
        IrExprKind::Output(id) => Some(RootVar::Output(*id)),
        IrExprKind::Field { base, .. }
        | IrExprKind::Swizzle { base, .. }
        | IrExprKind::Index { base, .. } => lvalue_root(base),
        _ => None,
    }
}

pub(crate) fn is_buffer_lvalue(expr: &IrExpr) -> bool {
    match &expr.kind {
        IrExprKind::BufferField { .. } => true,
        IrExprKind::Field { base, .. }
        | IrExprKind::Index { base, .. }
        | IrExprKind::Swizzle { base, .. } => is_buffer_lvalue(base),
        _ => false,
    }
}
