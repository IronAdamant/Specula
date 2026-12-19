//! Expression, call, field, indexing, and atomic type checking.

use super::builtins::{check_binary, check_builtin_or_ctor, check_cast, check_unary};
use super::fn_check::{CheckMode, FnChecker, ScopeSym};
use super::lvalue::{has_swizzle, is_buffer_lvalue, lvalue_root, RootVar};
use super::{err, GlobalVal, MAX_ARRAY_LEAF_ELEMS, MAX_ARRAY_LEN};
use crate::ast::*;
use crate::diag::{ErrorCode, ShaderError, Span};
use crate::ir::*;
use crate::types::*;
use std::collections::{BTreeMap, BTreeSet};

impl<'a, 'e> FnChecker<'a, 'e> {
    pub(crate) fn check_expr_with_stmts(&mut self, expr: &Expr, out: &mut Vec<IrStmt>) -> Result<IrExpr, ShaderError> {
        let prev = std::mem::take(&mut self.pending_stmts);
        let res = self.check_expr(expr);
        let mut produced = std::mem::replace(&mut self.pending_stmts, prev);
        out.append(&mut produced);
        res
    }

    pub(crate) fn check_expr(&mut self, expr: &Expr) -> Result<IrExpr, ShaderError> {
        match &expr.kind {
            ExprKind::Bool(b) => Ok(IrExpr { ty: Ty::Scalar(Scalar::Bool), kind: IrExprKind::Const(IrConstVal::Bool(*b)) }),
            ExprKind::Int(v) => {
                if *v > i32::MAX as i64 || *v < i32::MIN as i64 {
                    return Err(err(ErrorCode::TypeMismatch, &expr.span, format!("integer literal `{v}` out of `i32` range")));
                }
                Ok(IrExpr { ty: Ty::Scalar(Scalar::I32), kind: IrExprKind::Const(IrConstVal::I32(*v as i32)) })
            }
            ExprKind::Uint(v) => {
                if *v > u32::MAX as u64 {
                    return Err(err(ErrorCode::TypeMismatch, &expr.span, format!("unsigned literal `{v}` out of `u32` range")));
                }
                Ok(IrExpr { ty: Ty::Scalar(Scalar::U32), kind: IrExprKind::Const(IrConstVal::U32(*v as u32)) })
            }
            ExprKind::Float(f) => Ok(IrExpr { ty: Ty::Scalar(Scalar::F32), kind: IrExprKind::Const(IrConstVal::F32(*f)) }),
            ExprKind::Ident(name) => self.lookup_ident(name, &expr.span),
            ExprKind::Path { base, member } => Err(err(
                ErrorCode::UnknownSymbol,
                &expr.span,
                format!("unexpected associated path `{base}::{member}` outside call"),
            )),
            ExprKind::Unary { op, expr: inner } => {
                if *op == UnOp::Neg {
                    if let ExprKind::Int(v) = inner.kind {
                        if v == (i32::MAX as i64) + 1 {
                            return Ok(IrExpr { ty: Ty::Scalar(Scalar::I32), kind: IrExprKind::Const(IrConstVal::I32(i32::MIN)) });
                        }
                    }
                }
                let inner_ir = self.check_expr(inner)?;
                check_unary(*op, inner_ir, &expr.span)
            }
            ExprKind::Binary { op, lhs, rhs } => {
                if matches!(op, BinOp::And | BinOp::Or) && self.mode == CheckMode::Function {
                    return self.check_short_circuit(*op, lhs, rhs, &expr.span);
                }
                let l = self.check_expr(lhs)?;
                let r = self.check_expr(rhs)?;
                check_binary(*op, l, r, &expr.span)
            }
            ExprKind::Cast { expr: inner, ty } => {
                let target = self.resolve_type_shared(ty)?;
                let inner_ir = self.check_expr(inner)?;
                check_cast(inner_ir, target, &expr.span)
            }
            ExprKind::Call { callee, args } => self.check_call(callee, args, &expr.span),
            ExprKind::Field { base, name } => self.check_field(base, name, &expr.span),
            ExprKind::Index { base, index } => self.check_index(base, index, &expr.span),
            ExprKind::StructLit { name, fields } => self.check_struct_lit(name, fields, &expr.span),
            ExprKind::ArrayLit(elems) => self.check_array_lit(elems, &expr.span),
            ExprKind::ArrayRepeat { elem, len } => self.check_array_repeat(elem, len, &expr.span),
            ExprKind::IfExpr { cond, then_br, else_br } => self.check_if_expr(cond, then_br, else_br, &expr.span),
        }
    }

