//! Compile-time constant folding using deterministic `specula_core::dmath`.

use crate::ast::{BinOp, UnOp};
use crate::ir::{IrBuiltin, IrConstVal};
use crate::types::{Scalar, Ty};
use specula_core::dmath;

pub(crate) fn fold_unary(op: UnOp, val: &IrConstVal) -> Option<IrConstVal> {
    match (op, val) {
        (UnOp::Neg, IrConstVal::I32(v)) => v.checked_neg().map(IrConstVal::I32),
        (UnOp::Neg, IrConstVal::F32(v)) => Some(IrConstVal::F32(-*v)),
        (UnOp::Not, IrConstVal::Bool(b)) => Some(IrConstVal::Bool(!*b)),
        (UnOp::BitNot, IrConstVal::I32(v)) => Some(IrConstVal::I32(!*v)),
        (UnOp::BitNot, IrConstVal::U32(v)) => Some(IrConstVal::U32(!*v)),
        (op, IrConstVal::Composite(ty, elems)) => {
            let mut out = Vec::with_capacity(elems.len());
            for e in elems {
                out.push(fold_unary(op, e)?);
            }
            Some(IrConstVal::Composite(ty.clone(), out))
        }
        _ => None,
    }
}

pub(crate) fn fold_cast(val: &IrConstVal, target: &Ty) -> Option<IrConstVal> {
    match (val, target) {
        (v, Ty::Scalar(s)) => fold_scalar_cast(v, *s),
        (IrConstVal::Composite(_, elems), Ty::Vec { scalar, len }) if elems.len() == *len as usize => {
            let mut out = Vec::with_capacity(elems.len());
            for e in elems {
                out.push(fold_scalar_cast(e, *scalar)?);
            }
            Some(IrConstVal::Composite(target.clone(), out))
        }
        _ => None,
    }
}

fn fold_scalar_cast(val: &IrConstVal, target: Scalar) -> Option<IrConstVal> {
    Some(match (val, target) {
        (IrConstVal::Bool(b), Scalar::Bool) => IrConstVal::Bool(*b),
        (IrConstVal::Bool(b), Scalar::I32) => IrConstVal::I32(i32::from(*b)),
        (IrConstVal::Bool(b), Scalar::U32) => IrConstVal::U32(u32::from(*b)),
        (IrConstVal::Bool(b), Scalar::F32) => IrConstVal::F32(if *b { 1.0 } else { 0.0 }),
        (IrConstVal::I32(v), Scalar::Bool) => IrConstVal::Bool(*v != 0),
        (IrConstVal::I32(v), Scalar::I32) => IrConstVal::I32(*v),
        (IrConstVal::I32(v), Scalar::U32) => IrConstVal::U32(*v as u32),
        (IrConstVal::I32(v), Scalar::F32) => IrConstVal::F32(*v as f32),
        (IrConstVal::U32(v), Scalar::Bool) => IrConstVal::Bool(*v != 0),
        (IrConstVal::U32(v), Scalar::I32) => IrConstVal::I32(*v as i32),
        (IrConstVal::U32(v), Scalar::U32) => IrConstVal::U32(*v),
        (IrConstVal::U32(v), Scalar::F32) => IrConstVal::F32(*v as f32),
        (IrConstVal::F32(v), Scalar::Bool) => IrConstVal::Bool(*v != 0.0),
        (IrConstVal::F32(v), Scalar::I32) => IrConstVal::I32(*v as i32),
        (IrConstVal::F32(v), Scalar::U32) => IrConstVal::U32(*v as u32),
        (IrConstVal::F32(v), Scalar::F32) => IrConstVal::F32(*v),
        _ => return None,
    })
}

