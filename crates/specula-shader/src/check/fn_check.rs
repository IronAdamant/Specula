//! Function body and statement type-checking.

use super::builtins::check_binary;
use super::lvalue::{assign_to_bin, bin_to_assign};
use super::{err, CheckEnv, MAX_ARRAY_LEN};
use crate::ast::*;
use crate::diag::{ErrorCode, ShaderError};
use crate::ir::*;
use crate::types::*;
use std::collections::{BTreeMap, BTreeSet};

pub(crate) enum EnvRef<'a, 'e> {
    Mut(&'a mut CheckEnv<'e>),
    Shared(&'a CheckEnv<'e>),
}

impl<'a, 'e> EnvRef<'a, 'e> {
    pub(crate) fn env(&self) -> &CheckEnv<'e> {
        match self {
            Self::Mut(e) => e,
            Self::Shared(e) => e,
        }
    }

    pub(crate) fn env_mut(&mut self) -> Option<&mut CheckEnv<'e>> {
        match self {
            Self::Mut(e) => Some(e),
            Self::Shared(_) => None,
        }
    }
}

#[derive(Clone, Copy, PartialEq, Eq)]
pub(crate) enum CheckMode {
    PureConst,
    SpecConst,
    Function,
}

#[derive(Clone)]
pub(crate) enum ScopeSym {
    Local(u32),
    Param(u32),
    ConstVal { ty: Ty, val: IrConstVal },
    SpecConstExpr { expr: IrExpr },
}

pub(crate) struct FnChecker<'a, 'e> {
    pub(crate) env: EnvRef<'a, 'e>,
    pub(crate) mode: CheckMode,
    pub(crate) ret_ty: Ty,
    pub(crate) params: Vec<IrParam>,
    pub(crate) locals: Vec<IrLocal>,
    pub(crate) scopes: Vec<BTreeMap<String, ScopeSym>>,
    pub(crate) pending_stmts: Vec<IrStmt>,
    pub(crate) loop_depth: u32,
    pub(crate) callees: BTreeSet<u32>,
}

pub(crate) fn check_pure_const_expr(
    env: &mut CheckEnv<'_>,
    expr: &Expr,
    expected: Option<&Ty>,
) -> Result<IrExpr, ShaderError> {
    let mut fc = FnChecker {
        env: EnvRef::Mut(env),
        mode: CheckMode::PureConst,
        ret_ty: Ty::Void,
        params: Vec::new(),
        locals: Vec::new(),
        scopes: vec![BTreeMap::new()],
        pending_stmts: Vec::new(),
        loop_depth: 0,
        callees: BTreeSet::new(),
    };
    let res = fc.check_expr(expr)?;
    if let Some(exp) = expected {
        if &res.ty != exp {
            return Err(err(
                ErrorCode::TypeMismatch,
                &expr.span,
                format!("constant expected type `{exp}`, got `{}`", res.ty),
            ));
        }
    }
    Ok(res)
}

pub(crate) fn check_const_spec_expr(
    env: &mut CheckEnv<'_>,
    expr: &Expr,
    expected: &Ty,
) -> Result<IrExpr, ShaderError> {
    let mut fc = FnChecker {
        env: EnvRef::Mut(env),
        mode: CheckMode::SpecConst,
        ret_ty: Ty::Void,
        params: Vec::new(),
        locals: Vec::new(),
        scopes: vec![BTreeMap::new()],
        pending_stmts: Vec::new(),
        loop_depth: 0,
        callees: BTreeSet::new(),
    };
    let res = fc.check_expr(expr)?;
    if &res.ty != expected {
        return Err(err(
            ErrorCode::TypeMismatch,
            &expr.span,
            format!("constant expected type `{expected}`, got `{}`", res.ty),
        ));
    }
    Ok(res)
}

