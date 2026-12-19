//! Type checker, `std430` layout validator, constant folder, and IR lowering for `.spesh`.

mod builtins;
mod const_fold;
mod ctors;
mod expr_check;
mod fn_check;
mod layout;
mod lvalue;

use crate::ast::*;
use crate::diag::{Diagnostic, ErrorCode, ShaderError, Span};
use crate::ir::*;
use crate::types::*;
use std::collections::{BTreeMap, BTreeSet};

/// Maximum push-constant block size in bytes (matches `specula-gpu` `PUSH_BYTES = 128`).
pub const MAX_PUSH_BYTES: u32 = 128;
/// Maximum fixed-size array length `[T; N]`.
pub const MAX_ARRAY_LEN: u32 = 16_384;
/// Maximum total nested leaf elements inside an array literal / repeat expression.
pub const MAX_ARRAY_LEAF_ELEMS: usize = 16_384;

pub(crate) enum GlobalVal {
    SpecConst(u32, Ty),
    Const(u32, Ty),
    Binding(u32, Ty),
    Input(u32, Ty),
    Output(u32, Ty),
    Push,
}

#[derive(Clone, Copy, PartialEq, Eq)]
pub(crate) enum TypeSym {
    Struct(u32),
    Buffer(u32),
    Push,
}

pub(crate) struct CheckEnv<'a> {
    pub(crate) features: &'a BTreeSet<String>,
    pub(crate) stage: StageKind,
    pub(crate) type_syms: BTreeMap<String, TypeSym>,
    pub(crate) global_vals: BTreeMap<String, GlobalVal>,
    pub(crate) fn_indices: BTreeMap<String, u32>,
    pub(crate) structs: Vec<IrStruct>,
    pub(crate) struct_defs: Vec<StructDef>,
    pub(crate) struct_layouts: BTreeMap<u32, StructLayout>,
    pub(crate) struct_layout_errs: BTreeMap<u32, String>,
    pub(crate) buffers: Vec<IrBuffer>,
    pub(crate) buffer_defs: Vec<BufferDef>,
    pub(crate) push: Option<IrPush>,
    pub(crate) push_def: Option<PushDef>,
    pub(crate) bindings: Vec<IrBinding>,
    pub(crate) inputs: Vec<IrIo>,
    pub(crate) outputs: Vec<IrIo>,
    pub(crate) spec_consts: Vec<IrSpecConst>,
    pub(crate) spec_defs: Vec<(u32, ConstDef)>,
    pub(crate) consts: Vec<IrConst>,
    pub(crate) const_defs: Vec<ConstDef>,
    pub(crate) const_eval_state: Vec<u8>,
    pub(crate) fn_defs: Vec<FnDef>,
    pub(crate) fn_sigs: Vec<(Vec<IrParam>, Ty)>,
}