    fn lookup_ident(&mut self, name: &str, span: &Span) -> Result<IrExpr, ShaderError> {
        for scope in self.scopes.iter().rev() {
            if let Some(sym) = scope.get(name) {
                return Ok(match sym {
                    ScopeSym::Local(id) => IrExpr { ty: self.locals[*id as usize].ty.clone(), kind: IrExprKind::Local(*id) },
                    ScopeSym::Param(id) => IrExpr { ty: self.params[*id as usize].ty.clone(), kind: IrExprKind::Param(*id) },
                    ScopeSym::ConstVal { ty, val } => IrExpr { ty: ty.clone(), kind: IrExprKind::Const(val.clone()) },
                    ScopeSym::SpecConstExpr { expr } => expr.clone(),
                });
            }
        }
        if let Some(env_mut) = self.env.env_mut() {
            if let Some((ty, init, id)) = env_mut.lookup_top_const_val(name, span)? {
                return match (self.mode, init) {
                    (CheckMode::PureConst, IrConstInit::Literal(val)) => Ok(IrExpr { ty, kind: IrExprKind::Const(val) }),
                    (CheckMode::PureConst, IrConstInit::SpecExpr(_)) => Err(err(
                        ErrorCode::TypeMismatch,
                        span,
                        format!("constant `{name}` depends on a `#[spec]` constant and cannot be used here"),
                    )),
                    (CheckMode::SpecConst, IrConstInit::Literal(val)) => Ok(IrExpr { ty, kind: IrExprKind::Const(val) }),
                    (CheckMode::SpecConst, IrConstInit::SpecExpr(_)) => {
                        if matches!(env_mut.global_vals.get(name), Some(GlobalVal::SpecConst(_, _))) {
                            Ok(IrExpr { ty, kind: IrExprKind::SpecConst(id) })
                        } else {
                            Ok(IrExpr { ty, kind: IrExprKind::GlobalConst(id) })
                        }
                    }
                    (CheckMode::Function, _) => unreachable!(),
                };
            }
            return Err(err(ErrorCode::UnknownSymbol, span, format!("unknown symbol `{name}` in constant expression")));
        }

        let env = self.env.env();
        let Some(gv) = env.global_vals.get(name) else {
            return Err(err(ErrorCode::UnknownSymbol, span, format!("unknown identifier `{name}`")));
        };
        if self.mode != CheckMode::Function {
            return match gv {
                GlobalVal::SpecConst(id, ty) if self.mode == CheckMode::SpecConst => {
                    Ok(IrExpr { ty: ty.clone(), kind: IrExprKind::SpecConst(*id) })
                }
                GlobalVal::Const(id, ty) => match &env.consts[*id as usize].value {
                    IrConstInit::Literal(v) => Ok(IrExpr { ty: ty.clone(), kind: IrExprKind::Const(v.clone()) }),
                    IrConstInit::SpecExpr(_) if self.mode == CheckMode::SpecConst => {
                        Ok(IrExpr { ty: ty.clone(), kind: IrExprKind::GlobalConst(*id) })
                    }
                    _ => Err(err(ErrorCode::TypeMismatch, span, format!("`{name}` is not a pure constant"))),
                },
                _ => Err(err(ErrorCode::TypeMismatch, span, format!("`{name}` cannot be used in a constant expression"))),
            };
        }
        Ok(match gv {
            GlobalVal::SpecConst(id, ty) => IrExpr { ty: ty.clone(), kind: IrExprKind::SpecConst(*id) },
            GlobalVal::Const(id, ty) => match &env.consts[*id as usize].value {
                IrConstInit::Literal(v) => IrExpr { ty: ty.clone(), kind: IrExprKind::Const(v.clone()) },
                IrConstInit::SpecExpr(_) => IrExpr { ty: ty.clone(), kind: IrExprKind::GlobalConst(*id) },
            },
            GlobalVal::Binding(id, ty) => IrExpr { ty: ty.clone(), kind: IrExprKind::Binding(*id) },
            GlobalVal::Input(id, ty) => IrExpr { ty: ty.clone(), kind: IrExprKind::Input(*id) },
            GlobalVal::Output(id, ty) => IrExpr { ty: ty.clone(), kind: IrExprKind::Output(*id) },
            GlobalVal::Push => IrExpr { ty: Ty::Void, kind: IrExprKind::Push },
        })
    }