pub(crate) fn check_function(env: &CheckEnv<'_>, fn_idx: usize) -> Result<(IrFunction, Vec<u32>), ShaderError> {
    let fdef = &env.fn_defs[fn_idx];
    let (params, ret_ty) = env.fn_sigs[fn_idx].clone();
    let mut scope = BTreeMap::new();
    for (i, p) in params.iter().enumerate() {
        scope.insert(p.name.clone(), ScopeSym::Param(i as u32));
    }
    let mut fc = FnChecker {
        env: EnvRef::Shared(env),
        mode: CheckMode::Function,
        ret_ty: ret_ty.clone(),
        params: params.clone(),
        locals: Vec::new(),
        scopes: vec![scope],
        pending_stmts: Vec::new(),
        loop_depth: 0,
        callees: BTreeSet::new(),
    };

    let body = fc.check_block_stmts(&fdef.body, ret_ty != Ty::Void)?;
    if ret_ty != Ty::Void && !stmts_always_return(&body, false) {
        return Err(err(
            ErrorCode::TypeMismatch,
            &fdef.span,
            format!("function `{}` returns `{ret_ty}`, not all control paths return a value", fdef.name),
        ));
    }

    let ir_fn = IrFunction {
        name: fdef.name.clone(),
        params,
        ret: ret_ty,
        locals: fc.locals,
        body,
    };
    Ok((ir_fn, fc.callees.into_iter().collect()))
}

impl<'a, 'e> FnChecker<'a, 'e> {
    pub(crate) fn alloc_temp(&mut self, ty: Ty, is_mut: bool) -> u32 {
        let id = self.locals.len() as u32;
        self.locals.push(IrLocal { name: format!("_tmp{id}"), ty, is_mut });
        id
    }

    pub(crate) fn check_block_stmts(&mut self, block: &Block, return_tail: bool) -> Result<Vec<IrStmt>, ShaderError> {
        self.scopes.push(BTreeMap::new());
        let mut out = Vec::new();
        let features = self.env.env().features.clone();
        for stmt in &block.stmts {
            if !stmt.cfgs.iter().all(|c| c.eval(&features)) {
                continue;
            }
            self.check_stmt(stmt, &mut out)?;
        }
        if let Some(tail) = &block.tail {
            let e = self.check_expr_with_stmts(tail, &mut out)?;
            if return_tail {
                if e.ty != self.ret_ty {
                    self.scopes.pop();
                    return Err(err(
                        ErrorCode::TypeMismatch,
                        &tail.span,
                        format!("return value type mismatch: expected `{}`, got `{}`", self.ret_ty, e.ty),
                    ));
                }
                out.push(IrStmt::Return(Some(e)));
            } else if e.ty != Ty::Void {
                self.scopes.pop();
                return Err(err(
                    ErrorCode::TypeMismatch,
                    &tail.span,
                    format!("unexpected tail expression of type `{}` in block expecting `()`", e.ty),
                ));
            } else {
                out.push(IrStmt::Expr(e));
            }
        }
        self.scopes.pop();
        Ok(out)
    }

    pub(crate) fn check_block_value(&mut self, block: &Block, out: &mut Vec<IrStmt>) -> Result<IrExpr, ShaderError> {
        self.scopes.push(BTreeMap::new());
        let features = self.env.env().features.clone();
        for stmt in &block.stmts {
            if !stmt.cfgs.iter().all(|c| c.eval(&features)) {
                continue;
            }
            self.check_stmt(stmt, out)?;
        }
        let res = match &block.tail {
            Some(tail) => self.check_expr_with_stmts(tail, out)?,
            None => IrExpr { ty: Ty::Void, kind: IrExprKind::Const(IrConstVal::Bool(false)) },
        };
        self.scopes.pop();
        Ok(res)
    }

