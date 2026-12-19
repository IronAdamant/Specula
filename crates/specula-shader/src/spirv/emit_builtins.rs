//! SPIR-V lowering for `IrBuiltin`, type casts, and composite constructors.

use crate::ast::UnOp;
use crate::diag::ShaderError;
use crate::ir::{IrBuiltin, IrConstVal, IrExpr, IrExprKind};
use crate::spirv::FnBuilder;
use crate::spirv::constants::*;
use crate::spirv::emit_expr::{emit_expr, splat_if_needed};
use crate::spirv::types::{SpvContext, encode_inst, spirv_err};
use crate::types::{Scalar, Ty};

pub(crate) fn zero_val_for_ty(ctx: &mut SpvContext<'_>, ty: &Ty) -> Result<u32, ShaderError> {
    Ok(match ty {
        Ty::Scalar(Scalar::Bool) => ctx.const_bool(false),
        Ty::Scalar(Scalar::I32) => ctx.const_i32(0),
        Ty::Scalar(Scalar::U32) => ctx.const_u32(0),
        Ty::Scalar(Scalar::F32) => ctx.const_f32(0.0),
        Ty::Vec { scalar, len } => {
            let s = zero_val_for_ty(ctx, &Ty::Scalar(*scalar))?;
            let ty_id = ctx.value_ty(ty)?;
            ctx.const_composite(ty_id, vec![s; *len as usize])
        }
        Ty::Mat { cols, rows } => {
            let col = zero_val_for_ty(ctx, &Ty::vec(Scalar::F32, *rows))?;
            let ty_id = ctx.value_ty(ty)?;
            ctx.const_composite(ty_id, vec![col; *cols as usize])
        }
        Ty::Array { elem, len } => {
            let e = zero_val_for_ty(ctx, elem)?;
            let ty_id = ctx.value_ty(ty)?;
            ctx.const_composite(ty_id, vec![e; *len as usize])
        }
        Ty::Struct(sid) => {
            let ftys: Vec<Ty> = ctx.ir.structs[*sid as usize].fields.iter().map(|f| f.ty.clone()).collect();
            let mut fids = Vec::with_capacity(ftys.len());
            for fty in &ftys {
                fids.push(zero_val_for_ty(ctx, fty)?);
            }
            let ty_id = ctx.value_ty(ty)?;
            ctx.const_composite(ty_id, fids)
        }
        _ => {
            let ty_id = ctx.value_ty(ty)?;
            let id = ctx.alloc_id();
            ctx.types_consts_globals.push(encode_inst(1, &[ty_id, id])?); // OpUndef
            id
        }
    })
}

pub(crate) fn emit_cast(
    fb: &mut FnBuilder<'_, '_>,
    inner: &IrExpr,
    to: &Ty,
) -> Result<u32, ShaderError> {
    let val = emit_expr(fb, inner)?;
    cast_value(fb, val, &inner.ty, to)
}