    fn check_short_circuit(&mut self, op: BinOp, lhs: &Expr, rhs: &Expr, span: &Span) -> Result<IrExpr, ShaderError> {
        let l = self.check_expr(lhs)?;
        if l.ty != Ty::Scalar(Scalar::Bool) {
            return Err(err(ErrorCode::TypeMismatch, &lhs.span, format!("logical operator requires `bool`, got `{}`", l.ty)));
        }
        let mut rhs_stmts = Vec::new();
        let r = self.check_expr_with_stmts(rhs, &mut rhs_stmts)?;
        if r.ty != Ty::Scalar(Scalar::Bool) {
            return Err(err(ErrorCode::TypeMismatch, &rhs.span, format!("logical operator requires `bool`, got `{}`", r.ty)));
        }
        if rhs_stmts.is_empty() && is_pure_value_expr(&r) {
            return check_binary(op, l, r, span);
        }
        let tmp = self.alloc_temp(Ty::Scalar(Scalar::Bool), true);
        self.pending_stmts.push(IrStmt::Store {
            target: IrExpr { ty: Ty::Scalar(Scalar::Bool), kind: IrExprKind::Local(tmp) },
            op: AssignOp::Assign,
            value: l,
        });
        let cond = if op == BinOp::And {
            IrExpr { ty: Ty::Scalar(Scalar::Bool), kind: IrExprKind::Local(tmp) }
        } else {
            IrExpr {
                ty: Ty::Scalar(Scalar::Bool),
                kind: IrExprKind::Unary {
                    op: UnOp::Not,
                    expr: Box::new(IrExpr { ty: Ty::Scalar(Scalar::Bool), kind: IrExprKind::Local(tmp) }),
                },
            }
        };
        let mut then_body = rhs_stmts;
        then_body.push(IrStmt::Store {
            target: IrExpr { ty: Ty::Scalar(Scalar::Bool), kind: IrExprKind::Local(tmp) },
            op: AssignOp::Assign,
            value: r,
        });
        self.pending_stmts.push(IrStmt::If { cond, then_body, else_body: Vec::new() });
        Ok(IrExpr { ty: Ty::Scalar(Scalar::Bool), kind: IrExprKind::Local(tmp) })
    }

    fn check_if_expr(&mut self, cond: &Expr, then_br: &Block, else_br: &Block, span: &Span) -> Result<IrExpr, ShaderError> {
        let cond_ir = self.check_expr(cond)?;
        if cond_ir.ty != Ty::Scalar(Scalar::Bool) {
            return Err(err(ErrorCode::TypeMismatch, &cond.span, format!("`if` condition must be `bool`, got `{}`", cond_ir.ty)));
        }
        if self.mode != CheckMode::Function {
            if let IrExprKind::Const(IrConstVal::Bool(b)) = cond_ir.kind {
                let chosen = if b { then_br } else { else_br };
                if !chosen.stmts.is_empty() {
                    return Err(err(ErrorCode::TypeMismatch, span, "constant `if` expression cannot contain statements"));
                }
                let Some(tail) = &chosen.tail else {
                    return Err(err(ErrorCode::TypeMismatch, span, "constant `if` branch must yield a value"));
                };
                return self.check_expr(tail);
            }
            let mut dummy_t = Vec::new();
            let mut dummy_e = Vec::new();
            let t = self.check_block_value(then_br, &mut dummy_t)?;
            let e = self.check_block_value(else_br, &mut dummy_e)?;
            if !dummy_t.is_empty() || !dummy_e.is_empty() || t.ty != e.ty || t.ty == Ty::Void {
                return Err(err(ErrorCode::TypeMismatch, span, "invalid constant `if` expression"));
            }
            return Ok(IrExpr { ty: t.ty.clone(), kind: IrExprKind::Select { cond: Box::new(cond_ir), then_val: Box::new(t), else_val: Box::new(e) } });
        }

        let mut then_body = Vec::new();
        let t = self.check_block_value(then_br, &mut then_body)?;
        let mut else_body = Vec::new();
        let e = self.check_block_value(else_br, &mut else_body)?;
        if t.ty != e.ty || t.ty == Ty::Void {
            return Err(err(
                ErrorCode::TypeMismatch,
                span,
                format!("`if` expression branches must have the same non-void type (got `{}` and `{}`)", t.ty, e.ty),
            ));
        }
        let res_ty = t.ty.clone();
        let tmp = self.alloc_temp(res_ty.clone(), true);
        then_body.push(IrStmt::Store { target: IrExpr { ty: res_ty.clone(), kind: IrExprKind::Local(tmp) }, op: AssignOp::Assign, value: t });
        else_body.push(IrStmt::Store { target: IrExpr { ty: res_ty.clone(), kind: IrExprKind::Local(tmp) }, op: AssignOp::Assign, value: e });
        self.pending_stmts.push(IrStmt::If { cond: cond_ir, then_body, else_body });
        Ok(IrExpr { ty: res_ty, kind: IrExprKind::Local(tmp) })
    }

