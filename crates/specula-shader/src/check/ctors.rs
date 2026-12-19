//! Vector and matrix constructors.

use super::builtins::check_cast;
use super::err;
use super::fn_check::FnChecker;
use crate::ast::AssignOp;
use crate::diag::{ErrorCode, ShaderError, Span};
use crate::ir::{IrConstVal, IrExpr, IrExprKind, IrStmt};
use crate::types::{Scalar, Ty};

pub(crate) fn check_vec_ctor(target: Ty, mut args: Vec<IrExpr>, span: &Span) -> Result<IrExpr, ShaderError> {
    let Ty::Vec { scalar, len } = target else { unreachable!() };
    if args.len() == 1 {
        let a = args.pop().unwrap();
        if a.ty == target {
            return Ok(a);
        }
        if matches!(a.ty, Ty::Vec { len: l, .. } if l == len) {
            return check_cast(a, target, span);
        }
        if a.ty == Ty::Scalar(scalar) {
            if let IrExprKind::Const(v) = a.kind {
                return Ok(IrExpr { ty: target.clone(), kind: IrExprKind::Const(IrConstVal::Composite(target, vec![v; len as usize])) });
            }
            return Ok(IrExpr { ty: target.clone(), kind: IrExprKind::Construct { ty: target, args: vec![a] } });
        }
        return Err(err(ErrorCode::TypeMismatch, span, format!("cannot construct `{target}` from `{}`", a.ty)));
    }

    let mut total = 0usize;
    let mut all_const = true;
    for a in &args {
        match a.ty {
            Ty::Scalar(s) if s == scalar => total = total.saturating_add(1),
            Ty::Vec { scalar: s, len: l } if s == scalar => total = total.saturating_add(l as usize),
            _ => return Err(err(ErrorCode::TypeMismatch, span, format!("invalid component `{}` for `{target}`", a.ty))),
        }
        if !matches!(a.kind, IrExprKind::Const(_)) {
            all_const = false;
        }
    }
    if total != len as usize {
        return Err(err(ErrorCode::TypeMismatch, span, format!("`{target}` expects {len} components, got {total}")));
    }
    if all_const {
        let mut flat = Vec::with_capacity(len as usize);
        for a in args {
            match a.kind {
                IrExprKind::Const(IrConstVal::Composite(_, vs)) => flat.extend(vs),
                IrExprKind::Const(v) => flat.push(v),
                _ => unreachable!(),
            }
        }
        return Ok(IrExpr { ty: target.clone(), kind: IrExprKind::Const(IrConstVal::Composite(target, flat)) });
    }
    Ok(IrExpr { ty: target.clone(), kind: IrExprKind::Construct { ty: target, args } })
}

