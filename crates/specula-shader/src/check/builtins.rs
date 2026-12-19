//! Operators, casts, type constructors, builtins, and stage checks.

use super::const_fold::{fold_binary, fold_builtin, fold_cast, fold_unary};
use super::ctors::{check_mat_ctor, check_vec_ctor};
use super::fn_check::{CheckMode, FnChecker};
use super::{err, splat_if_scalar};
use crate::ast::{BinOp, StageKind, UnOp};
use crate::diag::{ErrorCode, ShaderError, Span};
use crate::ir::*;
use crate::types::{Scalar, Ty};

pub(crate) fn check_unary(op: UnOp, expr: IrExpr, span: &Span) -> Result<IrExpr, ShaderError> {
    let valid = match op {
        UnOp::Neg => matches!(
            expr.ty,
            Ty::Scalar(Scalar::I32 | Scalar::F32)
                | Ty::Vec { scalar: Scalar::I32 | Scalar::F32, .. }
                | Ty::Mat { .. }
        ),
        UnOp::Not => expr.ty.is_bool_scalar_or_vec(),
        UnOp::BitNot => expr.ty.is_int_scalar_or_vec(),
    };
    if !valid {
        return Err(err(ErrorCode::TypeMismatch, span, format!("unary `{op:?}` cannot be applied to `{}`", expr.ty)));
    }
    if let IrExprKind::Const(v) = &expr.kind {
        if let Some(folded) = fold_unary(op, v) {
            return Ok(IrExpr { ty: expr.ty, kind: IrExprKind::Const(folded) });
        }
        if op == UnOp::Neg {
            return Err(err(ErrorCode::TypeMismatch, span, "integer negation overflow"));
        }
    }
    Ok(IrExpr { ty: expr.ty.clone(), kind: IrExprKind::Unary { op, expr: Box::new(expr) } })
}