/// Validates and lowers a resolved [`Module`] into a typed [`IrModule`].
pub fn check_module(module: Module, active_features: BTreeSet<String>) -> Result<IrModule, ShaderError> {
    let active_items: Vec<&Item> = module
        .items
        .iter()
        .filter(|it| it.cfgs.iter().all(|c| c.eval(&active_features)))
        .collect();

    let mut stage_entry: Option<(usize, StageKind, bool)> = None;
    let mut fn_defs = Vec::new();
    let mut struct_defs = Vec::new();
    let mut buffer_defs = Vec::new();
    let mut push_def: Option<PushDef> = None;
    let mut binding_defs = Vec::new();
    let mut io_defs = Vec::new();
    let mut spec_defs = Vec::new();
    let mut const_defs = Vec::new();

    for it in active_items {
        match &it.kind {
            ItemKind::Feature(_) => {}
            ItemKind::Use(u) => {
                return Err(err(
                    ErrorCode::Import,
                    &it.span,
                    format!("unresolved `use {}::...` import (run `resolve_module` first)", u.module),
                ));
            }
            ItemKind::Struct(s) => struct_defs.push(s.clone()),
            ItemKind::Buffer(b) => buffer_defs.push(b.clone()),
            ItemKind::Push(p) => {
                if push_def.is_some() {
                    return Err(err(ErrorCode::Duplicate, &p.span, "duplicate `#[push]` struct; only one push block is allowed per stage"));
                }
                push_def = Some(p.clone());
            }
            ItemKind::Binding(b) => binding_defs.push(b.clone()),
            ItemKind::Io(io) => io_defs.push(io.clone()),
            ItemKind::Const(c) => {
                if let Some(sid) = c.spec_id {
                    spec_defs.push((sid, c.clone()));
                } else {
                    const_defs.push(c.clone());
                }
            }
            ItemKind::Fn(f) => {
                if let Some(ck) = f.custom {
                    return Err(err(
                        ErrorCode::CustomShader,
                        &f.span,
                        format!("unexpanded `#[shader({})]` entry point `{}`; run `expand_custom_shader` first", ck.as_str(), f.name),
                    ));
                }
                let idx = fn_defs.len();
                if let Some((sk, ed)) = f.stage {
                    if stage_entry.is_some() {
                        return Err(err(ErrorCode::Duplicate, &f.span, "multiple `#[stage(...)]` entry points in one module"));
                    }
                    stage_entry = Some((idx, sk, ed));
                }
                fn_defs.push(f.clone());
            }
        }
    }

    let (entry_fn_idx, stage, early_depth) = stage_entry.ok_or_else(|| {
        ShaderError::single(Diagnostic::new(
            ErrorCode::InvalidStage,
            Span::synthetic(&module.file),
            "missing `#[stage(vertex)]` or `#[stage(fragment)]` entry point",
        ))
    })?;

    // Pass 1: Register all top-level names & check duplicates.
    let mut type_syms = BTreeMap::new();
    for (idx, s) in struct_defs.iter().enumerate() {
        check_not_builtin_type(&s.name, &s.span)?;
        if type_syms.insert(s.name.clone(), TypeSym::Struct(idx as u32)).is_some() {
            return Err(err(ErrorCode::Duplicate, &s.span, format!("duplicate type `{}`", s.name)));
        }
    }
    for (idx, b) in buffer_defs.iter().enumerate() {
        check_not_builtin_type(&b.name, &b.span)?;
        if type_syms.insert(b.name.clone(), TypeSym::Buffer(idx as u32)).is_some() {
            return Err(err(ErrorCode::Duplicate, &b.span, format!("duplicate type `{}`", b.name)));
        }
    }
    if let Some(p) = &push_def {
        check_not_builtin_type(&p.name, &p.span)?;
        if type_syms.insert(p.name.clone(), TypeSym::Push).is_some() {
            return Err(err(ErrorCode::Duplicate, &p.span, format!("duplicate type `{}`", p.name)));
        }
    }

    let mut fn_indices = BTreeMap::new();
    for (idx, f) in fn_defs.iter().enumerate() {
        if fn_indices.insert(f.name.clone(), idx as u32).is_some() {
            return Err(err(ErrorCode::Duplicate, &f.span, format!("duplicate function `{}`", f.name)));
        }
    }

    let mut seen_bindings = BTreeSet::new();
    for b in &binding_defs {
        if !seen_bindings.insert((b.set, b.binding)) {
            return Err(err(
                ErrorCode::Duplicate,
                &b.span,
                format!("duplicate descriptor binding ({}, {})", b.set, b.binding),
            ));
        }
    }
    let mut seen_in_locs = BTreeSet::new();
    let mut seen_out_locs = BTreeSet::new();
    for io in &io_defs {
        let set = if io.is_input { &mut seen_in_locs } else { &mut seen_out_locs };
        if !set.insert(io.location) {
            let kind = if io.is_input { "input" } else { "output" };
            return Err(err(ErrorCode::Duplicate, &io.span, format!("duplicate stage {kind} location {}", io.location)));
        }
    }
    let mut seen_spec_ids = BTreeSet::new();
    for (sid, c) in &spec_defs {
        if !seen_spec_ids.insert(*sid) {
            return Err(err(ErrorCode::Duplicate, &c.span, format!("duplicate `#[spec({sid})]` id")));
        }
    }

    let pre_consts = const_defs
        .iter()
        .map(|c| IrConst {
            name: c.name.clone(),
            ty: Ty::Void,
            value: IrConstInit::Literal(IrConstVal::Bool(false)),
        })
        .collect();

    let mut env = CheckEnv {
        features: &active_features,
        stage,
        type_syms,
        global_vals: BTreeMap::new(),
        fn_indices,
        structs: Vec::new(),
        struct_defs,
        struct_layouts: BTreeMap::new(),
        struct_layout_errs: BTreeMap::new(),
        buffers: Vec::new(),
        buffer_defs,
        push: None,
        push_def,
        bindings: Vec::new(),
        inputs: Vec::new(),
        outputs: Vec::new(),
        spec_consts: Vec::new(),
        spec_defs,
        consts: pre_consts,
        const_eval_state: vec![0; const_defs.len()],
        const_defs,
        fn_defs,
        fn_sigs: Vec::new(),
    };

    if env.push_def.is_some() {
        env.global_vals.insert("pc".to_owned(), GlobalVal::Push);
    }
    for (idx, b) in binding_defs.iter().enumerate() {
        env.register_global_val(&b.name, GlobalVal::Binding(idx as u32, Ty::Void), &b.span)?;
    }
    for io in &io_defs {
        let gv = if io.is_input {
            let idx = env.inputs.len() as u32;
            env.inputs.push(IrIo { name: io.name.clone(), location: io.location, flat: io.flat, ty: Ty::Void });
            GlobalVal::Input(idx, Ty::Void)
        } else {
            let idx = env.outputs.len() as u32;
            env.outputs.push(IrIo { name: io.name.clone(), location: io.location, flat: io.flat, ty: Ty::Void });
            GlobalVal::Output(idx, Ty::Void)
        };
        env.register_global_val(&io.name, gv, &io.span)?;
    }
    for idx in 0..env.spec_defs.len() {
        let name = env.spec_defs[idx].1.name.clone();
        let span = env.spec_defs[idx].1.span.clone();
        env.register_global_val(&name, GlobalVal::SpecConst(idx as u32, Ty::Void), &span)?;
    }
    for idx in 0..env.const_defs.len() {
        let name = env.const_defs[idx].name.clone();
        let span = env.const_defs[idx].span.clone();
        env.register_global_val(&name, GlobalVal::Const(idx as u32, Ty::Void), &span)?;
    }

    // Pass 2: Layouts & signatures.
    env.resolve_all_layouts(&binding_defs, &io_defs)?;

    let (entry_params, entry_ret) = &env.fn_sigs[entry_fn_idx];
    if !entry_params.is_empty() || *entry_ret != Ty::Void {
        return Err(err(
            ErrorCode::InvalidStage,
            &env.fn_defs[entry_fn_idx].span,
            "`#[stage(...)]` entry point must take no parameters and return `()`",
        ));
    }

    // Pass 3: `#[spec]` and top-level `const`s.
    env.eval_all_spec_and_consts()?;

    // Pass 4: Function bodies, non-recursion, unreachable pruning, dead-input elimination.
    let mut ir_functions = Vec::with_capacity(env.fn_defs.len());
    let mut call_edges = vec![Vec::new(); env.fn_defs.len()];
    for (fn_idx, slot) in call_edges.iter_mut().enumerate().take(env.fn_defs.len()) {
        let (ir_fn, callees) = fn_check::check_function(&env, fn_idx)?;
        ir_functions.push(ir_fn);
        *slot = callees;
    }

    check_non_recursive(&env.fn_defs, &call_edges)?;
    let (pruned_fns, pruned_entry) = prune_unreachable_functions(ir_functions, entry_fn_idx, &call_edges);

    let mut ir = IrModule {
        file: module.file,
        stage,
        early_depth,
        custom_kind: None,
        entry_fn: pruned_entry,
        features: env.features.clone(),
        structs: env.structs,
        buffers: env.buffers,
        push: env.push,
        bindings: env.bindings,
        inputs: env.inputs,
        outputs: env.outputs,
        spec_consts: env.spec_consts,
        consts: env.consts,
        functions: pruned_fns,
    };
    ir.eliminate_dead_inputs();
    Ok(ir)
}