    fn check_stmt(&mut self, stmt: &Stmt, out: &mut Vec<IrStmt>) -> Result<(), ShaderError> {
        match &stmt.kind {
            StmtKind::Let { name, is_mut, ty, init } => {
                let resolved_ty = match ty {
                    Some(te) => Some(self.resolve_type_shared(te)?),
                    None => None,
                };
                let init_ir = match init {
                    Some(e) => Some(self.check_expr_with_stmts(e, out)?),
                    None => None,
                };
                let final_ty = match (resolved_ty, &init_ir) {
                    (Some(t), Some(ir)) => {
                        if t != ir.ty {
                            return Err(err(
                                ErrorCode::TypeMismatch,
                                &stmt.span,
                                format!("variable `{name}` declared as `{t}`, initialized with `{}`", ir.ty),
                            ));
                        }
                        t
                    }
                    (Some(t), None) => t,
                    (None, Some(ir)) => ir.ty.clone(),
                    (None, None) => return Err(err(ErrorCode::TypeMismatch, &stmt.span, "`let` requires type or initializer")),
                };
                if matches!(final_ty, Ty::Void | Ty::RuntimeArray { .. } | Ty::Sampler2dArray) {
                    return Err(err(ErrorCode::TypeMismatch, &stmt.span, format!("invalid local variable type `{final_ty}`")));
                }
                let id = self.locals.len() as u32;
                self.locals.push(IrLocal { name: name.clone(), ty: final_ty.clone(), is_mut: *is_mut });
                if let Some(scope) = self.scopes.last_mut() {
                    scope.insert(name.clone(), ScopeSym::Local(id));
                }
                if let Some(val) = init_ir {
                    out.push(IrStmt::Store {
                        target: IrExpr { ty: final_ty, kind: IrExprKind::Local(id) },
                        op: AssignOp::Assign,
                        value: val,
                    });
                }
            }
            StmtKind::Const { name, ty, value } => {
                let expected = self.resolve_type_shared(ty)?;
                if matches!(expected, Ty::Void | Ty::RuntimeArray { .. } | Ty::Sampler2d | Ty::Sampler2dArrayShadow | Ty::Sampler2dArray | Ty::BufferPtr(_)) {
                    return Err(err(ErrorCode::TypeMismatch, &stmt.span, format!("invalid local `const` type `{expected}`")));
                }
                let val_ir = self.eval_local_const_expr(value, &expected)?;
                let sym = match val_ir.kind {
                    IrExprKind::Const(v) => ScopeSym::ConstVal { ty: expected, val: v },
                    _ => ScopeSym::SpecConstExpr { expr: val_ir },
                };
                if let Some(scope) = self.scopes.last_mut() {
                    scope.insert(name.clone(), sym);
                }
            }
            StmtKind::Assign { op, target, value } => {
                let mut val_ir = self.check_expr_with_stmts(value, out)?;
                let target_ir = self.check_lvalue(target, out)?;
                let mut store_op = *op;
                if *op == AssignOp::Assign {
                    if target_ir.ty != val_ir.ty {
                        return Err(err(
                            ErrorCode::TypeMismatch,
                            &stmt.span,
                            format!("cannot assign `{}` to `{}`", val_ir.ty, target_ir.ty),
                        ));
                    }
                } else {
                    let bin_op = assign_to_bin(*op);
                    let lhs_dummy = IrExpr { ty: target_ir.ty.clone(), kind: IrExprKind::Const(IrConstVal::Bool(false)) };
                    let combined = check_binary(bin_op, lhs_dummy, val_ir.clone(), &stmt.span)?;
                    if combined.ty != target_ir.ty {
                        return Err(err(
                            ErrorCode::TypeMismatch,
                            &stmt.span,
                            format!("compound assignment produced `{}`, expected `{}`", combined.ty, target_ir.ty),
                        ));
                    }
                    if let IrExprKind::Binary { op: res_op, rhs, .. } = combined.kind {
                        store_op = bin_to_assign(res_op);
                        val_ir = *rhs;
                    }
                }
                out.push(IrStmt::Store { target: target_ir, op: store_op, value: val_ir });
            }
            StmtKind::Expr(e) => {
                let ir = self.check_expr_with_stmts(e, out)?;
                out.push(IrStmt::Expr(ir));
            }
            StmtKind::Block(b) => {
                let stmts = self.check_block_stmts(b, false)?;
                out.extend(stmts);
            }
            StmtKind::If { cond, then_br, else_br } => {
                let cond_ir = self.check_expr_with_stmts(cond, out)?;
                if cond_ir.ty != Ty::Scalar(Scalar::Bool) {
                    return Err(err(ErrorCode::TypeMismatch, &cond.span, format!("`if` condition must be `bool`, got `{}`", cond_ir.ty)));
                }
                let then_body = self.check_block_stmts(then_br, false)?;
                let else_body = match else_br {
                    None => Vec::new(),
                    Some(ElseBranch::Block(b)) => self.check_block_stmts(b, false)?,
                    Some(ElseBranch::If(nested)) => {
                        let mut eb = Vec::new();
                        self.check_stmt(nested, &mut eb)?;
                        eb
                    }
                };
                out.push(IrStmt::If { cond: cond_ir, then_body, else_body });
            }
            StmtKind::For { var, start, end, inclusive, control, body } => {
                let start_ir = self.check_expr_with_stmts(start, out)?;
                let end_ir = self.check_expr_with_stmts(end, out)?;
                if !matches!(start_ir.ty, Ty::Scalar(Scalar::I32 | Scalar::U32)) || start_ir.ty != end_ir.ty {
                    return Err(err(
                        ErrorCode::TypeMismatch,
                        &stmt.span,
                        format!("`for` bounds must be matching `i32` or `u32` (got `{}` and `{}`)", start_ir.ty, end_ir.ty),
                    ));
                }
                let idx_ty = start_ir.ty.clone();
                let var_id = self.locals.len() as u32;
                self.locals.push(IrLocal { name: var.clone(), ty: idx_ty.clone(), is_mut: true });
                out.push(IrStmt::Store {
                    target: IrExpr { ty: idx_ty.clone(), kind: IrExprKind::Local(var_id) },
                    op: AssignOp::Assign,
                    value: start_ir,
                });

                let end_expr = match end_ir.kind {
                    IrExprKind::Const(_) => end_ir,
                    _ => {
                        let end_id = self.alloc_temp(idx_ty.clone(), false);
                        out.push(IrStmt::Store {
                            target: IrExpr { ty: idx_ty.clone(), kind: IrExprKind::Local(end_id) },
                            op: AssignOp::Assign,
                            value: end_ir,
                        });
                        IrExpr { ty: idx_ty.clone(), kind: IrExprKind::Local(end_id) }
                    }
                };

                let cond_op = if *inclusive { BinOp::Le } else { BinOp::Lt };
                let cond = IrExpr {
                    ty: Ty::Scalar(Scalar::Bool),
                    kind: IrExprKind::Binary {
                        op: cond_op,
                        lhs: Box::new(IrExpr { ty: idx_ty.clone(), kind: IrExprKind::Local(var_id) }),
                        rhs: Box::new(end_expr),
                    },
                };
                let one = match idx_ty {
                    Ty::Scalar(Scalar::U32) => IrConstVal::U32(1),
                    _ => IrConstVal::I32(1),
                };
                let step = vec![IrStmt::Store {
                    target: IrExpr { ty: idx_ty.clone(), kind: IrExprKind::Local(var_id) },
                    op: AssignOp::Add,
                    value: IrExpr { ty: idx_ty, kind: IrExprKind::Const(one) },
                }];

                self.scopes.push(BTreeMap::new());
                if let Some(scope) = self.scopes.last_mut() {
                    scope.insert(var.clone(), ScopeSym::Local(var_id));
                }
                self.loop_depth += 1;
                let loop_body = self.check_block_stmts(body, false);
                self.loop_depth -= 1;
                self.scopes.pop();
                out.push(IrStmt::Loop { cond: Some(cond), body: loop_body?, step, control: *control });
            }
            StmtKind::While { cond, control, body } => {
                let mut cond_stmts = Vec::new();
                let cond_ir = self.check_expr_with_stmts(cond, &mut cond_stmts)?;
                if cond_ir.ty != Ty::Scalar(Scalar::Bool) {
                    return Err(err(ErrorCode::TypeMismatch, &cond.span, format!("`while` condition must be `bool`, got `{}`", cond_ir.ty)));
                }
                self.loop_depth += 1;
                let loop_body = self.check_block_stmts(body, false);
                self.loop_depth -= 1;
                let mut loop_body = loop_body?;
                if cond_stmts.is_empty() {
                    out.push(IrStmt::Loop { cond: Some(cond_ir), body: loop_body, step: Vec::new(), control: *control });
                } else {
                    let mut full_body = cond_stmts;
                    let not_cond = IrExpr { ty: Ty::Scalar(Scalar::Bool), kind: IrExprKind::Unary { op: UnOp::Not, expr: Box::new(cond_ir) } };
                    full_body.push(IrStmt::If { cond: not_cond, then_body: vec![IrStmt::Break], else_body: Vec::new() });
                    full_body.append(&mut loop_body);
                    out.push(IrStmt::Loop { cond: None, body: full_body, step: Vec::new(), control: *control });
                }
            }
            StmtKind::Loop { control, body } => {
                self.loop_depth += 1;
                let loop_body = self.check_block_stmts(body, false);
                self.loop_depth -= 1;
                out.push(IrStmt::Loop { cond: None, body: loop_body?, step: Vec::new(), control: *control });
            }
            StmtKind::Break => {
                if self.loop_depth == 0 {
                    return Err(err(ErrorCode::InvalidStage, &stmt.span, "`break` outside of loop"));
                }
                out.push(IrStmt::Break);
            }
            StmtKind::Continue => {
                if self.loop_depth == 0 {
                    return Err(err(ErrorCode::InvalidStage, &stmt.span, "`continue` outside of loop"));
                }
                out.push(IrStmt::Continue);
            }
            StmtKind::Discard => {
                if self.env.env().stage != StageKind::Fragment {
                    return Err(err(ErrorCode::InvalidStage, &stmt.span, "`discard;` is only valid in fragment shaders"));
                }
                out.push(IrStmt::Discard);
            }
            StmtKind::Return(opt) => match opt {
                None => {
                    if self.ret_ty != Ty::Void {
                        return Err(err(
                            ErrorCode::TypeMismatch,
                            &stmt.span,
                            format!("missing return value (expected `{}`)", self.ret_ty),
                        ));
                    }
                    out.push(IrStmt::Return(None));
                }
                Some(e) => {
                    let val = self.check_expr_with_stmts(e, out)?;
                    if val.ty != self.ret_ty {
                        return Err(err(
                            ErrorCode::TypeMismatch,
                            &e.span,
                            format!("return type mismatch: expected `{}`, got `{}`", self.ret_ty, val.ty),
                        ));
                    }
                    out.push(IrStmt::Return(Some(val)));
                }
            },
        }
        Ok(())
    }