pub(crate) fn cast_value(
    fb: &mut FnBuilder<'_, '_>,
    val: u32,
    from: &Ty,
    to: &Ty,
) -> Result<u32, ShaderError> {
    if from == to {
        return Ok(val);
    }
    let to_ty_id = fb.ctx.value_ty(to)?;
    let (Some(fs), Some(ts)) = (from.scalar_of(), to.scalar_of()) else {
        return Err(spirv_err(format!("cannot cast `{from}` to `{to}`")));
    };
    if fs == ts {
        return Ok(val);
    }
    match (fs, ts) {
        (Scalar::F32, Scalar::U32) => Ok(fb.emit_val(OP_CONVERT_F_TO_U, to_ty_id, &[val])),
        (Scalar::F32, Scalar::I32) => Ok(fb.emit_val(OP_CONVERT_F_TO_S, to_ty_id, &[val])),
        (Scalar::I32, Scalar::F32) => Ok(fb.emit_val(OP_CONVERT_S_TO_F, to_ty_id, &[val])),
        (Scalar::U32, Scalar::F32) => Ok(fb.emit_val(OP_CONVERT_U_TO_F, to_ty_id, &[val])),
        (Scalar::I32, Scalar::U32) | (Scalar::U32, Scalar::I32) => {
            Ok(fb.emit_val(OP_BITCAST, to_ty_id, &[val]))
        }
        (Scalar::Bool, target_s) => {
            let one_s = match target_s {
                Scalar::I32 => fb.ctx.const_i32(1),
                Scalar::U32 => fb.ctx.const_u32(1),
                Scalar::F32 => fb.ctx.const_f32(1.0),
                Scalar::Bool => fb.ctx.const_bool(true),
            };
            let zero_s = match target_s {
                Scalar::I32 => fb.ctx.const_i32(0),
                Scalar::U32 => fb.ctx.const_u32(0),
                Scalar::F32 => fb.ctx.const_f32(0.0),
                Scalar::Bool => fb.ctx.const_bool(false),
            };
            let (one, zero) = if let Ty::Vec { len, .. } = to {
                (
                    fb.ctx.const_composite(to_ty_id, vec![one_s; *len as usize]),
                    fb.ctx.const_composite(to_ty_id, vec![zero_s; *len as usize]),
                )
            } else {
                (one_s, zero_s)
            };
            Ok(fb.emit_val(OP_SELECT, to_ty_id, &[val, one, zero]))
        }
        (src_s, Scalar::Bool) => {
            let zero_s = match src_s {
                Scalar::I32 => fb.ctx.const_i32(0),
                Scalar::U32 => fb.ctx.const_u32(0),
                Scalar::F32 => fb.ctx.const_f32(0.0),
                Scalar::Bool => fb.ctx.const_bool(false),
            };
            let zero = if let Ty::Vec { len, .. } = from {
                let from_id = fb.ctx.value_ty(from)?;
                fb.ctx.const_composite(from_id, vec![zero_s; *len as usize])
            } else {
                zero_s
            };
            let op = if src_s == Scalar::F32 { OP_F_ORD_NOT_EQUAL } else { OP_I_NOT_EQUAL };
            Ok(fb.emit_val(op, to_ty_id, &[val, zero]))
        }
        _ => Err(spirv_err(format!("unsupported cast `{from}` -> `{to}`"))),
    }
}