    fn check_field(&mut self, base: &Expr, name: &str, span: &Span) -> Result<IrExpr, ShaderError> {
        let base_ir = self.check_expr(base)?;
        if matches!(base_ir.kind, IrExprKind::Push) {
            let env = self.env.env();
            let push = env.push.as_ref().ok_or_else(|| err(ErrorCode::UnknownSymbol, span, "no `#[push]` block declared"))?;
            let Some((idx, field)) = push.fields.iter().enumerate().find(|(_, f)| f.name == name) else {
                return Err(err(ErrorCode::UnknownSymbol, span, format!("push block `{}` has no field `{name}`", push.name)));
            };
            return Ok(IrExpr { ty: field.ty.clone(), kind: IrExprKind::PushField { field_idx: idx as u32 } });
        }
        match &base_ir.ty {
            Ty::Struct(sid) => {
                let env = self.env.env();
                let st = &env.structs[*sid as usize];
                let Some((idx, field)) = st.fields.iter().enumerate().find(|(_, f)| f.name == name) else {
                    return Err(err(ErrorCode::UnknownSymbol, span, format!("struct `{}` has no field `{name}`", st.name)));
                };
                let fty = field.ty.clone();
                if let IrExprKind::Const(IrConstVal::Composite(_, vals)) = &base_ir.kind {
                    return Ok(IrExpr { ty: fty, kind: IrExprKind::Const(vals[idx].clone()) });
                }
                Ok(IrExpr { ty: fty, kind: IrExprKind::Field { base: Box::new(base_ir), field_idx: idx as u32 } })
            }
            Ty::BufferPtr(bid) => {
                let bid = *bid;
                let env = self.env.env();
                let buf = &env.buffers[bid as usize];
                let Some((idx, field)) = buf.fields.iter().enumerate().find(|(_, f)| f.name == name) else {
                    return Err(err(ErrorCode::UnknownSymbol, span, format!("buffer `{}` has no field `{name}`", buf.name)));
                };
                Ok(IrExpr {
                    ty: field.ty.clone(),
                    kind: IrExprKind::BufferField { base: Box::new(base_ir), buffer_id: bid, field_idx: idx as u32 },
                })
            }
            Ty::Vec { scalar, len } => {
                let (indices, _) = parse_swizzle(name, *len).map_err(|m| err(ErrorCode::InvalidSwizzle, span, m))?;
                let out_ty = if indices.len() == 1 { Ty::Scalar(*scalar) } else { Ty::vec(*scalar, indices.len() as u8) };
                if let IrExprKind::Const(IrConstVal::Composite(_, vals)) = &base_ir.kind {
                    if indices.len() == 1 {
                        return Ok(IrExpr { ty: out_ty, kind: IrExprKind::Const(vals[indices[0] as usize].clone()) });
                    }
                    let picked: Vec<IrConstVal> = indices.iter().map(|&i| vals[i as usize].clone()).collect();
                    return Ok(IrExpr { ty: out_ty.clone(), kind: IrExprKind::Const(IrConstVal::Composite(out_ty, picked)) });
                }
                Ok(IrExpr { ty: out_ty, kind: IrExprKind::Swizzle { base: Box::new(base_ir), indices } })
            }
            other => Err(err(ErrorCode::TypeMismatch, span, format!("cannot access field `.{name}` on `{other}`"))),
        }
    }

    fn check_index(&mut self, base: &Expr, index: &Expr, span: &Span) -> Result<IrExpr, ShaderError> {
        let base_ir = self.check_expr(base)?;
        let (idx_ir, nonuniform) = if let ExprKind::Call { callee, args } = &index.kind {
            if matches!(&callee.kind, ExprKind::Ident(s) if s == "nonuniform") {
                if base_ir.ty != Ty::Sampler2dArray {
                    return Err(err(
                        ErrorCode::TypeMismatch,
                        &index.span,
                        "`nonuniform(...)` is only allowed when indexing `[sampler2d]`",
                    ));
                }
                if args.len() != 1 || args[0].is_mut {
                    return Err(err(ErrorCode::TypeMismatch, &index.span, "`nonuniform` expects 1 value argument"));
                }
                (self.check_expr(&args[0].expr)?, true)
            } else {
                (self.check_expr(index)?, false)
            }
        } else {
            (self.check_expr(index)?, false)
        };

        if !matches!(idx_ir.ty, Ty::Scalar(Scalar::I32 | Scalar::U32)) {
            return Err(err(ErrorCode::TypeMismatch, &index.span, format!("index must be `i32` or `u32`, got `{}`", idx_ir.ty)));
        }

        let elem_ty = match &base_ir.ty {
            Ty::Sampler2dArray => Ty::Sampler2d,
            Ty::Array { elem, .. } | Ty::RuntimeArray { elem } => (**elem).clone(),
            Ty::Vec { scalar, .. } => Ty::Scalar(*scalar),
            Ty::Mat { rows, .. } => Ty::Vec { scalar: Scalar::F32, len: *rows },
            other => return Err(err(ErrorCode::TypeMismatch, span, format!("cannot index into `{other}`"))),
        };

        let known_len = match &base_ir.ty {
            Ty::Array { len, .. } => Some(*len as usize),
            Ty::Vec { len, .. } => Some(*len as usize),
            Ty::Mat { cols, .. } => Some(*cols as usize),
            _ => None,
        };
        if let IrExprKind::Const(idx_val) = &idx_ir.kind {
            match idx_val {
                IrConstVal::I32(v) if *v < 0 => {
                    return Err(err(
                        ErrorCode::InvalidLayout,
                        &index.span,
                        format!("constant index {v} cannot be negative"),
                    ));
                }
                IrConstVal::I32(v) => {
                    let i = *v as usize;
                    if let Some(len) = known_len {
                        if i >= len {
                            return Err(err(
                                ErrorCode::InvalidLayout,
                                span,
                                format!("constant index {i} out of bounds (len {len})"),
                            ));
                        }
                    }
                    if let IrExprKind::Const(IrConstVal::Composite(_, vals)) = &base_ir.kind {
                        if i < vals.len() {
                            return Ok(IrExpr { ty: elem_ty, kind: IrExprKind::Const(vals[i].clone()) });
                        }
                        return Err(err(
                            ErrorCode::InvalidLayout,
                            span,
                            format!("constant index {i} out of bounds (len {})", vals.len()),
                        ));
                    }
                }
                IrConstVal::U32(v) => {
                    let i = *v as usize;
                    if let Some(len) = known_len {
                        if i >= len {
                            return Err(err(
                                ErrorCode::InvalidLayout,
                                span,
                                format!("constant index {i} out of bounds (len {len})"),
                            ));
                        }
                    }
                    if let IrExprKind::Const(IrConstVal::Composite(_, vals)) = &base_ir.kind {
                        if i < vals.len() {
                            return Ok(IrExpr { ty: elem_ty, kind: IrExprKind::Const(vals[i].clone()) });
                        }
                        return Err(err(
                            ErrorCode::InvalidLayout,
                            span,
                            format!("constant index {i} out of bounds (len {})", vals.len()),
                        ));
                    }
                }
                _ => {}
            }
        }

        Ok(IrExpr { ty: elem_ty, kind: IrExprKind::Index { base: Box::new(base_ir), index: Box::new(idx_ir), nonuniform } })
    }