fn check_not_builtin_type(name: &str, span: &Span) -> Result<(), ShaderError> {
    if Ty::from_builtin_name(name).is_some() {
        return Err(err(ErrorCode::Duplicate, span, format!("cannot shadow builtin type `{name}`")));
    }
    Ok(())
}

fn check_non_recursive(fn_defs: &[FnDef], edges: &[Vec<u32>]) -> Result<(), ShaderError> {
    let mut state = vec![0u8; fn_defs.len()];
    for start in 0..fn_defs.len() {
        if state[start] == 0 {
            dfs_cycle(start, fn_defs, edges, &mut state)?;
        }
    }
    Ok(())
}

fn dfs_cycle(u: usize, fn_defs: &[FnDef], edges: &[Vec<u32>], state: &mut [u8]) -> Result<(), ShaderError> {
    state[u] = 1;
    for &v in &edges[u] {
        let vi = v as usize;
        if state[vi] == 1 {
            return Err(err(
                ErrorCode::Recursion,
                &fn_defs[u].span,
                format!("recursive call involving `{}` -> `{}` is forbidden in shaders", fn_defs[u].name, fn_defs[vi].name),
            ));
        }
        if state[vi] == 0 {
            dfs_cycle(vi, fn_defs, edges, state)?;
        }
    }
    state[u] = 2;
    Ok(())
}