pub(crate) fn emit_construct(
    fb: &mut FnBuilder<'_, '_>,
    ty: &Ty,
    args: &[IrExpr],
) -> Result<u32, ShaderError> {
    match ty {
        Ty::Scalar(_) => {
            let arg = args.first().ok_or_else(|| spirv_err("scalar constructor missing argument"))?;
            emit_cast(fb, arg, ty)
        }
        Ty::Vec { scalar, len } => {
            let ty_id = fb.ctx.value_ty(ty)?;
            if args.len() == 1 {
                let a = &args[0];
                let val = emit_expr(fb, a)?;
                match &a.ty {
                    Ty::Scalar(_) => {
                        let s_val = cast_value(fb, val, &a.ty, &Ty::Scalar(*scalar))?;
                        return Ok(fb.emit_val(
                            OP_COMPOSITE_CONSTRUCT,
                            ty_id,
                            &vec![s_val; *len as usize],
                        ));
                    }
                    Ty::Vec { scalar: a_s, len: a_len } => {
                        if *a_len == *len {
                            return cast_value(fb, val, &a.ty, ty);
                        }
                        if *a_len > *len {
                            let src_s_ty = fb.ctx.scalar_ty(*a_s);
                            let mut comps = Vec::with_capacity(*len as usize);
                            for i in 0..*len {
                                let ext = fb.emit_val(OP_COMPOSITE_EXTRACT, src_s_ty, &[val, u32::from(i)]);
                                comps.push(cast_value(fb, ext, &Ty::Scalar(*a_s), &Ty::Scalar(*scalar))?);
                            }
                            return Ok(fb.emit_val(OP_COMPOSITE_CONSTRUCT, ty_id, &comps));
                        }
                    }
                    _ => {}
                }
            }
            let mut comps = Vec::with_capacity(*len as usize);
            for a in args {
                let val = emit_expr(fb, a)?;
                match &a.ty {
                    Ty::Scalar(_) => {
                        comps.push(cast_value(fb, val, &a.ty, &Ty::Scalar(*scalar))?);
                    }
                    Ty::Vec { scalar: a_s, len: a_len } => {
                        let src_s_ty = fb.ctx.scalar_ty(*a_s);
                        for i in 0..*a_len {
                            if comps.len() >= *len as usize {
                                break;
                            }
                            let ext = fb.emit_val(OP_COMPOSITE_EXTRACT, src_s_ty, &[val, u32::from(i)]);
                            comps.push(cast_value(fb, ext, &Ty::Scalar(*a_s), &Ty::Scalar(*scalar))?);
                        }
                    }
                    _ => return Err(spirv_err(format!("invalid argument `{}` in `{ty}` constructor", a.ty))),
                }
            }
            if comps.len() != *len as usize {
                return Err(spirv_err(format!(
                    "`{ty}` constructor expected {} components, got {}",
                    len,
                    comps.len()
                )));
            }
            Ok(fb.emit_val(OP_COMPOSITE_CONSTRUCT, ty_id, &comps))
        }
        Ty::Mat { cols, rows } => {
            let ty_id = fb.ctx.value_ty(ty)?;
            let col_ty_id = fb.ctx.vec_ty(Scalar::F32, *rows);
            if args.len() == 1 {
                let a = &args[0];
                let val = emit_expr(fb, a)?;
                match &a.ty {
                    Ty::Scalar(_) => {
                        let diag = cast_value(fb, val, &a.ty, &Ty::Scalar(Scalar::F32))?;
                        let zero = fb.ctx.const_f32(0.0);
                        let mut mat_cols = Vec::with_capacity(*cols as usize);
                        for c in 0..*cols {
                            let mut col_elems = Vec::with_capacity(*rows as usize);
                            for r in 0..*rows {
                                col_elems.push(if c == r { diag } else { zero });
                            }
                            mat_cols.push(fb.emit_val(OP_COMPOSITE_CONSTRUCT, col_ty_id, &col_elems));
                        }
                        return Ok(fb.emit_val(OP_COMPOSITE_CONSTRUCT, ty_id, &mat_cols));
                    }
                    Ty::Mat { cols: sc, rows: sr } => {
                        let src_col_ty = fb.ctx.vec_ty(Scalar::F32, *sr);
                        let f32_ty = fb.ctx.f32_ty();
                        let zero = fb.ctx.const_f32(0.0);
                        let one = fb.ctx.const_f32(1.0);
                        let mut mat_cols = Vec::with_capacity(*cols as usize);
                        for c in 0..*cols {
                            let src_col = if c < *sc {
                                Some(fb.emit_val(OP_COMPOSITE_EXTRACT, src_col_ty, &[val, u32::from(c)]))
                            } else {
                                None
                            };
                            let mut col_elems = Vec::with_capacity(*rows as usize);
                            for r in 0..*rows {
                                let elem = if let (Some(scol), true) = (src_col, r < *sr) {
                                    fb.emit_val(OP_COMPOSITE_EXTRACT, f32_ty, &[scol, u32::from(r)])
                                } else if c == r {
                                    one
                                } else {
                                    zero
                                };
                                col_elems.push(elem);
                            }
                            mat_cols.push(fb.emit_val(OP_COMPOSITE_CONSTRUCT, col_ty_id, &col_elems));
                        }
                        return Ok(fb.emit_val(OP_COMPOSITE_CONSTRUCT, ty_id, &mat_cols));
                    }
                    _ => {}
                }
            }
            if args.len() == *cols as usize
                && args.iter().all(|a| matches!(a.ty, Ty::Vec { scalar: Scalar::F32, len } if len == *rows))
            {
                let mut mat_cols = Vec::with_capacity(*cols as usize);
                for a in args {
                    mat_cols.push(emit_expr(fb, a)?);
                }
                return Ok(fb.emit_val(OP_COMPOSITE_CONSTRUCT, ty_id, &mat_cols));
            }
            let mut scalars = Vec::new();
            for a in args {
                let val = emit_expr(fb, a)?;
                match &a.ty {
                    Ty::Scalar(_) => scalars.push(cast_value(fb, val, &a.ty, &Ty::Scalar(Scalar::F32))?),
                    Ty::Vec { scalar, len } => {
                        let s_ty = fb.ctx.scalar_ty(*scalar);
                        for i in 0..*len {
                            let ext = fb.emit_val(OP_COMPOSITE_EXTRACT, s_ty, &[val, u32::from(i)]);
                            scalars.push(cast_value(fb, ext, &Ty::Scalar(*scalar), &Ty::Scalar(Scalar::F32))?);
                        }
                    }
                    _ => return Err(spirv_err(format!("invalid argument `{}` in `{ty}` constructor", a.ty))),
                }
            }
            if scalars.len() != (*cols as usize) * (*rows as usize) {
                return Err(spirv_err(format!("`{ty}` constructor scalar count mismatch")));
            }
            let mut mat_cols = Vec::with_capacity(*cols as usize);
            for chunk in scalars.chunks_exact(*rows as usize) {
                mat_cols.push(fb.emit_val(OP_COMPOSITE_CONSTRUCT, col_ty_id, chunk));
            }
            Ok(fb.emit_val(OP_COMPOSITE_CONSTRUCT, ty_id, &mat_cols))
        }
        _ => Err(spirv_err(format!("unsupported constructor for `{ty}`"))),
    }
}