pub(crate) fn check_binary(op: BinOp, mut lhs: IrExpr, mut rhs: IrExpr, span: &Span) -> Result<IrExpr, ShaderError> {
    let out_ty = match op {
        BinOp::Add | BinOp::Sub | BinOp::Mul | BinOp::Div | BinOp::Rem => {
            if let (Ty::Mat { cols, rows }, Ty::Mat { cols: rc, rows: rr }) = (&lhs.ty, &rhs.ty) {
                if cols != rc || rows != rr {
                    return Err(err(ErrorCode::TypeMismatch, span, format!("matrix dimension mismatch: `{}` vs `{}`", lhs.ty, rhs.ty)));
                }
                if !matches!(op, BinOp::Add | BinOp::Sub | BinOp::Mul) {
                    return Err(err(ErrorCode::TypeMismatch, span, format!("unsupported matrix operator `{op:?}`")));
                }
                lhs.ty.clone()
            } else if let (Ty::Mat { cols, rows }, Ty::Vec { scalar: Scalar::F32, len }) = (&lhs.ty, &rhs.ty) {
                if op != BinOp::Mul || cols != len {
                    return Err(err(ErrorCode::TypeMismatch, span, format!("invalid `{}` op `{}`", lhs.ty, rhs.ty)));
                }
                Ty::vec(Scalar::F32, *rows)
            } else if let (Ty::Vec { scalar: Scalar::F32, len }, Ty::Mat { cols, rows }) = (&lhs.ty, &rhs.ty) {
                if op != BinOp::Mul || rows != len {
                    return Err(err(ErrorCode::TypeMismatch, span, format!("invalid `{}` op `{}`", lhs.ty, rhs.ty)));
                }
                Ty::vec(Scalar::F32, *cols)
            } else if matches!((&lhs.ty, &rhs.ty), (Ty::Mat { .. }, Ty::Scalar(Scalar::F32))) {
                if op == BinOp::Div {
                    let inv = IrExpr {
                        ty: Ty::Scalar(Scalar::F32),
                        kind: IrExprKind::Binary {
                            op: BinOp::Div,
                            lhs: Box::new(IrExpr { ty: Ty::Scalar(Scalar::F32), kind: IrExprKind::Const(IrConstVal::F32(1.0)) }),
                            rhs: Box::new(rhs),
                        },
                    };
                    return Ok(IrExpr {
                        ty: lhs.ty.clone(),
                        kind: IrExprKind::Binary { op: BinOp::Mul, lhs: Box::new(lhs), rhs: Box::new(inv) },
                    });
                }
                if op != BinOp::Mul {
                    return Err(err(ErrorCode::TypeMismatch, span, format!("invalid `{}` op `f32`", lhs.ty)));
                }
                lhs.ty.clone()
            } else if matches!((&lhs.ty, &rhs.ty), (Ty::Scalar(Scalar::F32), Ty::Mat { .. })) {
                if op != BinOp::Mul {
                    return Err(err(ErrorCode::TypeMismatch, span, format!("invalid `f32` op `{}`", rhs.ty)));
                }
                rhs.ty.clone()
            } else if lhs.ty == rhs.ty && lhs.ty.is_numeric_scalar_or_vec() {
                lhs.ty.clone()
            } else if let (Ty::Vec { scalar, .. }, Ty::Scalar(rs)) = (&lhs.ty, &rhs.ty) {
                if !scalar.is_numeric() || scalar != rs {
                    return Err(err(ErrorCode::TypeMismatch, span, format!("type mismatch `{}` vs `{}`", lhs.ty, rhs.ty)));
                }
                rhs = splat_if_scalar(rhs, &lhs.ty);
                lhs.ty.clone()
            } else if let (Ty::Scalar(ls), Ty::Vec { scalar, .. }) = (&lhs.ty, &rhs.ty) {
                if !scalar.is_numeric() || ls != scalar {
                    return Err(err(ErrorCode::TypeMismatch, span, format!("type mismatch `{}` vs `{}`", lhs.ty, rhs.ty)));
                }
                lhs = splat_if_scalar(lhs, &rhs.ty);
                rhs.ty.clone()
            } else {
                return Err(err(ErrorCode::TypeMismatch, span, format!("cannot apply arithmetic operator to `{}` and `{}`", lhs.ty, rhs.ty)));
            }
        }
        BinOp::BitAnd | BinOp::BitOr | BinOp::BitXor => {
            if lhs.ty == rhs.ty && lhs.ty.is_int_scalar_or_vec() {
                lhs.ty.clone()
            } else if let (Ty::Vec { scalar, .. }, Ty::Scalar(rs)) = (&lhs.ty, &rhs.ty) {
                if !scalar.is_int() || scalar != rs {
                    return Err(err(ErrorCode::TypeMismatch, span, format!("bitwise type mismatch `{}` vs `{}`", lhs.ty, rhs.ty)));
                }
                rhs = splat_if_scalar(rhs, &lhs.ty);
                lhs.ty.clone()
            } else if let (Ty::Scalar(ls), Ty::Vec { scalar, .. }) = (&lhs.ty, &rhs.ty) {
                if !scalar.is_int() || ls != scalar {
                    return Err(err(ErrorCode::TypeMismatch, span, format!("bitwise type mismatch `{}` vs `{}`", lhs.ty, rhs.ty)));
                }
                lhs = splat_if_scalar(lhs, &rhs.ty);
                rhs.ty.clone()
            } else {
                return Err(err(ErrorCode::TypeMismatch, span, format!("bitwise operator requires integer operands, got `{}` and `{}`", lhs.ty, rhs.ty)));
            }
        }
        BinOp::Shl | BinOp::Shr => {
            if !lhs.ty.is_int_scalar_or_vec() || !rhs.ty.is_int_scalar_or_vec() {
                return Err(err(ErrorCode::TypeMismatch, span, format!("shift requires integer operands, got `{}` and `{}`", lhs.ty, rhs.ty)));
            }
            match (lhs.ty.vec_len(), rhs.ty.vec_len()) {
                (Some(1), Some(1)) => lhs.ty.clone(),
                (Some(n), Some(1)) => {
                    let rs = rhs.ty.scalar_of().unwrap_or(Scalar::U32);
                    rhs = splat_if_scalar(rhs, &Ty::vec(rs, n));
                    lhs.ty.clone()
                }
                (Some(ln), Some(rn)) if ln == rn => lhs.ty.clone(),
                _ => return Err(err(ErrorCode::TypeMismatch, span, format!("shift length mismatch `{}` vs `{}`", lhs.ty, rhs.ty))),
            }
        }
        BinOp::Eq | BinOp::Ne => {
            let ok = lhs.ty == rhs.ty
                && matches!(lhs.ty, Ty::Scalar(_) | Ty::Vec { .. } | Ty::Mat { .. });
            if !ok {
                return Err(err(ErrorCode::TypeMismatch, span, format!("cannot compare `{}` and `{}`", lhs.ty, rhs.ty)));
            }
            Ty::Scalar(Scalar::Bool)
        }
        BinOp::Lt | BinOp::Le | BinOp::Gt | BinOp::Ge => {
            if lhs.ty != rhs.ty || !matches!(lhs.ty, Ty::Scalar(s) if s.is_numeric()) {
                return Err(err(ErrorCode::TypeMismatch, span, format!("ordered comparison requires matching numeric scalars, got `{}` and `{}`", lhs.ty, rhs.ty)));
            }
            Ty::Scalar(Scalar::Bool)
        }
        BinOp::And | BinOp::Or => {
            if lhs.ty != Ty::Scalar(Scalar::Bool) || rhs.ty != Ty::Scalar(Scalar::Bool) {
                return Err(err(ErrorCode::TypeMismatch, span, format!("logical operator requires `bool`, got `{}` and `{}`", lhs.ty, rhs.ty)));
            }
            Ty::Scalar(Scalar::Bool)
        }
    };

    if let (IrExprKind::Const(lv), IrExprKind::Const(rv)) = (&lhs.kind, &rhs.kind) {
        if let Some(folded) = fold_binary(op, lv, rv, &out_ty) {
            return Ok(IrExpr { ty: out_ty, kind: IrExprKind::Const(folded) });
        }
    }
    Ok(IrExpr { ty: out_ty, kind: IrExprKind::Binary { op, lhs: Box::new(lhs), rhs: Box::new(rhs) } })
}