pub(crate) fn fold_binary(op: BinOp, lhs: &IrConstVal, rhs: &IrConstVal, out_ty: &Ty) -> Option<IrConstVal> {
    if matches!(op, BinOp::Eq | BinOp::Ne) {
        let eq = const_eq(lhs, rhs)?;
        return Some(IrConstVal::Bool(if op == BinOp::Eq { eq } else { !eq }));
    }
    match (lhs, rhs) {
        (IrConstVal::Bool(a), IrConstVal::Bool(b)) => Some(IrConstVal::Bool(match op {
            BinOp::And => *a && *b,
            BinOp::Or => *a || *b,
            _ => return None,
        })),
        (IrConstVal::I32(a), IrConstVal::I32(b)) => fold_i32_bin(op, *a, *b),
        (IrConstVal::U32(a), IrConstVal::U32(b)) => fold_u32_bin(op, *a, *b),
        (IrConstVal::I32(a), IrConstVal::U32(b)) => match op {
            BinOp::Shl => Some(IrConstVal::I32(a.wrapping_shl(*b))),
            BinOp::Shr => Some(IrConstVal::I32(a.wrapping_shr(*b))),
            _ => None,
        },
        (IrConstVal::U32(a), IrConstVal::I32(b)) => match op {
            BinOp::Shl => Some(IrConstVal::U32(a.wrapping_shl(*b as u32))),
            BinOp::Shr => Some(IrConstVal::U32(a.wrapping_shr(*b as u32))),
            _ => None,
        },
        (IrConstVal::F32(a), IrConstVal::F32(b)) => fold_f32_bin(op, *a, *b),
        (IrConstVal::Composite(ty, la), IrConstVal::Composite(_, rb))
            if matches!(ty, Ty::Vec { .. }) && la.len() == rb.len() =>
        {
            let mut out = Vec::with_capacity(la.len());
            let elem_ty = out_ty.scalar_of().map(Ty::Scalar).unwrap_or(Ty::Void);
            for (a, b) in la.iter().zip(rb.iter()) {
                out.push(fold_binary(op, a, b, &elem_ty)?);
            }
            Some(IrConstVal::Composite(out_ty.clone(), out))
        }
        _ => None,
    }
}

fn const_eq(lhs: &IrConstVal, rhs: &IrConstVal) -> Option<bool> {
    Some(match (lhs, rhs) {
        (IrConstVal::Bool(a), IrConstVal::Bool(b)) => a == b,
        (IrConstVal::I32(a), IrConstVal::I32(b)) => a == b,
        (IrConstVal::U32(a), IrConstVal::U32(b)) => a == b,
        (IrConstVal::F32(a), IrConstVal::F32(b)) => a == b,
        (IrConstVal::Composite(_, a), IrConstVal::Composite(_, b)) if a.len() == b.len() => {
            for (x, y) in a.iter().zip(b.iter()) {
                if !const_eq(x, y)? {
                    return Some(false);
                }
            }
            true
        }
        _ => return None,
    })
}

fn fold_i32_bin(op: BinOp, a: i32, b: i32) -> Option<IrConstVal> {
    Some(match op {
        BinOp::Add => IrConstVal::I32(a.wrapping_add(b)),
        BinOp::Sub => IrConstVal::I32(a.wrapping_sub(b)),
        BinOp::Mul => IrConstVal::I32(a.wrapping_mul(b)),
        BinOp::Div => {
            if b == 0 {
                return None;
            }
            IrConstVal::I32(a.wrapping_div(b))
        }
        BinOp::Rem => {
            if b == 0 {
                return None;
            }
            IrConstVal::I32(a.wrapping_rem(b))
        }
        BinOp::BitAnd => IrConstVal::I32(a & b),
        BinOp::BitOr => IrConstVal::I32(a | b),
        BinOp::BitXor => IrConstVal::I32(a ^ b),
        BinOp::Shl => IrConstVal::I32(a.wrapping_shl(b as u32)),
        BinOp::Shr => IrConstVal::I32(a.wrapping_shr(b as u32)),
        BinOp::Lt => IrConstVal::Bool(a < b),
        BinOp::Le => IrConstVal::Bool(a <= b),
        BinOp::Gt => IrConstVal::Bool(a > b),
        BinOp::Ge => IrConstVal::Bool(a >= b),
        _ => return None,
    })
}