pub(crate) fn emit_builtin(
    fb: &mut FnBuilder<'_, '_>,
    op: IrBuiltin,
    args: &[IrExpr],
    ret_ty: &Ty,
) -> Result<u32, ShaderError> {
    let ret_ty_id = fb.ctx.value_ty(ret_ty)?;
    let glsl = fb.ctx.glsl_ext_id;

    match op {
        IrBuiltin::Dfdx => {
            let a = emit_expr(fb, &args[0])?;
            return Ok(fb.emit_val(OP_D_PDX, ret_ty_id, &[a]));
        }
        IrBuiltin::Dfdy => {
            let a = emit_expr(fb, &args[0])?;
            return Ok(fb.emit_val(OP_D_PDY, ret_ty_id, &[a]));
        }
        IrBuiltin::Fwidth => {
            let a = emit_expr(fb, &args[0])?;
            return Ok(fb.emit_val(OP_FWIDTH, ret_ty_id, &[a]));
        }
        IrBuiltin::Transpose => {
            let a = emit_expr(fb, &args[0])?;
            return Ok(fb.emit_val(OP_TRANSPOSE, ret_ty_id, &[a]));
        }
        IrBuiltin::BitcastF32 | IrBuiltin::BitcastU32 | IrBuiltin::BitcastVec4 => {
            let a = emit_expr(fb, &args[0])?;
            return Ok(fb.emit_val(OP_BITCAST, ret_ty_id, &[a]));
        }
        IrBuiltin::UnpackHalf2x16 => {
            let a = emit_expr(fb, &args[0])?;
            return Ok(fb.emit_val(OP_EXT_INST, ret_ty_id, &[glsl, GLSL_UNPACK_HALF2X16, a]));
        }
        IrBuiltin::All => {
            let a = emit_expr(fb, &args[0])?;
            return Ok(fb.emit_val(OP_ALL, ret_ty_id, &[a]));
        }
        IrBuiltin::Any => {
            let a = emit_expr(fb, &args[0])?;
            return Ok(fb.emit_val(OP_ANY, ret_ty_id, &[a]));
        }
        IrBuiltin::Not => {
            let a = emit_expr(fb, &args[0])?;
            return Ok(fb.emit_val(OP_LOGICAL_NOT, ret_ty_id, &[a]));
        }
        IrBuiltin::LessThan
        | IrBuiltin::LessThanEqual
        | IrBuiltin::GreaterThan
        | IrBuiltin::GreaterThanEqual
        | IrBuiltin::Equal
        | IrBuiltin::NotEqual => {
            let a = emit_expr(fb, &args[0])?;
            let b = emit_expr(fb, &args[1])?;
            let s = args[0].ty.scalar_of().unwrap_or(Scalar::F32);
            let spv = match (op, s) {
                (IrBuiltin::LessThan, Scalar::F32) => OP_F_ORD_LESS_THAN,
                (IrBuiltin::LessThan, Scalar::I32) => OP_S_LESS_THAN,
                (IrBuiltin::LessThan, Scalar::U32) => OP_U_LESS_THAN,
                (IrBuiltin::LessThanEqual, Scalar::F32) => OP_F_ORD_LESS_THAN_EQUAL,
                (IrBuiltin::LessThanEqual, Scalar::I32) => OP_S_LESS_THAN_EQUAL,
                (IrBuiltin::LessThanEqual, Scalar::U32) => OP_U_LESS_THAN_EQUAL,
                (IrBuiltin::GreaterThan, Scalar::F32) => OP_F_ORD_GREATER_THAN,
                (IrBuiltin::GreaterThan, Scalar::I32) => OP_S_GREATER_THAN,
                (IrBuiltin::GreaterThan, Scalar::U32) => OP_U_GREATER_THAN,
                (IrBuiltin::GreaterThanEqual, Scalar::F32) => OP_F_ORD_GREATER_THAN_EQUAL,
                (IrBuiltin::GreaterThanEqual, Scalar::I32) => OP_S_GREATER_THAN_EQUAL,
                (IrBuiltin::GreaterThanEqual, Scalar::U32) => OP_U_GREATER_THAN_EQUAL,
                (IrBuiltin::Equal, Scalar::F32) => OP_F_ORD_EQUAL,
                (IrBuiltin::Equal, Scalar::I32 | Scalar::U32) => OP_I_EQUAL,
                (IrBuiltin::Equal, Scalar::Bool) => OP_LOGICAL_EQUAL,
                (IrBuiltin::NotEqual, Scalar::F32) => OP_F_ORD_NOT_EQUAL,
                (IrBuiltin::NotEqual, Scalar::I32 | Scalar::U32) => OP_I_NOT_EQUAL,
                (IrBuiltin::NotEqual, Scalar::Bool) => OP_LOGICAL_NOT_EQUAL,
                _ => return Err(spirv_err("invalid scalar type for vector comparison")),
            };
            return Ok(fb.emit_val(spv, ret_ty_id, &[a, b]));
        }
        IrBuiltin::Dot => {
            let a = emit_expr(fb, &args[0])?;
            let b = emit_expr(fb, &args[1])?;
            let spv = if matches!(args[0].ty, Ty::Vec { .. }) { OP_DOT } else { OP_F_MUL };
            return Ok(fb.emit_val(spv, ret_ty_id, &[a, b]));
        }
        IrBuiltin::Mod => {
            let a = emit_expr(fb, &args[0])?;
            let b_raw = emit_expr(fb, &args[1])?;
            let b = splat_if_needed(fb, b_raw, &args[1].ty, ret_ty)?;
            return Ok(fb.emit_val(OP_F_MOD, ret_ty_id, &[a, b]));
        }
        IrBuiltin::Sample => {
            let tex = emit_expr(fb, &args[0])?;
            let uv = emit_expr(fb, &args[1])?;
            return Ok(fb.emit_val(OP_IMAGE_SAMPLE_IMPLICIT_LOD, ret_ty_id, &[tex, uv]));
        }
        IrBuiltin::SampleLod => {
            let tex = emit_expr(fb, &args[0])?;
            let uv = emit_expr(fb, &args[1])?;
            let lod = emit_expr(fb, &args[2])?;
            return Ok(fb.emit_val(
                OP_IMAGE_SAMPLE_EXPLICIT_LOD,
                ret_ty_id,
                &[tex, uv, IMG_OP_LOD, lod],
            ));
        }
        IrBuiltin::SampleGrad => {
            let tex = emit_expr(fb, &args[0])?;
            let uv = emit_expr(fb, &args[1])?;
            let gx = emit_expr(fb, &args[2])?;
            let gy = emit_expr(fb, &args[3])?;
            return Ok(fb.emit_val(
                OP_IMAGE_SAMPLE_EXPLICIT_LOD,
                ret_ty_id,
                &[tex, uv, IMG_OP_GRAD, gx, gy],
            ));
        }
        IrBuiltin::SampleShadow => {
            let tex = emit_expr(fb, &args[0])?;
            let coord4 = emit_expr(fb, &args[1])?;
            let vec3_ty = fb.ctx.vec_ty(Scalar::F32, 3);
            let f32_ty = fb.ctx.f32_ty();
            let coord3 = fb.emit_val(OP_VECTOR_SHUFFLE, vec3_ty, &[coord4, coord4, 0, 1, 2]);
            let dref = fb.emit_val(OP_COMPOSITE_EXTRACT, f32_ty, &[coord4, 3]);
            return Ok(fb.emit_val(
                OP_IMAGE_SAMPLE_DREF_IMPLICIT_LOD,
                ret_ty_id,
                &[tex, coord3, dref],
            ));
        }
        IrBuiltin::Gather => {
            let tex = emit_expr(fb, &args[0])?;
            let uv = emit_expr(fb, &args[1])?;
            let comp = emit_expr(fb, &args[2])?;
            return Ok(fb.emit_val(OP_IMAGE_GATHER, ret_ty_id, &[tex, uv, comp]));
        }
        IrBuiltin::GatherOffset => {
            let tex = emit_expr(fb, &args[0])?;
            let uv = emit_expr(fb, &args[1])?;
            let offset = try_emit_const_expr(fb.ctx, &args[2])?
                .ok_or_else(|| spirv_err("gather_offset requires a compile-time constant ivec2 offset"))?;
            let comp = emit_expr(fb, &args[3])?;
            return Ok(fb.emit_val(
                OP_IMAGE_GATHER,
                ret_ty_id,
                &[tex, uv, comp, IMG_OP_CONST_OFFSET, offset],
            ));
        }
        IrBuiltin::TexelFetch => {
            let tex = emit_expr(fb, &args[0])?;
            let coord = emit_expr(fb, &args[1])?;
            let lod = emit_expr(fb, &args[2])?;
            let img_ty = fb.ctx.image_2d_ty();
            let img = fb.emit_val(OP_IMAGE, img_ty, &[tex]);
            return Ok(fb.emit_val(OP_IMAGE_FETCH, ret_ty_id, &[img, coord, IMG_OP_LOD, lod]));
        }
        IrBuiltin::TextureSize => {
            let tex = emit_expr(fb, &args[0])?;
            let lod = emit_expr(fb, &args[1])?;
            let img_ty = match args[0].ty {
                Ty::Sampler2d => fb.ctx.image_2d_ty(),
                Ty::Sampler2dArrayShadow => fb.ctx.image_2d_shadow_ty(),
                _ => return Err(spirv_err(format!("texture_size unsupported on `{}`", args[0].ty))),
            };
            let img = fb.emit_val(OP_IMAGE, img_ty, &[tex]);
            return Ok(fb.emit_val(OP_IMAGE_QUERY_SIZE_LOD, ret_ty_id, &[img, lod]));
        }
        IrBuiltin::Mix => {
            let a = emit_expr(fb, &args[0])?;
            let b = emit_expr(fb, &args[1])?;
            let t_raw = emit_expr(fb, &args[2])?;
            if args[2].ty.is_bool_scalar_or_vec() {
                let sel = if matches!(ret_ty, Ty::Vec { .. }) && matches!(args[2].ty, Ty::Scalar(Scalar::Bool)) {
                    let bvec_ty = fb.ctx.vec_ty(Scalar::Bool, ret_ty.vec_len().unwrap_or(1));
                    let len = ret_ty.vec_len().unwrap_or(1) as usize;
                    fb.emit_val(OP_COMPOSITE_CONSTRUCT, bvec_ty, &vec![t_raw; len])
                } else {
                    t_raw
                };
                return Ok(fb.emit_val(OP_SELECT, ret_ty_id, &[sel, b, a]));
            }
            let t = splat_if_needed(fb, t_raw, &args[2].ty, ret_ty)?;
            return Ok(fb.emit_val(OP_EXT_INST, ret_ty_id, &[glsl, GLSL_FMIX, a, b, t]));
        }
        IrBuiltin::Min | IrBuiltin::Max => {
            let a_raw = emit_expr(fb, &args[0])?;
            let b_raw = emit_expr(fb, &args[1])?;
            let a = splat_if_needed(fb, a_raw, &args[0].ty, ret_ty)?;
            let b = splat_if_needed(fb, b_raw, &args[1].ty, ret_ty)?;
            let s = ret_ty.scalar_of().unwrap_or(Scalar::F32);
            let glsl_op = match (op, s) {
                (IrBuiltin::Min, Scalar::F32) => GLSL_FMIN,
                (IrBuiltin::Min, Scalar::I32) => GLSL_SMIN,
                (IrBuiltin::Min, Scalar::U32) => GLSL_UMIN,
                (IrBuiltin::Max, Scalar::F32) => GLSL_FMAX,
                (IrBuiltin::Max, Scalar::I32) => GLSL_SMAX,
                (IrBuiltin::Max, Scalar::U32) => GLSL_UMAX,
                _ => return Err(spirv_err("invalid scalar type for min/max")),
            };
            return Ok(fb.emit_val(OP_EXT_INST, ret_ty_id, &[glsl, glsl_op, a, b]));
        }
        IrBuiltin::Clamp => {
            let x_raw = emit_expr(fb, &args[0])?;
            let lo_raw = emit_expr(fb, &args[1])?;
            let hi_raw = emit_expr(fb, &args[2])?;
            let x = splat_if_needed(fb, x_raw, &args[0].ty, ret_ty)?;
            let lo = splat_if_needed(fb, lo_raw, &args[1].ty, ret_ty)?;
            let hi = splat_if_needed(fb, hi_raw, &args[2].ty, ret_ty)?;
            let s = ret_ty.scalar_of().unwrap_or(Scalar::F32);
            let glsl_op = match s {
                Scalar::F32 => GLSL_FCLAMP,
                Scalar::I32 => GLSL_SCLAMP,
                Scalar::U32 => GLSL_UCLAMP,
                Scalar::Bool => return Err(spirv_err("clamp unsupported on bool")),
            };
            return Ok(fb.emit_val(OP_EXT_INST, ret_ty_id, &[glsl, glsl_op, x, lo, hi]));
        }
        IrBuiltin::Step => {
            let edge_raw = emit_expr(fb, &args[0])?;
            let edge = splat_if_needed(fb, edge_raw, &args[0].ty, ret_ty)?;
            let x = emit_expr(fb, &args[1])?;
            return Ok(fb.emit_val(OP_EXT_INST, ret_ty_id, &[glsl, GLSL_STEP, edge, x]));
        }
        IrBuiltin::Smoothstep => {
            let e0_raw = emit_expr(fb, &args[0])?;
            let e1_raw = emit_expr(fb, &args[1])?;
            let e0 = splat_if_needed(fb, e0_raw, &args[0].ty, ret_ty)?;
            let e1 = splat_if_needed(fb, e1_raw, &args[1].ty, ret_ty)?;
            let x = emit_expr(fb, &args[2])?;
            return Ok(fb.emit_val(OP_EXT_INST, ret_ty_id, &[glsl, GLSL_SMOOTH_STEP, e0, e1, x]));
        }
        IrBuiltin::Pow => {
            let a_raw = emit_expr(fb, &args[0])?;
            let b_raw = emit_expr(fb, &args[1])?;
            let a = splat_if_needed(fb, a_raw, &args[0].ty, ret_ty)?;
            let b = splat_if_needed(fb, b_raw, &args[1].ty, ret_ty)?;
            return Ok(fb.emit_val(OP_EXT_INST, ret_ty_id, &[glsl, GLSL_POW, a, b]));
        }
        _ => {}
    }

    let glsl_op = match op {
        IrBuiltin::Abs => match ret_ty.scalar_of() {
            Some(Scalar::I32) => GLSL_SABS,
            _ => GLSL_FABS,
        },
        IrBuiltin::Sign => match ret_ty.scalar_of() {
            Some(Scalar::I32) => GLSL_SSIGN,
            _ => GLSL_FSIGN,
        },
        IrBuiltin::Floor => GLSL_FLOOR,
        IrBuiltin::Ceil => GLSL_CEIL,
        IrBuiltin::Round => GLSL_ROUND,
        IrBuiltin::Trunc => GLSL_TRUNC,
        IrBuiltin::Fract => GLSL_FRACT,
        IrBuiltin::Sqrt => GLSL_SQRT,
        IrBuiltin::InverseSqrt => GLSL_INVERSE_SQRT,
        IrBuiltin::Exp => GLSL_EXP,
        IrBuiltin::Exp2 => GLSL_EXP2,
        IrBuiltin::Log => GLSL_LOG,
        IrBuiltin::Log2 => GLSL_LOG2,
        IrBuiltin::Sin => GLSL_SIN,
        IrBuiltin::Cos => GLSL_COS,
        IrBuiltin::Tan => GLSL_TAN,
        IrBuiltin::Asin => GLSL_ASIN,
        IrBuiltin::Acos => GLSL_ACOS,
        IrBuiltin::Atan => GLSL_ATAN,
        IrBuiltin::Atan2 => GLSL_ATAN2,
        IrBuiltin::Length => GLSL_LENGTH,
        IrBuiltin::Distance => GLSL_DISTANCE,
        IrBuiltin::Cross => GLSL_CROSS,
        IrBuiltin::Normalize => GLSL_NORMALIZE,
        IrBuiltin::Reflect => GLSL_REFLECT,
        IrBuiltin::Refract => GLSL_REFRACT,
        _ => return Err(spirv_err(format!("unhandled builtin {op:?}"))),
    };

    let mut ops = Vec::with_capacity(2 + args.len());
    ops.push(glsl);
    ops.push(glsl_op);
    for a in args {
        ops.push(emit_expr(fb, a)?);
    }
    Ok(fb.emit_val(OP_EXT_INST, ret_ty_id, &ops))
}

