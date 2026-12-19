//! Topological type resolution, `std430` layout computation, and `const`/`#[spec]` evaluation.

use super::{err, fn_check, CheckEnv, GlobalVal, TypeSym, MAX_ARRAY_LEN, MAX_PUSH_BYTES};
use crate::ast::*;
use crate::diag::{ErrorCode, ShaderError, Span};
use crate::ir::*;
use crate::types::*;
use std::collections::BTreeSet;

impl<'a> CheckEnv<'a> {
    pub(crate) fn register_global_val(&mut self, name: &str, val: GlobalVal, span: &Span) -> Result<(), ShaderError> {
        if self.global_vals.insert(name.to_owned(), val).is_some() {
            return Err(err(ErrorCode::Duplicate, span, format!("duplicate global symbol `{name}`")));
        }
        Ok(())
    }

    pub(crate) fn resolve_all_layouts(&mut self, binding_defs: &[BindingDef], io_defs: &[IoVar]) -> Result<(), ShaderError> {
        let mut s_state = vec![0u8; self.struct_defs.len()];
        let mut s_fields: Vec<Vec<(String, Ty, Span)>> = vec![Vec::new(); self.struct_defs.len()];
        for i in 0..self.struct_defs.len() {
            self.resolve_struct_topo(i, &mut s_state, &mut s_fields)?;
        }

        for (i, sdef) in self.struct_defs.iter().enumerate() {
            let layout = self.struct_layouts.get(&(i as u32)).cloned();
            let fields = s_fields[i]
                .iter()
                .enumerate()
                .map(|(fi, (name, ty, _))| IrField {
                    name: name.clone(),
                    ty: ty.clone(),
                    offset: layout.as_ref().map_or(0, |l| l.field_offsets[fi]),
                })
                .collect();
            self.structs.push(IrStruct { name: sdef.name.clone(), fields, layout });
        }

        let bdefs = self.buffer_defs.clone();
        for bdef in &bdefs {
            let resolved = self.resolve_fields(&bdef.fields, &bdef.span)?;
            let tys: Vec<Ty> = resolved.iter().map(|(_, t, _)| t.clone()).collect();
            let layout = std430_struct_layout(&tys, &self.struct_layouts, true)
                .map_err(|msg| self.layout_err(&bdef.span, &tys, msg))?;
            let fields = resolved
                .into_iter()
                .enumerate()
                .map(|(i, (name, ty, _))| IrField { name, ty, offset: layout.field_offsets[i] })
                .collect();
            self.buffers.push(IrBuffer {
                name: bdef.name.clone(),
                readonly: bdef.readonly,
                align: bdef.align,
                fields,
                layout,
            });
        }

        if let Some(pdef) = self.push_def.clone() {
            let resolved = self.resolve_fields(&pdef.fields, &pdef.span)?;
            let tys: Vec<Ty> = resolved.iter().map(|(_, t, _)| t.clone()).collect();
            let layout = std430_struct_layout(&tys, &self.struct_layouts, false)
                .map_err(|msg| self.layout_err(&pdef.span, &tys, msg))?;
            if layout.size > MAX_PUSH_BYTES {
                return Err(err(
                    ErrorCode::InvalidLayout,
                    &pdef.span,
                    format!("push constant block `{}` is {} bytes, exceeding MAX_PUSH_BYTES ({MAX_PUSH_BYTES})", pdef.name, layout.size),
                ));
            }
            let fields = resolved
                .into_iter()
                .enumerate()
                .map(|(i, (name, ty, _))| IrField { name, ty, offset: layout.field_offsets[i] })
                .collect();
            self.push = Some(IrPush { name: pdef.name, fields, layout });
        }

        for (idx, b) in binding_defs.iter().enumerate() {
            let ty = self.resolve_type(&b.ty, true)?;
            if !matches!(ty, Ty::Sampler2d | Ty::Sampler2dArrayShadow | Ty::Sampler2dArray) {
                return Err(err(
                    ErrorCode::InvalidLayout,
                    &b.span,
                    format!("uniform binding `{}` must be `sampler2d`, `sampler2d_array_shadow`, or `[sampler2d]` (got `{ty}`)", b.name),
                ));
            }
            self.bindings.push(IrBinding { name: b.name.clone(), set: b.set, binding: b.binding, ty: ty.clone() });
            if let Some(GlobalVal::Binding(i, t)) = self.global_vals.get_mut(&b.name) {
                *i = idx as u32;
                *t = ty;
            }
        }

        let mut in_idx = 0usize;
        let mut out_idx = 0usize;
        for io in io_defs {
            let ty = self.resolve_type(&io.ty, false)?;
            if matches!(
                ty,
                Ty::Void | Ty::Sampler2d | Ty::Sampler2dArrayShadow | Ty::Sampler2dArray | Ty::BufferPtr(_) | Ty::RuntimeArray { .. }
            ) {
                return Err(err(ErrorCode::InvalidLayout, &io.span, format!("invalid stage I/O type `{ty}` for `{}`", io.name)));
            }
            if io.is_input {
                if self.stage == StageKind::Fragment && ty.is_int_scalar_or_vec() && !io.flat {
                    return Err(err(
                        ErrorCode::InvalidStage,
                        &io.span,
                        format!("fragment input `{}` of integer type `{ty}` requires `#[flat]`", io.name),
                    ));
                }
                self.inputs[in_idx].ty = ty.clone();
                if let Some(GlobalVal::Input(_, t)) = self.global_vals.get_mut(&io.name) {
                    *t = ty;
                }
                in_idx += 1;
            } else {
                self.outputs[out_idx].ty = ty.clone();
                if let Some(GlobalVal::Output(_, t)) = self.global_vals.get_mut(&io.name) {
                    *t = ty;
                }
                out_idx += 1;
            }
        }

        let fdefs = self.fn_defs.clone();
        for f in &fdefs {
            let mut params = Vec::new();
            let mut seen_p = BTreeSet::new();
            for p in &f.params {
                if !p.cfgs.iter().all(|c| c.eval(self.features)) {
                    continue;
                }
                if !seen_p.insert(p.name.clone()) {
                    return Err(err(ErrorCode::Duplicate, &p.span, format!("duplicate parameter `{}` in `{}`", p.name, f.name)));
                }
                let ty = self.resolve_type(&p.ty, false)?;
                if matches!(ty, Ty::Void | Ty::RuntimeArray { .. } | Ty::Sampler2dArray) {
                    return Err(err(ErrorCode::TypeMismatch, &p.span, format!("invalid parameter type `{ty}`")));
                }
                params.push(IrParam { name: p.name.clone(), ty, is_mut: p.is_mut });
            }
            let ret = match &f.ret {
                Some(r) => {
                    let t = self.resolve_type(r, false)?;
                    if matches!(t, Ty::RuntimeArray { .. } | Ty::Sampler2dArray) {
                        return Err(err(ErrorCode::TypeMismatch, &r.span, format!("invalid return type `{t}`")));
                    }
                    t
                }
                None => Ty::Void,
            };
            self.fn_sigs.push((params, ret));
        }

        Ok(())
    }