    fn eval_local_const_expr(&mut self, expr: &Expr, expected: &Ty) -> Result<IrExpr, ShaderError> {
        let prev_mode = self.mode;
        let prev_pending = std::mem::take(&mut self.pending_stmts);
        self.mode = CheckMode::SpecConst;
        let res = self.check_expr(expr);
        self.mode = prev_mode;
        self.pending_stmts = prev_pending;
        let ir = res?;
        if &ir.ty != expected {
            return Err(err(
                ErrorCode::TypeMismatch,
                &expr.span,
                format!("constant expected type `{expected}`, got `{}`", ir.ty),
            ));
        }
        Ok(ir)
    }

    pub(crate) fn resolve_type_shared(&mut self, te: &TypeExpr) -> Result<Ty, ShaderError> {
        if let Some(env_mut) = self.env.env_mut() {
            return env_mut.resolve_type(te, false);
        }
        let env = self.env.env();
        match &te.kind {
            TypeExprKind::Named(name) => {
                if let Some(t) = Ty::from_builtin_name(name) {
                    return Ok(t);
                }
                match env.type_syms.get(name).copied() {
                    Some(super::TypeSym::Struct(id)) => Ok(Ty::Struct(id)),
                    Some(super::TypeSym::Buffer(id)) => Ok(Ty::BufferPtr(id)),
                    Some(super::TypeSym::Push) => Err(err(ErrorCode::UnknownType, &te.span, "`#[push]` struct cannot be a value type")),
                    None => Err(err(ErrorCode::UnknownType, &te.span, format!("unknown type `{name}`"))),
                }
            }
            TypeExprKind::Array { elem, len } => {
                let inner = self.resolve_type_shared(elem)?;
                if matches!(
                    inner,
                    Ty::Void | Ty::Sampler2d | Ty::Sampler2dArrayShadow | Ty::Sampler2dArray | Ty::RuntimeArray { .. }
                ) {
                    return Err(err(
                        ErrorCode::TypeMismatch,
                        &te.span,
                        format!("invalid array element type `{inner}`"),
                    ));
                }
                let Some(len_expr) = len else {
                    return Err(err(ErrorCode::TypeMismatch, &te.span, "unsized array `[T]` is not allowed here"));
                };
                let prev = self.mode;
                self.mode = CheckMode::PureConst;
                let len_ir = self.check_expr(len_expr);
                self.mode = prev;
                let n = match len_ir?.kind {
                    IrExprKind::Const(IrConstVal::I32(v)) if v > 0 => v as u32,
                    IrExprKind::Const(IrConstVal::U32(v)) if v > 0 => v,
                    _ => return Err(err(ErrorCode::TypeMismatch, &len_expr.span, "array length must be a positive constant integer")),
                };
                if n > MAX_ARRAY_LEN {
                    return Err(err(
                        ErrorCode::LimitExceeded,
                        &len_expr.span,
                        format!("array length {n} exceeds limit ({MAX_ARRAY_LEN})"),
                    ));
                }
                Ok(Ty::Array { elem: Box::new(inner), len: n })
            }
        }
    }
}

fn stmts_always_return(stmts: &[IrStmt], is_void: bool) -> bool {
    for s in stmts {
        match s {
            IrStmt::Return(_) => return true,
            IrStmt::Discard if is_void => return true,
            IrStmt::If { then_body, else_body, .. }
                if !else_body.is_empty() && stmts_always_return(then_body, is_void) && stmts_always_return(else_body, is_void) =>
            {
                return true;
            }
            _ => {}
        }
    }
    false
}