fn prune_unreachable_functions(fns: Vec<IrFunction>, entry_fn: usize, edges: &[Vec<u32>]) -> (Vec<IrFunction>, u32) {
    let mut reachable = vec![false; fns.len()];
    let mut stack = vec![entry_fn];
    reachable[entry_fn] = true;
    while let Some(u) = stack.pop() {
        for &v in &edges[u] {
            let vi = v as usize;
            if !reachable[vi] {
                reachable[vi] = true;
                stack.push(vi);
            }
        }
    }
    let mut remap = vec![0u32; fns.len()];
    let mut kept = Vec::new();
    for (i, f) in fns.into_iter().enumerate() {
        if reachable[i] {
            remap[i] = kept.len() as u32;
            kept.push(f);
        }
    }
    for f in &mut kept {
        remap_calls_stmts(&mut f.body, &remap);
    }
    (kept, remap[entry_fn])
}

fn remap_calls_stmts(stmts: &mut [IrStmt], remap: &[u32]) {
    for s in stmts {
        match s {
            IrStmt::Store { target, value, .. } => {
                remap_calls_expr(target, remap);
                remap_calls_expr(value, remap);
            }
            IrStmt::Expr(e) | IrStmt::Return(Some(e)) => remap_calls_expr(e, remap),
            IrStmt::If { cond, then_body, else_body } => {
                remap_calls_expr(cond, remap);
                remap_calls_stmts(then_body, remap);
                remap_calls_stmts(else_body, remap);
            }
            IrStmt::Loop { cond, body, step, .. } => {
                if let Some(c) = cond {
                    remap_calls_expr(c, remap);
                }
                remap_calls_stmts(body, remap);
                remap_calls_stmts(step, remap);
            }
            IrStmt::Break | IrStmt::Continue | IrStmt::Discard | IrStmt::Return(None) => {}
        }
    }
}

fn remap_calls_expr(expr: &mut IrExpr, remap: &[u32]) {
    match &mut expr.kind {
        IrExprKind::Call { fn_id, args } => {
            *fn_id = remap[*fn_id as usize];
            for a in args {
                remap_calls_expr(&mut a.expr, remap);
            }
        }
        IrExprKind::SetPosition(e)
        | IrExprKind::Unary { expr: e, .. }
        | IrExprKind::Cast { expr: e, .. }
        | IrExprKind::Swizzle { base: e, .. }
        | IrExprKind::Field { base: e, .. }
        | IrExprKind::BufferField { base: e, .. }
        | IrExprKind::BufferFromUvec2 { expr: e, .. }
        | IrExprKind::PtrToUvec2 { expr: e } => remap_calls_expr(e, remap),
        IrExprKind::Binary { lhs, rhs, .. } | IrExprKind::Index { base: lhs, index: rhs, .. } => {
            remap_calls_expr(lhs, remap);
            remap_calls_expr(rhs, remap);
        }
        IrExprKind::Select { cond, then_val, else_val } => {
            remap_calls_expr(cond, remap);
            remap_calls_expr(then_val, remap);
            remap_calls_expr(else_val, remap);
        }
        IrExprKind::Construct { args, .. }
        | IrExprKind::StructLit { fields: args, .. }
        | IrExprKind::ArrayLit(args)
        | IrExprKind::Builtin { args, .. } => {
            for a in args {
                remap_calls_expr(a, remap);
            }
        }
        IrExprKind::Atomic { target, args, .. } => {
            remap_calls_expr(target, remap);
            for a in args {
                remap_calls_expr(a, remap);
            }
        }
        _ => {}
    }
}

pub(crate) fn err(code: ErrorCode, span: &Span, msg: impl Into<String>) -> ShaderError {
    ShaderError::single(Diagnostic::new(code, span.clone(), msg))
}

pub(crate) fn splat_if_scalar(expr: IrExpr, target_ty: &Ty) -> IrExpr {
    if &expr.ty == target_ty {
        return expr;
    }
    IrExpr { ty: target_ty.clone(), kind: IrExprKind::Construct { ty: target_ty.clone(), args: vec![expr] } }
}