    fn resolve_struct_topo(
        &mut self,
        idx: usize,
        state: &mut [u8],
        out_fields: &mut [Vec<(String, Ty, Span)>],
    ) -> Result<(), ShaderError> {
        if state[idx] == 2 {
            return Ok(());
        }
        if state[idx] == 1 {
            return Err(err(
                ErrorCode::Cycle,
                &self.struct_defs[idx].span,
                format!("cyclic struct definition involving `{}`", self.struct_defs[idx].name),
            ));
        }
        state[idx] = 1;
        let sdef = self.struct_defs[idx].clone();
        let resolved = self.resolve_fields(&sdef.fields, &sdef.span)?;
        for (_, ty, _) in &resolved {
            self.visit_struct_deps(ty, state, out_fields)?;
        }
        let tys: Vec<Ty> = resolved.iter().map(|(_, t, _)| t.clone()).collect();
        match std430_struct_layout(&tys, &self.struct_layouts, false) {
            Ok(sl) => {
                self.struct_layouts.insert(idx as u32, sl);
            }
            Err(msg) => {
                self.struct_layout_errs.insert(idx as u32, msg);
            }
        }
        out_fields[idx] = resolved;
        state[idx] = 2;
        Ok(())
    }

    fn visit_struct_deps(
        &mut self,
        ty: &Ty,
        state: &mut [u8],
        out_fields: &mut [Vec<(String, Ty, Span)>],
    ) -> Result<(), ShaderError> {
        match ty {
            Ty::Struct(id) => self.resolve_struct_topo(*id as usize, state, out_fields),
            Ty::Array { elem, .. } | Ty::RuntimeArray { elem } => self.visit_struct_deps(elem, state, out_fields),
            _ => Ok(()),
        }
    }