    fn check_struct_lit(&mut self, name: &str, fields: &[(String, Expr)], span: &Span) -> Result<IrExpr, ShaderError> {
        let Some(super::TypeSym::Struct(sid)) = self.env.env().type_syms.get(name).copied() else {
            return Err(err(ErrorCode::UnknownType, span, format!("unknown struct `{name}`")));
        };
        let st_fields = self.env.env().structs[sid as usize].fields.clone();
        if fields.len() != st_fields.len() {
            return Err(err(
                ErrorCode::TypeMismatch,
                span,
                format!("struct `{name}` expects {} fields, got {}", st_fields.len(), fields.len()),
            ));
        }
        let mut by_name = BTreeMap::new();
        for (fname, fexpr) in fields {
            let val = self.check_expr(fexpr)?;
            if by_name.insert(fname.clone(), (val, fexpr.span.clone())).is_some() {
                return Err(err(ErrorCode::Duplicate, &fexpr.span, format!("duplicate field `{fname}` in `{name}` literal")));
            }
        }
        let mut ordered = Vec::with_capacity(st_fields.len());
        let mut all_const = true;
        for sf in &st_fields {
            let Some((val, fspan)) = by_name.remove(&sf.name) else {
                return Err(err(ErrorCode::TypeMismatch, span, format!("missing field `{}` in `{name}` literal", sf.name)));
            };
            if val.ty != sf.ty {
                return Err(err(
                    ErrorCode::TypeMismatch,
                    &fspan,
                    format!("field `{}.{}` expects `{}`, got `{}`", name, sf.name, sf.ty, val.ty),
                ));
            }
            if !matches!(val.kind, IrExprKind::Const(_)) {
                all_const = false;
            }
            ordered.push(val);
        }
        let ty = Ty::Struct(sid);
        if all_const {
            let vals = ordered.into_iter().map(|e| match e.kind { IrExprKind::Const(v) => v, _ => unreachable!() }).collect();
            return Ok(IrExpr { ty: ty.clone(), kind: IrExprKind::Const(IrConstVal::Composite(ty, vals)) });
        }
        Ok(IrExpr { ty, kind: IrExprKind::StructLit { struct_id: sid, fields: ordered } })
    }