pub(crate) fn check_mat_ctor(fc: &mut FnChecker<'_, '_>, n: u8, mut args: Vec<IrExpr>, span: &Span) -> Result<IrExpr, ShaderError> {
    let target = Ty::mat(n);
    let col_ty = Ty::vec(Scalar::F32, n);
    if args.len() == 1 {
        let a = args.pop().unwrap();
        if a.ty == target {
            return Ok(a);
        }
        if a.ty == Ty::Scalar(Scalar::F32) {
            let mut cols = Vec::with_capacity(n as usize);
            let zero = IrExpr { ty: Ty::Scalar(Scalar::F32), kind: IrExprKind::Const(IrConstVal::F32(0.0)) };
            let diag = match a.kind {
                IrExprKind::Const(_) => a,
                _ => {
                    let id = fc.alloc_temp(Ty::Scalar(Scalar::F32), false);
                    fc.pending_stmts.push(IrStmt::Store {
                        target: IrExpr { ty: Ty::Scalar(Scalar::F32), kind: IrExprKind::Local(id) },
                        op: AssignOp::Assign,
                        value: a,
                    });
                    IrExpr { ty: Ty::Scalar(Scalar::F32), kind: IrExprKind::Local(id) }
                }
            };
            for c in 0..n {
                let comps: Vec<IrExpr> = (0..n).map(|r| if r == c { diag.clone() } else { zero.clone() }).collect();
                cols.push(make_vec_or_const(col_ty.clone(), comps));
            }
            return Ok(make_mat_or_const(target, cols));
        }
        if let Ty::Mat { cols: m, .. } = a.ty {
            let src = match a.kind {
                IrExprKind::Local(_) | IrExprKind::Param(_) | IrExprKind::Const(_) => a,
                _ => {
                    let id = fc.alloc_temp(a.ty.clone(), false);
                    fc.pending_stmts.push(IrStmt::Store {
                        target: IrExpr { ty: a.ty.clone(), kind: IrExprKind::Local(id) },
                        op: AssignOp::Assign,
                        value: a,
                    });
                    IrExpr { ty: Ty::mat(m), kind: IrExprKind::Local(id) }
                }
            };
            let mut cols = Vec::with_capacity(n as usize);
            for c in 0..n {
                if c < m {
                    let src_col = IrExpr {
                        ty: Ty::vec(Scalar::F32, m),
                        kind: IrExprKind::Index {
                            base: Box::new(src.clone()),
                            index: Box::new(IrExpr { ty: Ty::Scalar(Scalar::I32), kind: IrExprKind::Const(IrConstVal::I32(c as i32)) }),
                            nonuniform: false,
                        },
                    };
                    if n < m {
                        let indices: Vec<u8> = (0..n).collect();
                        cols.push(IrExpr { ty: col_ty.clone(), kind: IrExprKind::Swizzle { base: Box::new(src_col), indices } });
                    } else {
                        let zero = IrExpr { ty: Ty::Scalar(Scalar::F32), kind: IrExprKind::Const(IrConstVal::F32(0.0)) };
                        let mut parts = vec![src_col];
                        for _ in m..n {
                            parts.push(zero.clone());
                        }
                        cols.push(IrExpr { ty: col_ty.clone(), kind: IrExprKind::Construct { ty: col_ty.clone(), args: parts } });
                    }
                } else {
                    let comps: Vec<IrExpr> = (0..n)
                        .map(|r| IrExpr {
                            ty: Ty::Scalar(Scalar::F32),
                            kind: IrExprKind::Const(IrConstVal::F32(if r == c { 1.0 } else { 0.0 })),
                        })
                        .collect();
                    cols.push(make_vec_or_const(col_ty.clone(), comps));
                }
            }
            return Ok(make_mat_or_const(target, cols));
        }
        return Err(err(ErrorCode::TypeMismatch, span, format!("cannot construct `{target}` from `{}`", a.ty)));
    }

    if args.len() == n as usize && args.iter().all(|a| a.ty == col_ty) {
        return Ok(make_mat_or_const(target, args));
    }
    if args.len() == (n * n) as usize && args.iter().all(|a| a.ty == Ty::Scalar(Scalar::F32)) {
        let mut cols = Vec::with_capacity(n as usize);
        let mut it = args.into_iter();
        for _ in 0..n {
            let chunk: Vec<IrExpr> = (0..n).map(|_| it.next().unwrap()).collect();
            cols.push(make_vec_or_const(col_ty.clone(), chunk));
        }
        return Ok(make_mat_or_const(target, cols));
    }
    Err(err(ErrorCode::TypeMismatch, span, format!("invalid arguments to `{target}` constructor")))
}

fn make_vec_or_const(ty: Ty, comps: Vec<IrExpr>) -> IrExpr {
    if comps.iter().all(|c| matches!(c.kind, IrExprKind::Const(_))) {
        let vals = comps.into_iter().map(|c| match c.kind { IrExprKind::Const(v) => v, _ => unreachable!() }).collect();
        IrExpr { ty: ty.clone(), kind: IrExprKind::Const(IrConstVal::Composite(ty, vals)) }
    } else {
        IrExpr { ty: ty.clone(), kind: IrExprKind::Construct { ty, args: comps } }
    }
}

fn make_mat_or_const(ty: Ty, cols: Vec<IrExpr>) -> IrExpr {
    if cols.iter().all(|c| matches!(c.kind, IrExprKind::Const(_))) {
        let vals = cols.into_iter().map(|c| match c.kind { IrExprKind::Const(v) => v, _ => unreachable!() }).collect();
        IrExpr { ty: ty.clone(), kind: IrExprKind::Const(IrConstVal::Composite(ty, vals)) }
    } else {
        IrExpr { ty: ty.clone(), kind: IrExprKind::Construct { ty, args: cols } }
    }
}