    fn layout_err(&self, span: &Span, tys: &[Ty], fallback: String) -> ShaderError {
        for ty in tys {
            if let Ty::Struct(id) = ty {
                if let Some(reason) = self.struct_layout_errs.get(id) {
                    return err(ErrorCode::InvalidLayout, span, reason.clone());
                }
            }
        }
        err(ErrorCode::InvalidLayout, span, fallback)
    }

    fn resolve_fields(&mut self, fields: &[FieldDef], parent_span: &Span) -> Result<Vec<(String, Ty, Span)>, ShaderError> {
        let mut out = Vec::new();
        let mut seen = BTreeSet::new();
        for f in fields {
            if !f.cfgs.iter().all(|c| c.eval(self.features)) {
                continue;
            }
            if !seen.insert(f.name.clone()) {
                return Err(err(ErrorCode::Duplicate, &f.span, format!("duplicate struct field `{}`", f.name)));
            }
            let ty = self.resolve_type(&f.ty, true)?;
            if ty == Ty::Void {
                return Err(err(ErrorCode::InvalidLayout, &f.span, "struct field cannot have `void` type"));
            }
            out.push((f.name.clone(), ty, f.span.clone()));
        }
        if out.is_empty() {
            return Err(err(ErrorCode::InvalidLayout, parent_span, "struct must have at least one active field"));
        }
        Ok(out)
    }

    pub(crate) fn resolve_type(&mut self, te: &TypeExpr, allow_unsized: bool) -> Result<Ty, ShaderError> {
        match &te.kind {
            TypeExprKind::Named(name) => {
                if let Some(t) = Ty::from_builtin_name(name) {
                    return Ok(t);
                }
                match self.type_syms.get(name).copied() {
                    Some(TypeSym::Struct(id)) => Ok(Ty::Struct(id)),
                    Some(TypeSym::Buffer(id)) => Ok(Ty::BufferPtr(id)),
                    Some(TypeSym::Push) => Err(err(
                        ErrorCode::UnknownType,
                        &te.span,
                        format!("`#[push]` struct `{name}` cannot be used as a value type"),
                    )),
                    None => Err(err(ErrorCode::UnknownType, &te.span, format!("unknown type `{name}`"))),
                }
            }
            TypeExprKind::Array { elem, len } => {
                let inner = self.resolve_type(elem, false)?;
                if inner == Ty::Void {
                    return Err(err(ErrorCode::TypeMismatch, &te.span, "array element type cannot be `void`"));
                }
                match len {
                    None => {
                        if !allow_unsized {
                            return Err(err(
                                ErrorCode::TypeMismatch,
                                &te.span,
                                "unsized array `[T]` is only valid in `#[buffer]` trailing fields or `[sampler2d]` bindings",
                            ));
                        }
                        if inner == Ty::Sampler2d {
                            Ok(Ty::Sampler2dArray)
                        } else {
                            Ok(Ty::RuntimeArray { elem: Box::new(inner) })
                        }
                    }
                    Some(len_expr) => {
                        if matches!(
                            inner,
                            Ty::Sampler2d | Ty::Sampler2dArrayShadow | Ty::Sampler2dArray | Ty::RuntimeArray { .. }
                        ) {
                            return Err(err(ErrorCode::TypeMismatch, &te.span, "fixed-size sampler or runtime arrays are not supported; use `[sampler2d]`"));
                        }
                        let n = self.eval_array_len(len_expr)?;
                        Ok(Ty::Array { elem: Box::new(inner), len: n })
                    }
                }
            }
        }
    }