fn fold_u32_bin(op: BinOp, a: u32, b: u32) -> Option<IrConstVal> {
    Some(match op {
        BinOp::Add => IrConstVal::U32(a.wrapping_add(b)),
        BinOp::Sub => IrConstVal::U32(a.wrapping_sub(b)),
        BinOp::Mul => IrConstVal::U32(a.wrapping_mul(b)),
        BinOp::Div => {
            if b == 0 {
                return None;
            }
            IrConstVal::U32(a / b)
        }
        BinOp::Rem => {
            if b == 0 {
                return None;
            }
            IrConstVal::U32(a % b)
        }
        BinOp::BitAnd => IrConstVal::U32(a & b),
        BinOp::BitOr => IrConstVal::U32(a | b),
        BinOp::BitXor => IrConstVal::U32(a ^ b),
        BinOp::Shl => IrConstVal::U32(a.wrapping_shl(b)),
        BinOp::Shr => IrConstVal::U32(a.wrapping_shr(b)),
        BinOp::Lt => IrConstVal::Bool(a < b),
        BinOp::Le => IrConstVal::Bool(a <= b),
        BinOp::Gt => IrConstVal::Bool(a > b),
        BinOp::Ge => IrConstVal::Bool(a >= b),
        _ => return None,
    })
}

fn fold_f32_bin(op: BinOp, a: f32, b: f32) -> Option<IrConstVal> {
    Some(match op {
        BinOp::Add => IrConstVal::F32(a + b),
        BinOp::Sub => IrConstVal::F32(a - b),
        BinOp::Mul => IrConstVal::F32(a * b),
        BinOp::Div => IrConstVal::F32(a / b),
        BinOp::Rem => IrConstVal::F32(a % b),
        BinOp::Lt => IrConstVal::Bool(a < b),
        BinOp::Le => IrConstVal::Bool(a <= b),
        BinOp::Gt => IrConstVal::Bool(a > b),
        BinOp::Ge => IrConstVal::Bool(a >= b),
        _ => return None,
    })
}

pub(crate) fn fold_builtin(op: IrBuiltin, args: &[IrConstVal], out_ty: &Ty) -> Option<IrConstVal> {
    match (op, args) {
        (IrBuiltin::BitcastF32, [IrConstVal::U32(u)]) => Some(IrConstVal::F32(f32::from_bits(*u))),
        (IrBuiltin::BitcastU32, [IrConstVal::F32(f)]) => Some(IrConstVal::U32(f.to_bits())),
        (IrBuiltin::BitcastVec4, [IrConstVal::Composite(_, elems)]) if elems.len() == 4 => {
            let mut out = Vec::with_capacity(4);
            for e in elems {
                let IrConstVal::U32(u) = e else { return None };
                out.push(IrConstVal::F32(f32::from_bits(*u)));
            }
            Some(IrConstVal::Composite(out_ty.clone(), out))
        }
        (op, [a]) => fold_unary_builtin(op, a, out_ty),
        (op, [a, b]) => fold_binary_builtin(op, a, b, out_ty),
        (op, [a, b, c]) => fold_ternary_builtin(op, a, b, c, out_ty),
        _ => None,
    }
}