pub(crate) fn check_cast(expr: IrExpr, target: Ty, span: &Span) -> Result<IrExpr, ShaderError> {
    if expr.ty == target {
        return Ok(expr);
    }
    let valid = match (&expr.ty, &target) {
        (Ty::Scalar(_), Ty::Scalar(_)) => true,
        (Ty::Vec { len: a, .. }, Ty::Vec { len: b, .. }) if a == b => true,
        _ => false,
    };
    if !valid {
        return Err(err(ErrorCode::TypeMismatch, span, format!("cannot cast `{}` to `{target}`", expr.ty)));
    }
    if let IrExprKind::Const(v) = &expr.kind {
        if let Some(folded) = fold_cast(v, &target) {
            return Ok(IrExpr { ty: target, kind: IrExprKind::Const(folded) });
        }
    }
    Ok(IrExpr { ty: target.clone(), kind: IrExprKind::Cast { expr: Box::new(expr), to: target } })
}

pub(crate) fn check_builtin_or_ctor(
    fc: &mut FnChecker<'_, '_>,
    name: &str,
    mut args: Vec<IrExpr>,
    span: &Span,
) -> Result<IrExpr, ShaderError> {
    let stage = fc.env.env().stage;
    // Scalar cast functions
    match name {
        "f32" | "i32" | "u32" | "bool" => {
            if args.len() != 1 {
                return Err(err(ErrorCode::TypeMismatch, span, format!("`{name}` expects 1 argument")));
            }
            let target = Ty::from_builtin_name(name).expect("scalar builtin");
            return check_cast(args.pop().expect("1 arg"), target, span);
        }
        "vec2" | "vec3" | "vec4" | "ivec2" | "ivec3" | "ivec4" | "uvec2" | "uvec3" | "uvec4"
        | "bvec2" | "bvec3" | "bvec4" => {
            let target = Ty::from_builtin_name(name).expect("vec builtin");
            return check_vec_ctor(target, args, span);
        }
        "mat2" | "mat3" | "mat4" => {
            let n = match name {
                "mat2" => 2u8,
                "mat3" => 3u8,
                _ => 4u8,
            };
            return check_mat_ctor(fc, n, args, span);
        }
        "nonuniform" => {
            return Err(err(
                ErrorCode::TypeMismatch,
                span,
                "`nonuniform(...)` can only be used inside a `[sampler2d]` index",
            ));
        }
        _ => {}
    }

    // Stage-only special builtins
    match name {
        "vertex_index" => {
            require_stage(stage, StageKind::Vertex, name, span)?;
            require_arity(name, &args, 0, span)?;
            return Ok(IrExpr { ty: Ty::Scalar(Scalar::I32), kind: IrExprKind::VertexIndex });
        }
        "instance_index" => {
            require_stage(stage, StageKind::Vertex, name, span)?;
            require_arity(name, &args, 0, span)?;
            return Ok(IrExpr { ty: Ty::Scalar(Scalar::I32), kind: IrExprKind::InstanceIndex });
        }
        "set_position" => {
            require_stage(stage, StageKind::Vertex, name, span)?;
            require_arity(name, &args, 1, span)?;
            if args[0].ty != Ty::vec(Scalar::F32, 4) {
                return Err(err(ErrorCode::TypeMismatch, span, format!("`set_position` expects `vec4`, got `{}`", args[0].ty)));
            }
            return Ok(IrExpr { ty: Ty::Void, kind: IrExprKind::SetPosition(Box::new(args.pop().unwrap())) });
        }
        "frag_coord" => {
            require_stage(stage, StageKind::Fragment, name, span)?;
            require_arity(name, &args, 0, span)?;
            return Ok(IrExpr { ty: Ty::vec(Scalar::F32, 4), kind: IrExprKind::FragCoord });
        }
        "ptr_to_uvec2" => {
            require_arity(name, &args, 1, span)?;
            if !matches!(args[0].ty, Ty::BufferPtr(_)) {
                return Err(err(ErrorCode::TypeMismatch, span, format!("`ptr_to_uvec2` expects buffer pointer, got `{}`", args[0].ty)));
            }
            return Ok(IrExpr { ty: Ty::vec(Scalar::U32, 2), kind: IrExprKind::PtrToUvec2 { expr: Box::new(args.pop().unwrap()) } });
        }
        "select" => {
            require_arity(name, &args, 3, span)?;
            let cond = args.remove(0);
            let t = args.remove(0);
            let e = args.remove(0);
            if t.ty != e.ty {
                return Err(err(ErrorCode::TypeMismatch, span, format!("`select` value types differ: `{}` vs `{}`", t.ty, e.ty)));
            }
            let ok = match (&cond.ty, &t.ty) {
                (Ty::Scalar(Scalar::Bool), ty) => !matches!(ty, Ty::Void | Ty::Sampler2d | Ty::Sampler2dArrayShadow | Ty::Sampler2dArray | Ty::RuntimeArray { .. }),
                (Ty::Vec { scalar: Scalar::Bool, len: cl }, Ty::Vec { len: vl, .. }) => cl == vl,
                _ => false,
            };
            if !ok {
                return Err(err(ErrorCode::TypeMismatch, span, format!("invalid `select` types: `{}`, `{}`, `{}`", cond.ty, t.ty, e.ty)));
            }
            if let IrExprKind::Const(IrConstVal::Bool(b)) = cond.kind {
                return Ok(if b { t } else { e });
            }
            return Ok(IrExpr { ty: t.ty.clone(), kind: IrExprKind::Select { cond: Box::new(cond), then_val: Box::new(t), else_val: Box::new(e) } });
        }
        _ => {}
    }

    if name == "mix" && args.len() == 3 && matches!(args[2].ty, Ty::Vec { scalar: Scalar::Bool, .. }) {
        if args[0].ty != args[1].ty || !args[0].ty.is_float_or_fvec() {
            return Err(err(ErrorCode::TypeMismatch, span, "`mix` expects matching `f32`/`vecN` for first two args"));
        }
        if args[0].ty.vec_len() != args[2].ty.vec_len() {
            return Err(err(ErrorCode::TypeMismatch, span, "`mix` bvec selector length mismatch"));
        }
        let a = args.remove(0);
        let b = args.remove(0);
        let sel = args.remove(0);
        if let (
            IrExprKind::Const(IrConstVal::Composite(_, ca)),
            IrExprKind::Const(IrConstVal::Composite(_, cb)),
            IrExprKind::Const(IrConstVal::Composite(_, cs)),
        ) = (&a.kind, &b.kind, &sel.kind)
        {
            let mut out = Vec::with_capacity(ca.len());
            for ((va, vb), vs) in ca.iter().zip(cb.iter()).zip(cs.iter()) {
                let IrConstVal::Bool(flag) = vs else { unreachable!() };
                out.push(if *flag { vb.clone() } else { va.clone() });
            }
            return Ok(IrExpr { ty: a.ty.clone(), kind: IrExprKind::Const(IrConstVal::Composite(a.ty, out)) });
        }
        return Ok(IrExpr {
            ty: a.ty.clone(),
            kind: IrExprKind::Select { cond: Box::new(sel), then_val: Box::new(b), else_val: Box::new(a) },
        });
    }

    if fc.mode == CheckMode::SpecConst {
        return Err(err(ErrorCode::TypeMismatch, span, format!("builtin `{name}` is not allowed in `#[spec]` constant expressions")));
    }

    let (op, out_ty, norm_args) = check_ir_builtin(stage, name, args, span)?;
    if norm_args.iter().all(|a| matches!(a.kind, IrExprKind::Const(_))) {
        let vals: Vec<IrConstVal> = norm_args
            .iter()
            .map(|a| match &a.kind {
                IrExprKind::Const(v) => v.clone(),
                _ => unreachable!(),
            })
            .collect();
        if let Some(folded) = fold_builtin(op, &vals, &out_ty) {
            return Ok(IrExpr { ty: out_ty, kind: IrExprKind::Const(folded) });
        }
    }
    Ok(IrExpr { ty: out_ty, kind: IrExprKind::Builtin { op, args: norm_args } })
}