    fn check_array_lit(&mut self, elems: &[Expr], span: &Span) -> Result<IrExpr, ShaderError> {
        if elems.is_empty() {
            return Err(err(ErrorCode::TypeMismatch, span, "array literal cannot be empty"));
        }
        if elems.len() > MAX_ARRAY_LEN as usize {
            return Err(err(
                ErrorCode::LimitExceeded,
                span,
                format!("array literal length {} exceeds limit ({MAX_ARRAY_LEN})", elems.len()),
            ));
        }
        let mut checked = Vec::with_capacity(elems.len());
        let mut all_const = true;
        let mut total_leaves = 0usize;
        for e in elems {
            let ir = self.check_expr(e)?;
            let elem_leaves = ty_leaf_elems(&self.env.env().structs, &ir.ty, 0)
                .map(|t| t.max(expr_node_leaves(&ir)));
            let Some(next_total) = elem_leaves.and_then(|l| total_leaves.checked_add(l)) else {
                return Err(err(
                    ErrorCode::LimitExceeded,
                    span,
                    format!("nested array literal exceeds element limit ({MAX_ARRAY_LEAF_ELEMS})"),
                ));
            };
            total_leaves = next_total;
            if total_leaves > MAX_ARRAY_LEAF_ELEMS {
                return Err(err(
                    ErrorCode::LimitExceeded,
                    span,
                    format!("nested array literal exceeds element limit ({MAX_ARRAY_LEAF_ELEMS})"),
                ));
            }
            if !matches!(ir.kind, IrExprKind::Const(_)) {
                all_const = false;
            }
            checked.push(ir);
        }
        let first_ty = checked[0].ty.clone();
        if matches!(
            first_ty,
            Ty::Void | Ty::Sampler2d | Ty::Sampler2dArrayShadow | Ty::Sampler2dArray | Ty::RuntimeArray { .. }
        ) {
            return Err(err(
                ErrorCode::TypeMismatch,
                span,
                format!("invalid array element type `{first_ty}`"),
            ));
        }
        for (i, c) in checked.iter().enumerate().skip(1) {
            if c.ty != first_ty {
                return Err(err(
                    ErrorCode::TypeMismatch,
                    &elems[i].span,
                    format!("array element {i} has type `{}`, expected `{first_ty}`", c.ty),
                ));
            }
        }
        let ty = Ty::Array { elem: Box::new(first_ty), len: checked.len() as u32 };
        if all_const {
            let vals = checked.into_iter().map(|e| match e.kind { IrExprKind::Const(v) => v, _ => unreachable!() }).collect();
            return Ok(IrExpr { ty: ty.clone(), kind: IrExprKind::Const(IrConstVal::Composite(ty, vals)) });
        }
        Ok(IrExpr { ty, kind: IrExprKind::ArrayLit(checked) })
    }

    fn check_array_repeat(&mut self, elem: &Expr, len: &Expr, span: &Span) -> Result<IrExpr, ShaderError> {
        let prev = self.mode;
        self.mode = CheckMode::PureConst;
        let len_ir = self.check_expr(len);
        self.mode = prev;
        let n = match len_ir?.kind {
            IrExprKind::Const(IrConstVal::I32(v)) if v > 0 => v as u32,
            IrExprKind::Const(IrConstVal::U32(v)) if v > 0 => v,
            _ => return Err(err(ErrorCode::TypeMismatch, &len.span, "array repeat count must be a positive constant integer")),
        };
        if n > 4096 {
            return Err(err(ErrorCode::LimitExceeded, span, format!("array repeat length {n} exceeds limit (4096)")));
        }
        let elem_ir = self.check_expr(elem)?;
        if matches!(
            elem_ir.ty,
            Ty::Void | Ty::Sampler2d | Ty::Sampler2dArrayShadow | Ty::Sampler2dArray | Ty::RuntimeArray { .. }
        ) {
            return Err(err(
                ErrorCode::TypeMismatch,
                span,
                format!("invalid array element type `{}`", elem_ir.ty),
            ));
        }
        let elem_leaves = ty_leaf_elems(&self.env.env().structs, &elem_ir.ty, 0)
            .map(|t| t.max(expr_node_leaves(&elem_ir)));
        if elem_leaves.and_then(|l| l.checked_mul(n as usize)).is_none_or(|t| t > MAX_ARRAY_LEAF_ELEMS) {
            return Err(err(
                ErrorCode::LimitExceeded,
                span,
                format!("nested array repeat exceeds element limit ({MAX_ARRAY_LEAF_ELEMS})"),
            ));
        }
        let ty = Ty::Array { elem: Box::new(elem_ir.ty.clone()), len: n };
        if let IrExprKind::Const(v) = elem_ir.kind {
            return Ok(IrExpr { ty: ty.clone(), kind: IrExprKind::Const(IrConstVal::Composite(ty, vec![v; n as usize])) });
        }
        Ok(IrExpr { ty, kind: IrExprKind::ArrayLit(vec![elem_ir; n as usize]) })
    }