fn fold_unary_builtin(op: IrBuiltin, a: &IrConstVal, out_ty: &Ty) -> Option<IrConstVal> {
    match a {
        IrConstVal::F32(x) => Some(IrConstVal::F32(match op {
            IrBuiltin::Abs => x.abs(),
            IrBuiltin::Sign => {
                if *x > 0.0 {
                    1.0
                } else if *x < 0.0 {
                    -1.0
                } else {
                    0.0
                }
            }
            IrBuiltin::Floor => dmath::floor(*x),
            IrBuiltin::Ceil => dmath::ceil(*x),
            IrBuiltin::Round => dmath::round(*x),
            IrBuiltin::Trunc => dmath::trunc(*x),
            IrBuiltin::Fract => *x - dmath::floor(*x),
            IrBuiltin::Sqrt => x.sqrt(),
            IrBuiltin::InverseSqrt => 1.0 / x.sqrt(),
            IrBuiltin::Exp => dmath::exp(*x),
            IrBuiltin::Exp2 => dmath::exp2(*x),
            IrBuiltin::Log => dmath::ln(*x),
            IrBuiltin::Log2 => dmath::log2(*x),
            IrBuiltin::Sin => dmath::sin(*x),
            IrBuiltin::Cos => dmath::cos(*x),
            IrBuiltin::Tan => dmath::tan(*x),
            IrBuiltin::Asin => dmath::asin(*x),
            IrBuiltin::Acos => dmath::acos(*x),
            IrBuiltin::Atan => dmath::atan(*x),
            _ => return None,
        })),
        IrConstVal::I32(x) => Some(IrConstVal::I32(match op {
            IrBuiltin::Abs => x.checked_abs()?,
            IrBuiltin::Sign => x.signum(),
            _ => return None,
        })),
        IrConstVal::Composite(Ty::Vec { .. }, elems) => {
            if op == IrBuiltin::All {
                let mut res = true;
                for e in elems {
                    let IrConstVal::Bool(b) = e else { return None };
                    res &= *b;
                }
                return Some(IrConstVal::Bool(res));
            }
            if op == IrBuiltin::Any {
                let mut res = false;
                for e in elems {
                    let IrConstVal::Bool(b) = e else { return None };
                    res |= *b;
                }
                return Some(IrConstVal::Bool(res));
            }
            if op == IrBuiltin::Not {
                let mut out = Vec::with_capacity(elems.len());
                for e in elems {
                    let IrConstVal::Bool(b) = e else { return None };
                    out.push(IrConstVal::Bool(!*b));
                }
                return Some(IrConstVal::Composite(out_ty.clone(), out));
            }
            let elem_ty = out_ty.scalar_of().map(Ty::Scalar).unwrap_or(Ty::Void);
            let mut out = Vec::with_capacity(elems.len());
            for e in elems {
                out.push(fold_unary_builtin(op, e, &elem_ty)?);
            }
            Some(IrConstVal::Composite(out_ty.clone(), out))
        }
        _ => None,
    }
}