fn check_ir_builtin(
    stage: StageKind,
    name: &str,
    mut args: Vec<IrExpr>,
    span: &Span,
) -> Result<(IrBuiltin, Ty, Vec<IrExpr>), ShaderError> {
    match name {
        "abs" | "sign" => {
            require_arity(name, &args, 1, span)?;
            let ty = args[0].ty.clone();
            if !matches!(ty, Ty::Scalar(Scalar::F32 | Scalar::I32) | Ty::Vec { scalar: Scalar::F32 | Scalar::I32, .. }) {
                return Err(err(ErrorCode::TypeMismatch, span, format!("`{name}` expects float or signed int scalar/vec, got `{ty}`")));
            }
            let op = if name == "abs" { IrBuiltin::Abs } else { IrBuiltin::Sign };
            Ok((op, ty, args))
        }
        "floor" | "ceil" | "round" | "trunc" | "fract" | "sqrt" | "inversesqrt" | "exp" | "exp2" | "log"
        | "log2" | "sin" | "cos" | "tan" | "asin" | "acos" => {
            require_arity(name, &args, 1, span)?;
            let ty = args[0].ty.clone();
            if !ty.is_float_or_fvec() {
                return Err(err(ErrorCode::TypeMismatch, span, format!("`{name}` expects `f32` or `vecN`, got `{ty}`")));
            }
            let op = match name {
                "floor" => IrBuiltin::Floor,
                "ceil" => IrBuiltin::Ceil,
                "round" => IrBuiltin::Round,
                "trunc" => IrBuiltin::Trunc,
                "fract" => IrBuiltin::Fract,
                "sqrt" => IrBuiltin::Sqrt,
                "inversesqrt" => IrBuiltin::InverseSqrt,
                "exp" => IrBuiltin::Exp,
                "exp2" => IrBuiltin::Exp2,
                "log" => IrBuiltin::Log,
                "log2" => IrBuiltin::Log2,
                "sin" => IrBuiltin::Sin,
                "cos" => IrBuiltin::Cos,
                "tan" => IrBuiltin::Tan,
                "asin" => IrBuiltin::Asin,
                _ => IrBuiltin::Acos,
            };
            Ok((op, ty, args))
        }
        "atan" => {
            if args.len() == 1 {
                let ty = args[0].ty.clone();
                if !ty.is_float_or_fvec() {
                    return Err(err(ErrorCode::TypeMismatch, span, format!("`atan` expects `f32` or `vecN`, got `{ty}`")));
                }
                Ok((IrBuiltin::Atan, ty, args))
            } else if args.len() == 2 {
                if args[0].ty != args[1].ty || !args[0].ty.is_float_or_fvec() {
                    return Err(err(ErrorCode::TypeMismatch, span, "`atan(y, x)` expects matching `f32`/`vecN`"));
                }
                let ty = args[0].ty.clone();
                Ok((IrBuiltin::Atan2, ty, args))
            } else {
                Err(err(ErrorCode::TypeMismatch, span, "`atan` expects 1 or 2 arguments"))
            }
        }
        "atan2" => {
            require_arity(name, &args, 2, span)?;
            if args[0].ty != args[1].ty || !args[0].ty.is_float_or_fvec() {
                return Err(err(ErrorCode::TypeMismatch, span, "`atan2(y, x)` expects matching `f32`/`vecN`"));
            }
            let ty = args[0].ty.clone();
            Ok((IrBuiltin::Atan2, ty, args))
        }
        "dfdx" | "dfdy" | "fwidth" => {
            require_stage(stage, StageKind::Fragment, name, span)?;
            require_arity(name, &args, 1, span)?;
            let ty = args[0].ty.clone();
            if !ty.is_float_or_fvec() {
                return Err(err(ErrorCode::TypeMismatch, span, format!("`{name}` expects `f32` or `vecN`, got `{ty}`")));
            }
            let op = match name {
                "dfdx" => IrBuiltin::Dfdx,
                "dfdy" => IrBuiltin::Dfdy,
                _ => IrBuiltin::Fwidth,
            };
            Ok((op, ty, args))
        }
        "normalize" => {
            require_arity(name, &args, 1, span)?;
            let ty = args[0].ty.clone();
            if !ty.is_float_or_fvec() {
                return Err(err(ErrorCode::TypeMismatch, span, format!("`normalize` expects `f32` or `vecN`, got `{ty}`")));
            }
            Ok((IrBuiltin::Normalize, ty, args))
        }
        "length" => {
            require_arity(name, &args, 1, span)?;
            if !args[0].ty.is_float_or_fvec() {
                return Err(err(ErrorCode::TypeMismatch, span, format!("`length` expects `f32` or `vecN`, got `{}`", args[0].ty)));
            }
            Ok((IrBuiltin::Length, Ty::Scalar(Scalar::F32), args))
        }
        "distance" | "dot" => {
            require_arity(name, &args, 2, span)?;
            if args[0].ty != args[1].ty || !args[0].ty.is_float_or_fvec() {
                return Err(err(ErrorCode::TypeMismatch, span, format!("`{name}` expects matching `f32`/`vecN`")));
            }
            let op = if name == "distance" { IrBuiltin::Distance } else { IrBuiltin::Dot };
            Ok((op, Ty::Scalar(Scalar::F32), args))
        }
        "cross" => {
            require_arity(name, &args, 2, span)?;
            let v3 = Ty::vec(Scalar::F32, 3);
            if args[0].ty != v3 || args[1].ty != v3 {
                return Err(err(ErrorCode::TypeMismatch, span, "`cross` expects `(vec3, vec3)`"));
            }
            Ok((IrBuiltin::Cross, v3, args))
        }
        "reflect" => {
            require_arity(name, &args, 2, span)?;
            if args[0].ty != args[1].ty || !args[0].ty.is_float_or_fvec() {
                return Err(err(ErrorCode::TypeMismatch, span, "`reflect` expects matching `f32`/`vecN`"));
            }
            let ty = args[0].ty.clone();
            Ok((IrBuiltin::Reflect, ty, args))
        }
        "refract" => {
            require_arity(name, &args, 3, span)?;
            if args[0].ty != args[1].ty || !args[0].ty.is_float_or_fvec() || args[2].ty != Ty::Scalar(Scalar::F32) {
                return Err(err(ErrorCode::TypeMismatch, span, "`refract` expects `(vecN, vecN, f32)`"));
            }
            let ty = args[0].ty.clone();
            Ok((IrBuiltin::Refract, ty, args))
        }
        "transpose" => {
            require_arity(name, &args, 1, span)?;
            if !matches!(args[0].ty, Ty::Mat { .. }) {
                return Err(err(ErrorCode::TypeMismatch, span, format!("`transpose` expects matrix, got `{}`", args[0].ty)));
            }
            let ty = args[0].ty.clone();
            Ok((IrBuiltin::Transpose, ty, args))
        }
        "pow" | "mod" => {
            require_arity(name, &args, 2, span)?;
            let ty = unify_vec_or_scalar(&args[0].ty, &args[1].ty, true, name, span)?;
            args[0] = splat_if_scalar(args[0].clone(), &ty);
            args[1] = splat_if_scalar(args[1].clone(), &ty);
            let op = if name == "pow" { IrBuiltin::Pow } else { IrBuiltin::Mod };
            Ok((op, ty, args))
        }
        "min" | "max" => {
            require_arity(name, &args, 2, span)?;
            let ty = unify_vec_or_scalar(&args[0].ty, &args[1].ty, false, name, span)?;
            args[0] = splat_if_scalar(args[0].clone(), &ty);
            args[1] = splat_if_scalar(args[1].clone(), &ty);
            let op = if name == "min" { IrBuiltin::Min } else { IrBuiltin::Max };
            Ok((op, ty, args))
        }
        "clamp" => {
            require_arity(name, &args, 3, span)?;
            let ty = args[0].ty.clone();
            if !ty.is_numeric_scalar_or_vec() {
                return Err(err(ErrorCode::TypeMismatch, span, format!("`clamp` expects numeric scalar or vector, got `{ty}`")));
            }
            let s = ty.scalar_of().unwrap();
            for i in 1..=2 {
                if args[i].ty != ty && args[i].ty != Ty::Scalar(s) {
                    return Err(err(ErrorCode::TypeMismatch, span, format!("`clamp` bound `{}` incompatible with `{ty}`", args[i].ty)));
                }
                args[i] = splat_if_scalar(args[i].clone(), &ty);
            }
            Ok((IrBuiltin::Clamp, ty, args))
        }
        "step" => {
            require_arity(name, &args, 2, span)?;
            let ty = args[1].ty.clone();
            if !ty.is_float_or_fvec() {
                return Err(err(ErrorCode::TypeMismatch, span, format!("`step` expects float/vecN, got `{ty}`")));
            }
            if args[0].ty != ty && args[0].ty != Ty::Scalar(Scalar::F32) {
                return Err(err(ErrorCode::TypeMismatch, span, format!("`step` edge `{}` incompatible with `{ty}`", args[0].ty)));
            }
            args[0] = splat_if_scalar(args[0].clone(), &ty);
            Ok((IrBuiltin::Step, ty, args))
        }
        "smoothstep" => {
            require_arity(name, &args, 3, span)?;
            let ty = args[2].ty.clone();
            if !ty.is_float_or_fvec() {
                return Err(err(ErrorCode::TypeMismatch, span, format!("`smoothstep` expects float/vecN, got `{ty}`")));
            }
            for i in 0..2 {
                if args[i].ty != ty && args[i].ty != Ty::Scalar(Scalar::F32) {
                    return Err(err(ErrorCode::TypeMismatch, span, format!("`smoothstep` bound `{}` incompatible with `{ty}`", args[i].ty)));
                }
                args[i] = splat_if_scalar(args[i].clone(), &ty);
            }
            Ok((IrBuiltin::Smoothstep, ty, args))
        }
        "mix" => {
            require_arity(name, &args, 3, span)?;
            if args[0].ty != args[1].ty || !args[0].ty.is_float_or_fvec() {
                return Err(err(ErrorCode::TypeMismatch, span, "`mix` expects matching `f32`/`vecN` for first two args"));
            }
            let ty = args[0].ty.clone();
            if args[2].ty != ty && args[2].ty != Ty::Scalar(Scalar::F32) {
                return Err(err(ErrorCode::TypeMismatch, span, format!("`mix` factor `{}` incompatible with `{ty}`", args[2].ty)));
            }
            args[2] = splat_if_scalar(args[2].clone(), &ty);
            Ok((IrBuiltin::Mix, ty, args))
        }
        "less_than" | "lessThan" | "less_than_equal" | "lessThanEqual" | "greater_than" | "greaterThan"
        | "greater_than_equal" | "greaterThanEqual" | "equal" | "not_equal" | "notEqual" => {
            require_arity(name, &args, 2, span)?;
            let is_eq = matches!(name, "equal" | "not_equal" | "notEqual");
            let ok = args[0].ty == args[1].ty
                && matches!(args[0].ty, Ty::Vec { scalar, .. } if scalar.is_numeric() || (is_eq && scalar == Scalar::Bool));
            if !ok {
                return Err(err(ErrorCode::TypeMismatch, span, format!("`{name}` expects matching vectors, got `{}` and `{}`", args[0].ty, args[1].ty)));
            }
            let len = args[0].ty.vec_len().unwrap();
            let op = match name {
                "less_than" | "lessThan" => IrBuiltin::LessThan,
                "less_than_equal" | "lessThanEqual" => IrBuiltin::LessThanEqual,
                "greater_than" | "greaterThan" => IrBuiltin::GreaterThan,
                "greater_than_equal" | "greaterThanEqual" => IrBuiltin::GreaterThanEqual,
                "equal" => IrBuiltin::Equal,
                _ => IrBuiltin::NotEqual,
            };
            Ok((op, Ty::vec(Scalar::Bool, len), args))
        }
        "all" | "any" | "not" => {
            require_arity(name, &args, 1, span)?;
            let Ty::Vec { scalar: Scalar::Bool, len } = args[0].ty else {
                return Err(err(ErrorCode::TypeMismatch, span, format!("`{name}` expects `bvecN`, got `{}`", args[0].ty)));
            };
            let (op, out_ty) = match name {
                "all" => (IrBuiltin::All, Ty::Scalar(Scalar::Bool)),
                "any" => (IrBuiltin::Any, Ty::Scalar(Scalar::Bool)),
                _ => (IrBuiltin::Not, Ty::vec(Scalar::Bool, len)),
            };
            Ok((op, out_ty, args))
        }
        "bitcast_f32" => {
            require_arity(name, &args, 1, span)?;
            if args[0].ty != Ty::Scalar(Scalar::U32) {
                return Err(err(ErrorCode::TypeMismatch, span, "`bitcast_f32` expects `u32`"));
            }
            Ok((IrBuiltin::BitcastF32, Ty::Scalar(Scalar::F32), args))
        }
        "bitcast_u32" => {
            require_arity(name, &args, 1, span)?;
            if args[0].ty != Ty::Scalar(Scalar::F32) {
                return Err(err(ErrorCode::TypeMismatch, span, "`bitcast_u32` expects `f32`"));
            }
            Ok((IrBuiltin::BitcastU32, Ty::Scalar(Scalar::U32), args))
        }
        "bitcast_vec4" => {
            require_arity(name, &args, 1, span)?;
            if args[0].ty != Ty::vec(Scalar::U32, 4) {
                return Err(err(ErrorCode::TypeMismatch, span, "`bitcast_vec4` expects `uvec4`"));
            }
            Ok((IrBuiltin::BitcastVec4, Ty::vec(Scalar::F32, 4), args))
        }
        "unpack_half2x16" => {
            require_arity(name, &args, 1, span)?;
            if args[0].ty != Ty::Scalar(Scalar::U32) {
                return Err(err(ErrorCode::TypeMismatch, span, "`unpack_half2x16` expects `u32`"));
            }
            Ok((IrBuiltin::UnpackHalf2x16, Ty::vec(Scalar::F32, 2), args))
        }
        "sample" => {
            require_stage(stage, StageKind::Fragment, name, span)?;
            require_arity(name, &args, 2, span)?;
            if args[0].ty != Ty::Sampler2d || args[1].ty != Ty::vec(Scalar::F32, 2) {
                return Err(err(ErrorCode::TypeMismatch, span, "`sample` expects `(sampler2d, vec2)`"));
            }
            Ok((IrBuiltin::Sample, Ty::vec(Scalar::F32, 4), args))
        }
        "sample_lod" => {
            require_arity(name, &args, 3, span)?;
            if args[0].ty != Ty::Sampler2d || args[1].ty != Ty::vec(Scalar::F32, 2) || args[2].ty != Ty::Scalar(Scalar::F32) {
                return Err(err(ErrorCode::TypeMismatch, span, "`sample_lod` expects `(sampler2d, vec2, f32)`"));
            }
            Ok((IrBuiltin::SampleLod, Ty::vec(Scalar::F32, 4), args))
        }
        "sample_grad" => {
            require_arity(name, &args, 4, span)?;
            let v2 = Ty::vec(Scalar::F32, 2);
            if args[0].ty != Ty::Sampler2d || args[1].ty != v2 || args[2].ty != v2 || args[3].ty != v2 {
                return Err(err(ErrorCode::TypeMismatch, span, "`sample_grad` expects `(sampler2d, vec2, vec2, vec2)`"));
            }
            Ok((IrBuiltin::SampleGrad, Ty::vec(Scalar::F32, 4), args))
        }
        "sample_shadow" => {
            require_stage(stage, StageKind::Fragment, name, span)?;
            require_arity(name, &args, 2, span)?;
            if args[0].ty != Ty::Sampler2dArrayShadow || args[1].ty != Ty::vec(Scalar::F32, 4) {
                return Err(err(ErrorCode::TypeMismatch, span, "`sample_shadow` expects `(sampler2d_array_shadow, vec4)`"));
            }
            Ok((IrBuiltin::SampleShadow, Ty::Scalar(Scalar::F32), args))
        }
        "gather" => {
            require_arity(name, &args, 3, span)?;
            if args[0].ty != Ty::Sampler2d || args[1].ty != Ty::vec(Scalar::F32, 2) || args[2].ty != Ty::Scalar(Scalar::I32) {
                return Err(err(ErrorCode::TypeMismatch, span, "`gather` expects `(sampler2d, vec2, i32)`"));
            }
            Ok((IrBuiltin::Gather, Ty::vec(Scalar::F32, 4), args))
        }
        "gather_offset" => {
            require_arity(name, &args, 4, span)?;
            if args[0].ty != Ty::Sampler2d
                || args[1].ty != Ty::vec(Scalar::F32, 2)
                || args[2].ty != Ty::vec(Scalar::I32, 2)
                || args[3].ty != Ty::Scalar(Scalar::I32)
            {
                return Err(err(ErrorCode::TypeMismatch, span, "`gather_offset` expects `(sampler2d, vec2, ivec2, i32)`"));
            }
            if !matches!(args[2].kind, IrExprKind::Const(_)) {
                return Err(err(ErrorCode::TypeMismatch, span, "`gather_offset` offset must be a constant `ivec2`"));
            }
            Ok((IrBuiltin::GatherOffset, Ty::vec(Scalar::F32, 4), args))
        }
        "texel_fetch" => {
            require_arity(name, &args, 3, span)?;
            if args[0].ty != Ty::Sampler2d || args[1].ty != Ty::vec(Scalar::I32, 2) || args[2].ty != Ty::Scalar(Scalar::I32) {
                return Err(err(ErrorCode::TypeMismatch, span, "`texel_fetch` expects `(sampler2d, ivec2, i32)`"));
            }
            Ok((IrBuiltin::TexelFetch, Ty::vec(Scalar::F32, 4), args))
        }
        "texture_size" => {
            require_arity(name, &args, 2, span)?;
            if args[1].ty != Ty::Scalar(Scalar::I32) {
                return Err(err(ErrorCode::TypeMismatch, span, "`texture_size` lod must be `i32`"));
            }
            let out_ty = match args[0].ty {
                Ty::Sampler2d => Ty::vec(Scalar::I32, 2),
                Ty::Sampler2dArrayShadow => Ty::vec(Scalar::I32, 3),
                _ => return Err(err(ErrorCode::TypeMismatch, span, "`texture_size` expects `sampler2d` or `sampler2d_array_shadow`")),
            };
            Ok((IrBuiltin::TextureSize, out_ty, args))
        }
        _ => Err(err(ErrorCode::UnknownSymbol, span, format!("unknown function or builtin `{name}`"))),
    }
}