    fn check_call(&mut self, callee: &Expr, args: &[CallArg], span: &Span) -> Result<IrExpr, ShaderError> {
        if let ExprKind::Path { base, member } = &callee.kind {
            if member != "from_uvec2" {
                return Err(err(ErrorCode::UnknownSymbol, span, format!("unknown associated function `{base}::{member}`")));
            }
            let Some(super::TypeSym::Buffer(bid)) = self.env.env().type_syms.get(base).copied() else {
                return Err(err(ErrorCode::UnknownType, span, format!("`{base}` is not a `#[buffer]` type")));
            };
            if args.len() != 1 || args[0].is_mut {
                return Err(err(ErrorCode::TypeMismatch, span, format!("`{base}::from_uvec2` expects 1 `uvec2` argument")));
            }
            let arg_ir = self.check_expr(&args[0].expr)?;
            if arg_ir.ty != Ty::vec(Scalar::U32, 2) {
                return Err(err(
                    ErrorCode::TypeMismatch,
                    &args[0].span,
                    format!("`{base}::from_uvec2` expects `uvec2`, got `{}`", arg_ir.ty),
                ));
            }
            return Ok(IrExpr { ty: Ty::BufferPtr(bid), kind: IrExprKind::BufferFromUvec2 { buffer_id: bid, expr: Box::new(arg_ir) } });
        }

        let ExprKind::Ident(name) = &callee.kind else {
            return Err(err(ErrorCode::TypeMismatch, &callee.span, "callee must be a function or builtin name"));
        };

        if let Some(&fn_id) = self.env.env().fn_indices.get(name) {
            if self.mode != CheckMode::Function {
                return Err(err(ErrorCode::TypeMismatch, span, format!("user function `{name}` cannot be called in a constant expression")));
            }
            self.callees.insert(fn_id);
            let (params, ret_ty) = self.env.env().fn_sigs[fn_id as usize].clone();
            if args.len() != params.len() {
                return Err(err(
                    ErrorCode::TypeMismatch,
                    span,
                    format!("function `{name}` expects {} arguments, got {}", params.len(), args.len()),
                ));
            }
            let mut ir_args = Vec::with_capacity(args.len());
            let mut mut_roots: BTreeSet<RootVar> = BTreeSet::new();
            for (arg, param) in args.iter().zip(params.iter()) {
                if param.is_mut != arg.is_mut {
                    let msg = if param.is_mut {
                        format!("argument `{}` to `{name}` must be passed as `&mut`", param.name)
                    } else {
                        format!("argument `{}` to `{name}` is not `&mut`", param.name)
                    };
                    return Err(err(ErrorCode::Mutability, &arg.span, msg));
                }
                let expr_ir = if param.is_mut {
                    let mut dummy = Vec::new();
                    let lv = self.check_lvalue(&arg.expr, &mut dummy)?;
                    self.pending_stmts.extend(dummy);
                    if has_swizzle(&lv) {
                        return Err(err(
                            ErrorCode::Mutability,
                            &arg.span,
                            "vector swizzles cannot be passed as `&mut` arguments (pass the vector or index `v[i]`)",
                        ));
                    }
                    if let Some(root) = lvalue_root(&lv) {
                        if !mut_roots.insert(root) {
                            return Err(err(
                                ErrorCode::Mutability,
                                &arg.span,
                                format!("multiple `&mut` arguments alias the same variable in call to `{name}`"),
                            ));
                        }
                    } else {
                        return Err(err(
                            ErrorCode::Mutability,
                            &arg.span,
                            "cannot pass buffer memory as `&mut` parameter to user function",
                        ));
                    }
                    lv
                } else {
                    self.check_expr(&arg.expr)?
                };
                if expr_ir.ty != param.ty {
                    return Err(err(
                        ErrorCode::TypeMismatch,
                        &arg.span,
                        format!("argument `{}` to `{name}` expects `{}`, got `{}`", param.name, param.ty, expr_ir.ty),
                    ));
                }
                ir_args.push(IrCallArg { is_mut: param.is_mut, expr: expr_ir });
            }
            return Ok(IrExpr { ty: ret_ty, kind: IrExprKind::Call { fn_id, args: ir_args } });
        }

        if matches!(name.as_str(), "atomic_add" | "atomic_max" | "atomic_cas") {
            return self.check_atomic(name, args, span);
        }

        for a in args {
            if a.is_mut {
                return Err(err(ErrorCode::Mutability, &a.span, format!("`{name}` does not take `&mut` arguments")));
            }
        }
        let mut arg_irs = Vec::with_capacity(args.len());
        for a in args {
            arg_irs.push(self.check_expr(&a.expr)?);
        }
        check_builtin_or_ctor(self, name, arg_irs, span)
    }