    pub(crate) fn eval_array_len(&mut self, expr: &Expr) -> Result<u32, ShaderError> {
        let (val, _, _) = self.eval_const_expr_raw(expr, None)?;
        let n = match val {
            IrConstVal::I32(v) if v > 0 => v as u32,
            IrConstVal::U32(v) if v > 0 => v,
            _ => {
                return Err(err(
                    ErrorCode::TypeMismatch,
                    &expr.span,
                    "array length must be a positive constant integer",
                ));
            }
        };
        if n > MAX_ARRAY_LEN {
            return Err(err(
                ErrorCode::LimitExceeded,
                &expr.span,
                format!("array length {n} exceeds limit ({MAX_ARRAY_LEN})"),
            ));
        }
        Ok(n)
    }

    pub(crate) fn eval_all_spec_and_consts(&mut self) -> Result<(), ShaderError> {
        let sdefs = self.spec_defs.clone();
        for (idx, (sid, sc)) in sdefs.iter().enumerate() {
            let ty = self.resolve_type(&sc.ty, false)?;
            if !matches!(ty, Ty::Scalar(_)) {
                return Err(err(
                    ErrorCode::TypeMismatch,
                    &sc.span,
                    format!("`#[spec({sid})]` constant `{}` must have scalar type (`bool`, `i32`, `u32`, `f32`), got `{ty}`", sc.name),
                ));
            }
            let (val, uses_spec, _) = self.eval_const_expr_raw(&sc.value, Some(&ty))?;
            if uses_spec {
                return Err(err(
                    ErrorCode::InvalidLayout,
                    &sc.span,
                    format!("`#[spec({sid})]` default cannot depend on another `#[spec]` constant"),
                ));
            }
            self.spec_consts.push(IrSpecConst { name: sc.name.clone(), spec_id: *sid, ty: ty.clone(), default: val });
            if let Some(GlobalVal::SpecConst(i, t)) = self.global_vals.get_mut(&sc.name) {
                *i = idx as u32;
                *t = ty;
            }
        }

        for idx in 0..self.const_defs.len() {
            self.eval_top_const(idx)?;
        }
        Ok(())
    }

    fn eval_top_const(&mut self, idx: usize) -> Result<(), ShaderError> {
        match self.const_eval_state[idx] {
            2 => return Ok(()),
            1 => {
                return Err(err(
                    ErrorCode::Cycle,
                    &self.const_defs[idx].span,
                    format!("cyclic `const` initializer for `{}`", self.const_defs[idx].name),
                ));
            }
            _ => {}
        }
        self.const_eval_state[idx] = 1;
        let cdef = self.const_defs[idx].clone();
        let ty = self.resolve_type(&cdef.ty, false)?;
        if matches!(ty, Ty::Void | Ty::RuntimeArray { .. } | Ty::Sampler2d | Ty::Sampler2dArrayShadow | Ty::Sampler2dArray | Ty::BufferPtr(_)) {
            return Err(err(ErrorCode::TypeMismatch, &cdef.span, format!("invalid constant type `{ty}`")));
        }

        let uses_spec = self.expr_uses_spec(&cdef.value)?;
        let init = if uses_spec {
            let ir_expr = fn_check::check_const_spec_expr(self, &cdef.value, &ty)?;
            IrConstInit::SpecExpr(Box::new(ir_expr))
        } else {
            let (val, _, _) = self.eval_const_expr_raw(&cdef.value, Some(&ty))?;
            IrConstInit::Literal(val)
        };
        self.consts[idx] = IrConst { name: cdef.name.clone(), ty: ty.clone(), value: init };
        if let Some(GlobalVal::Const(i, t)) = self.global_vals.get_mut(&cdef.name) {
            *i = idx as u32;
            *t = ty;
        }
        self.const_eval_state[idx] = 2;
        Ok(())
    }