fn unify_vec_or_scalar(a: &Ty, b: &Ty, float_only: bool, name: &str, span: &Span) -> Result<Ty, ShaderError> {
    let ok_ty = |t: &Ty| if float_only { t.is_float_or_fvec() } else { t.is_numeric_scalar_or_vec() };
    if a == b && ok_ty(a) {
        return Ok(a.clone());
    }
    if let (Ty::Vec { scalar, .. }, Ty::Scalar(s)) = (a, b) {
        if scalar == s && ok_ty(a) {
            return Ok(a.clone());
        }
    }
    if let (Ty::Scalar(s), Ty::Vec { scalar, .. }) = (a, b) {
        if scalar == s && ok_ty(b) {
            return Ok(b.clone());
        }
    }
    Err(err(ErrorCode::TypeMismatch, span, format!("`{name}` incompatible argument types `{a}` and `{b}`")))
}

fn require_arity(name: &str, args: &[IrExpr], n: usize, span: &Span) -> Result<(), ShaderError> {
    if args.len() != n {
        return Err(err(ErrorCode::TypeMismatch, span, format!("`{name}` expects {n} arguments, got {}", args.len())));
    }
    Ok(())
}

fn require_stage(have: StageKind, need: StageKind, name: &str, span: &Span) -> Result<(), ShaderError> {
    if have != need {
        return Err(err(
            ErrorCode::InvalidStage,
            span,
            format!("`{name}` is only valid in `{}` shaders", need.as_str()),
        ));
    }
    Ok(())
}