fn fold_binary_builtin(op: IrBuiltin, a: &IrConstVal, b: &IrConstVal, out_ty: &Ty) -> Option<IrConstVal> {
    match (a, b) {
        (IrConstVal::F32(x), IrConstVal::F32(y)) => Some(match op {
            IrBuiltin::Min => IrConstVal::F32(x.min(*y)),
            IrBuiltin::Max => IrConstVal::F32(x.max(*y)),
            IrBuiltin::Pow => IrConstVal::F32(dmath::pow(*x, *y)),
            IrBuiltin::Mod => IrConstVal::F32(*x - *y * dmath::floor(*x / *y)),
            IrBuiltin::Step => IrConstVal::F32(if *y < *x { 0.0 } else { 1.0 }),
            IrBuiltin::Atan2 => IrConstVal::F32(dmath::atan2(*x, *y)),
            IrBuiltin::LessThan => IrConstVal::Bool(*x < *y),
            IrBuiltin::LessThanEqual => IrConstVal::Bool(*x <= *y),
            IrBuiltin::GreaterThan => IrConstVal::Bool(*x > *y),
            IrBuiltin::GreaterThanEqual => IrConstVal::Bool(*x >= *y),
            IrBuiltin::Equal => IrConstVal::Bool(*x == *y),
            IrBuiltin::NotEqual => IrConstVal::Bool(*x != *y),
            _ => return None,
        }),
        (IrConstVal::I32(x), IrConstVal::I32(y)) => Some(match op {
            IrBuiltin::Min => IrConstVal::I32((*x).min(*y)),
            IrBuiltin::Max => IrConstVal::I32((*x).max(*y)),
            IrBuiltin::LessThan => IrConstVal::Bool(*x < *y),
            IrBuiltin::LessThanEqual => IrConstVal::Bool(*x <= *y),
            IrBuiltin::GreaterThan => IrConstVal::Bool(*x > *y),
            IrBuiltin::GreaterThanEqual => IrConstVal::Bool(*x >= *y),
            IrBuiltin::Equal => IrConstVal::Bool(*x == *y),
            IrBuiltin::NotEqual => IrConstVal::Bool(*x != *y),
            _ => return None,
        }),
        (IrConstVal::U32(x), IrConstVal::U32(y)) => Some(match op {
            IrBuiltin::Min => IrConstVal::U32((*x).min(*y)),
            IrBuiltin::Max => IrConstVal::U32((*x).max(*y)),
            IrBuiltin::LessThan => IrConstVal::Bool(*x < *y),
            IrBuiltin::LessThanEqual => IrConstVal::Bool(*x <= *y),
            IrBuiltin::GreaterThan => IrConstVal::Bool(*x > *y),
            IrBuiltin::GreaterThanEqual => IrConstVal::Bool(*x >= *y),
            IrBuiltin::Equal => IrConstVal::Bool(*x == *y),
            IrBuiltin::NotEqual => IrConstVal::Bool(*x != *y),
            _ => return None,
        }),
        (IrConstVal::Bool(x), IrConstVal::Bool(y)) => Some(match op {
            IrBuiltin::Equal => IrConstVal::Bool(*x == *y),
            IrBuiltin::NotEqual => IrConstVal::Bool(*x != *y),
            _ => return None,
        }),
        (IrConstVal::Composite(_, la), IrConstVal::Composite(_, lb)) if la.len() == lb.len() => {
            let elem_ty = out_ty.scalar_of().map(Ty::Scalar).unwrap_or(Ty::Void);
            let mut out = Vec::with_capacity(la.len());
            for (x, y) in la.iter().zip(lb.iter()) {
                out.push(fold_binary_builtin(op, x, y, &elem_ty)?);
            }
            Some(IrConstVal::Composite(out_ty.clone(), out))
        }
        _ => None,
    }
}

fn fold_ternary_builtin(
    op: IrBuiltin,
    a: &IrConstVal,
    b: &IrConstVal,
    c: &IrConstVal,
    out_ty: &Ty,
) -> Option<IrConstVal> {
    match (a, b, c) {
        (IrConstVal::F32(x), IrConstVal::F32(y), IrConstVal::F32(z)) => Some(IrConstVal::F32(match op {
            IrBuiltin::Clamp => {
                if y.is_nan() || z.is_nan() || y > z {
                    return None;
                }
                (*x).clamp(*y, *z)
            }
            IrBuiltin::Mix => *x * (1.0 - *z) + *y * *z,
            IrBuiltin::Smoothstep => {
                let t = ((*z - *x) / (*y - *x)).clamp(0.0, 1.0);
                t * t * (3.0 - 2.0 * t)
            }
            _ => return None,
        })),
        (IrConstVal::I32(x), IrConstVal::I32(y), IrConstVal::I32(z)) if op == IrBuiltin::Clamp => {
            if y > z {
                return None;
            }
            Some(IrConstVal::I32((*x).clamp(*y, *z)))
        }
        (IrConstVal::U32(x), IrConstVal::U32(y), IrConstVal::U32(z)) if op == IrBuiltin::Clamp => {
            if y > z {
                return None;
            }
            Some(IrConstVal::U32((*x).clamp(*y, *z)))
        }
        (
            IrConstVal::Composite(_, la),
            IrConstVal::Composite(_, lb),
            IrConstVal::Composite(_, lc),
        ) if la.len() == lb.len() && la.len() == lc.len() => {
            let elem_ty = out_ty.scalar_of().map(Ty::Scalar).unwrap_or(Ty::Void);
            let mut out = Vec::with_capacity(la.len());
            for ((x, y), z) in la.iter().zip(lb.iter()).zip(lc.iter()) {
                out.push(fold_ternary_builtin(op, x, y, z, &elem_ty)?);
            }
            Some(IrConstVal::Composite(out_ty.clone(), out))
        }
        _ => None,
    }
}