    fn expr_uses_spec(&mut self, expr: &Expr) -> Result<bool, ShaderError> {
        match &expr.kind {
            ExprKind::Ident(name) => match self.global_vals.get(name) {
                Some(GlobalVal::SpecConst(_, _)) => Ok(true),
                Some(GlobalVal::Const(idx, _)) => {
                    let i = *idx as usize;
                    self.eval_top_const(i)?;
                    Ok(matches!(self.consts[i].value, IrConstInit::SpecExpr(_)))
                }
                _ => Ok(false),
            },
            ExprKind::Unary { expr: e, .. } | ExprKind::Cast { expr: e, .. } | ExprKind::Field { base: e, .. } => {
                self.expr_uses_spec(e)
            }
            ExprKind::Binary { lhs, rhs, .. } | ExprKind::Index { base: lhs, index: rhs } => {
                Ok(self.expr_uses_spec(lhs)? || self.expr_uses_spec(rhs)?)
            }
            ExprKind::Call { callee, args } => {
                let mut used = self.expr_uses_spec(callee)?;
                for a in args {
                    if self.expr_uses_spec(&a.expr)? {
                        used = true;
                    }
                }
                Ok(used)
            }
            ExprKind::StructLit { fields, .. } => {
                let mut used = false;
                for (_, e) in fields {
                    if self.expr_uses_spec(e)? {
                        used = true;
                    }
                }
                Ok(used)
            }
            ExprKind::ArrayLit(es) => {
                let mut used = false;
                for e in es {
                    if self.expr_uses_spec(e)? {
                        used = true;
                    }
                }
                Ok(used)
            }
            ExprKind::ArrayRepeat { elem, len } => Ok(self.expr_uses_spec(elem)? || self.expr_uses_spec(len)?),
            ExprKind::IfExpr { cond, .. } => self.expr_uses_spec(cond),
            _ => Ok(false),
        }
    }

    pub(crate) fn eval_const_expr_raw(
        &mut self,
        expr: &Expr,
        expected: Option<&Ty>,
    ) -> Result<(IrConstVal, bool, Ty), ShaderError> {
        let ir = fn_check::check_pure_const_expr(self, expr, expected)?;
        match ir.kind {
            IrExprKind::Const(v) => Ok((v, false, ir.ty)),
            _ => Err(err(ErrorCode::TypeMismatch, &expr.span, "expression is not a compile-time constant")),
        }
    }

    pub(crate) fn lookup_top_const_val(&mut self, name: &str, span: &Span) -> Result<Option<(Ty, IrConstInit, u32)>, ShaderError> {
        enum Found {
            Const(u32),
            Spec(u32, Ty),
        }
        let found = match self.global_vals.get(name) {
            Some(GlobalVal::Const(idx, _)) => Some(Found::Const(*idx)),
            Some(GlobalVal::SpecConst(idx, ty)) => Some(Found::Spec(*idx, ty.clone())),
            _ => None,
        };
        let _ = span;
        match found {
            Some(Found::Const(idx)) => {
                let i = idx as usize;
                self.eval_top_const(i)?;
                let c = &self.consts[i];
                Ok(Some((c.ty.clone(), c.value.clone(), idx)))
            }
            Some(Found::Spec(id, ty)) => Ok(Some((
                ty,
                IrConstInit::SpecExpr(Box::new(IrExpr { ty: Ty::Void, kind: IrExprKind::SpecConst(id) })),
                id,
            ))),
            None => Ok(None),
        }
    }
}