    fn check_atomic(&mut self, name: &str, args: &[CallArg], span: &Span) -> Result<IrExpr, ShaderError> {
        if self.mode != CheckMode::Function {
            return Err(err(ErrorCode::TypeMismatch, span, "atomic operations are not allowed in constant expressions"));
        }
        let expected_args = if name == "atomic_cas" { 3 } else { 2 };
        if args.len() != expected_args {
            return Err(err(ErrorCode::TypeMismatch, span, format!("`{name}` expects {expected_args} arguments")));
        }
        if !args[0].is_mut {
            return Err(err(ErrorCode::Mutability, &args[0].span, format!("first argument to `{name}` must be `&mut`")));
        }
        let mut dummy = Vec::new();
        let target = self.check_lvalue(&args[0].expr, &mut dummy)?;
        self.pending_stmts.extend(dummy);
        if has_swizzle(&target) {
            return Err(err(
                ErrorCode::Mutability,
                &args[0].span,
                "vector swizzles cannot be used as atomic targets (index a scalar component `v[i]`)",
            ));
        }
        if !is_buffer_lvalue(&target) {
            return Err(err(ErrorCode::Mutability, &args[0].span, format!("`{name}` target must be inside a read-write `#[buffer]`")));
        }
        if !matches!(target.ty, Ty::Scalar(Scalar::U32 | Scalar::I32)) {
            return Err(err(ErrorCode::TypeMismatch, &args[0].span, format!("`{name}` target must be `u32` or `i32`, got `{}`", target.ty)));
        }
        let mut val_args = Vec::with_capacity(expected_args - 1);
        for a in &args[1..] {
            if a.is_mut {
                return Err(err(ErrorCode::Mutability, &a.span, "value argument to atomic cannot be `&mut`"));
            }
            let ir = self.check_expr(&a.expr)?;
            if ir.ty != target.ty {
                return Err(err(
                    ErrorCode::TypeMismatch,
                    &a.span,
                    format!("`{name}` argument expects `{}`, got `{}`", target.ty, ir.ty),
                ));
            }
            val_args.push(ir);
        }
        let op = match name {
            "atomic_add" => IrAtomicOp::Add,
            "atomic_max" => IrAtomicOp::Max,
            _ => IrAtomicOp::CompareExchange,
        };
        Ok(IrExpr { ty: target.ty.clone(), kind: IrExprKind::Atomic { op, target: Box::new(target), args: val_args } })
    }
}

fn ty_leaf_elems(structs: &[IrStruct], ty: &Ty, depth: usize) -> Option<usize> {
    if depth > 64 {
        return None;
    }
    match ty {
        Ty::Array { elem, len } => ty_leaf_elems(structs, elem, depth + 1)?.checked_mul(*len as usize),
        Ty::Struct(sid) => {
            let st = structs.get(*sid as usize)?;
            let mut total = 0usize;
            for f in &st.fields {
                total = total.checked_add(ty_leaf_elems(structs, &f.ty, depth + 1)?)?;
            }
            Some(total.max(1))
        }
        _ => Some(1),
    }
}

fn const_val_leaves(v: &IrConstVal) -> usize {
    match v {
        IrConstVal::Composite(_, elems) => elems
            .iter()
            .fold(0usize, |acc, e| acc.saturating_add(const_val_leaves(e)))
            .max(1),
        _ => 1,
    }
}

fn expr_node_leaves(expr: &IrExpr) -> usize {
    match &expr.kind {
        IrExprKind::Const(v) => const_val_leaves(v),
        IrExprKind::ArrayLit(es) => es
            .iter()
            .fold(0usize, |acc, e| acc.saturating_add(expr_node_leaves(e)))
            .max(1),
        IrExprKind::StructLit { fields, .. } => fields
            .iter()
            .fold(0usize, |acc, e| acc.saturating_add(expr_node_leaves(e)))
            .max(1),
        IrExprKind::Construct { args, .. } => args
            .iter()
            .fold(0usize, |acc, e| acc.saturating_add(expr_node_leaves(e)))
            .max(1),
        _ => 1,
    }
}

fn is_pure_value_expr(expr: &IrExpr) -> bool {
    match &expr.kind {
        IrExprKind::Const(_)
        | IrExprKind::Local(_)
        | IrExprKind::Param(_)
        | IrExprKind::SpecConst(_)
        | IrExprKind::GlobalConst(_)
        | IrExprKind::Input(_)
        | IrExprKind::PushField { .. }
        | IrExprKind::VertexIndex
        | IrExprKind::InstanceIndex
        | IrExprKind::FragCoord => true,
        IrExprKind::Unary { expr: e, .. }
        | IrExprKind::Cast { expr: e, .. }
        | IrExprKind::Swizzle { base: e, .. }
        | IrExprKind::Field { base: e, .. } => is_pure_value_expr(e),
        IrExprKind::Binary { lhs, rhs, .. } => is_pure_value_expr(lhs) && is_pure_value_expr(rhs),
        IrExprKind::Construct { args, .. } | IrExprKind::StructLit { fields: args, .. } | IrExprKind::ArrayLit(args) => {
            args.iter().all(is_pure_value_expr)
        }
        IrExprKind::Select { cond, then_val, else_val } => {
            is_pure_value_expr(cond) && is_pure_value_expr(then_val) && is_pure_value_expr(else_val)
        }
        _ => false,
    }
}