fn try_emit_const_expr(ctx: &mut SpvContext<'_>, expr: &IrExpr) -> Result<Option<u32>, ShaderError> {
    match &expr.kind {
        IrExprKind::Const(v) => Ok(Some(ctx.emit_const_val(v)?)),
        IrExprKind::GlobalConst(idx) => Ok(Some(ctx.emit_global_const(*idx)?)),
        IrExprKind::Unary { op: UnOp::Neg, expr: inner } => {
            if let IrExprKind::Const(IrConstVal::I32(v)) = inner.kind {
                return Ok(Some(ctx.const_i32(v.wrapping_neg())));
            }
            if let IrExprKind::Const(IrConstVal::F32(v)) = inner.kind {
                return Ok(Some(ctx.const_f32(-v)));
            }
            Ok(None)
        }
        IrExprKind::Construct { ty, args } => {
            if let Ty::Vec { len, .. } = ty {
                let mut ids = Vec::new();
                for a in args {
                    let Some(cid) = try_emit_const_expr(ctx, a)? else {
                        return Ok(None);
                    };
                    ids.push(cid);
                }
                let ty_id = ctx.value_ty(ty)?;
                if ids.len() == 1 && matches!(args[0].ty, Ty::Scalar(_)) {
                    return Ok(Some(ctx.const_composite(ty_id, vec![ids[0]; *len as usize])));
                }
                if ids.len() == *len as usize {
                    return Ok(Some(ctx.const_composite(ty_id, ids)));
                }
            }
            Ok(None)
        }
        _ => Ok(None),
    }
}
