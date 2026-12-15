//! Module `use` resolution, `#[cfg(...)]` pruning, and cycle detection for `.spesh`.

use crate::ast::*;
use crate::diag::{Diagnostic, ErrorCode, ShaderError, Span};
use crate::lex::lex;
use crate::parse::parse;
use std::collections::{BTreeMap, BTreeSet};
use std::path::{Path, PathBuf};

/// Resolves imported module names (`use frame::*` -> `frame.spesh`) into source text.
pub trait SourceLoader {
    fn load(&self, module: &str) -> Result<(String, String), String>;
}

/// Loader that refuses all imports (for self-contained single-file shaders).
pub struct EmptyLoader;
impl SourceLoader for EmptyLoader {
    fn load(&self, module: &str) -> Result<(String, String), String> {
        Err(format!("no shader module loader configured (cannot import `{module}`)"))
    }
}

/// In-memory module table (deterministic `BTreeMap`, ideal for tests & embedded libraries).
#[derive(Clone, Debug, Default)]
pub struct MemoryLoader {
    pub modules: BTreeMap<String, String>,
}

impl MemoryLoader {
    pub fn insert(&mut self, module: impl Into<String>, source: impl Into<String>) {
        self.modules.insert(module.into(), source.into());
    }
}

impl SourceLoader for MemoryLoader {
    fn load(&self, module: &str) -> Result<(String, String), String> {
        self.modules
            .get(module)
            .map(|s| (format!("{module}.spesh"), s.clone()))
            .ok_or_else(|| format!("shader module `{module}` not found"))
    }
}

/// Filesystem directory loader (confines names to plain `[a-z0-9_]` identifiers, never path traversal).
pub struct DirLoader {
    pub root: PathBuf,
}

impl DirLoader {
    pub fn new(root: impl AsRef<Path>) -> Self {
        Self { root: root.as_ref().to_path_buf() }
    }
}

impl SourceLoader for DirLoader {
    fn load(&self, module: &str) -> Result<(String, String), String> {
        if module.is_empty() || !module.bytes().all(|b| b.is_ascii_alphanumeric() || b == b'_') {
            return Err(format!("invalid shader module name `{module}`"));
        }
        let path = self.root.join(format!("{module}.spesh"));
        let text = std::fs::read_to_string(&path).map_err(|e| format!("could not read {}: {e}", path.display()))?;
        Ok((format!("{module}.spesh"), text))
    }
}

/// Resolves `feature` declarations, `#[cfg(...)]` attributes, and `use` imports into a single
/// flat [`Module`] ready for type checking.
pub fn resolve_module(
    root: Module,
    initial_features: &BTreeSet<String>,
    loader: &dyn SourceLoader,
) -> Result<(Module, BTreeSet<String>), ShaderError> {
    // 1. Collect all active `feature NAME;` flags from the root file (fixed-point in case a
    //    `feature` declaration itself is guarded by `#[cfg(...)]`).
    let mut flags = initial_features.clone();
    loop {
        let before = flags.len();
        for item in &root.items {
            if item.cfgs.iter().all(|c| c.eval(&flags)) {
                if let ItemKind::Feature(name) = &item.kind {
                    flags.insert(name.clone());
                }
            }
        }
        if flags.len() == before {
            break;
        }
    }

    // 2. Recursively expand `use` declarations in deterministic depth-first order with cycle checks.
    let mut visited = BTreeSet::new();
    let mut stack = Vec::new();
    let mut out_items = Vec::new();
    expand_into(&root, &flags, loader, &mut visited, &mut stack, &mut out_items)?;

    Ok((Module { file: root.file, items: out_items }, flags))
}

fn expand_into(
    module: &Module,
    flags: &BTreeSet<String>,
    loader: &dyn SourceLoader,
    visited: &mut BTreeSet<String>,
    stack: &mut Vec<String>,
    out: &mut Vec<Item>,
) -> Result<(), ShaderError> {
    for item in &module.items {
        if !item.cfgs.iter().all(|c| c.eval(flags)) {
            continue;
        }
        match &item.kind {
            ItemKind::Feature(_) => {}
            ItemKind::Use(u) => {
                if stack.iter().any(|s| s == &u.module) {
                    return Err(ShaderError::single(Diagnostic::new(
                        ErrorCode::Cycle,
                        item.span.clone(),
                        format!("cyclic shader module import `{}`", u.module),
                    )));
                }
                if !visited.contains(&u.module) {
                    let (dep_file, dep_src) = loader.load(&u.module).map_err(|msg| {
                        ShaderError::single(Diagnostic::new(ErrorCode::Import, item.span.clone(), msg))
                    })?;
                    let tokens = lex(&dep_file, &dep_src)?;
                    let dep_mod = parse(&dep_file, &tokens)?;
                    // Also pick up unconditional `feature` flags inside imported modules (e.g. `GI_FIELDS`)
                    let mut dep_flags = flags.clone();
                    for di in &dep_mod.items {
                        if di.cfgs.iter().all(|c| c.eval(&dep_flags)) {
                            if let ItemKind::Feature(f) = &di.kind {
                                dep_flags.insert(f.clone());
                            }
                        }
                    }
                    stack.push(u.module.clone());
                    let mut dep_items = Vec::new();
                    expand_into(&dep_mod, &dep_flags, loader, visited, stack, &mut dep_items)?;
                    stack.pop();
                    visited.insert(u.module.clone());

                    // Validate named imports if requested (keep transitive dependencies in order).
                    if let UseItems::Named(wanted) = &u.items {
                        let available: BTreeSet<&str> = dep_items.iter().filter_map(item_name).collect();
                        for w in wanted {
                            if !available.contains(w.as_str()) {
                                return Err(ShaderError::single(Diagnostic::new(
                                    ErrorCode::Import,
                                    item.span.clone(),
                                    format!("module `{}` does not export item `{w}`", u.module),
                                )));
                            }
                        }
                    }
                    out.extend(dep_items);
                }
            }
            _ => {
                out.push(prune_item(item, flags));
            }
        }
    }
    Ok(())
}

fn item_name(item: &Item) -> Option<&str> {
    match &item.kind {
        ItemKind::Struct(s) => Some(&s.name),
        ItemKind::Buffer(b) => Some(&b.name),
        ItemKind::Push(p) => Some(&p.name),
        ItemKind::Binding(b) => Some(&b.name),
        ItemKind::Io(io) => Some(&io.name),
        ItemKind::Const(c) => Some(&c.name),
        ItemKind::Fn(f) => Some(&f.name),
        ItemKind::Feature(_) | ItemKind::Use(_) => None,
    }
}

fn prune_item(item: &Item, flags: &BTreeSet<String>) -> Item {
    let mut cloned = item.clone();
    cloned.cfgs.clear();
    match &mut cloned.kind {
        ItemKind::Struct(s) => s.fields.retain(|f| f.cfgs.iter().all(|c| c.eval(flags))),
        ItemKind::Buffer(b) => b.fields.retain(|f| f.cfgs.iter().all(|c| c.eval(flags))),
        ItemKind::Push(p) => p.fields.retain(|f| f.cfgs.iter().all(|c| c.eval(flags))),
        ItemKind::Fn(f) => {
            f.params.retain(|p| p.cfgs.iter().all(|c| c.eval(flags)));
            prune_block(&mut f.body, flags);
        }
        _ => {}
    }
    cloned
}

fn prune_block(block: &mut Block, flags: &BTreeSet<String>) {
    block.stmts.retain(|s| s.cfgs.iter().all(|c| c.eval(flags)));
    for s in &mut block.stmts {
        s.cfgs.clear();
        match &mut s.kind {
            StmtKind::Block(b) => prune_block(b, flags),
            StmtKind::If { then_br, else_br, .. } => {
                prune_block(then_br, flags);
                if let Some(eb) = else_br {
                    prune_else(eb, flags);
                }
            }
            StmtKind::For { body, .. } | StmtKind::While { body, .. } | StmtKind::Loop { body, .. } => {
                prune_block(body, flags);
            }
            StmtKind::Let { init: Some(e), .. }
            | StmtKind::Const { value: e, .. }
            | StmtKind::Expr(e)
            | StmtKind::Return(Some(e)) => prune_expr(e, flags),
            StmtKind::Assign { target, value, .. } => {
                prune_expr(target, flags);
                prune_expr(value, flags);
            }
            _ => {}
        }
    }
    if let Some(t) = &mut block.tail {
        prune_expr(t, flags);
    }
}

fn prune_else(eb: &mut ElseBranch, flags: &BTreeSet<String>) {
    match eb {
        ElseBranch::Block(b) => prune_block(b, flags),
        ElseBranch::If(stmt) => {
            if let StmtKind::If { then_br, else_br, .. } = &mut stmt.kind {
                prune_block(then_br, flags);
                if let Some(next) = else_br {
                    prune_else(next, flags);
                }
            }
        }
    }
}

fn prune_expr(expr: &mut Expr, flags: &BTreeSet<String>) {
    match &mut expr.kind {
        ExprKind::Unary { expr: e, .. } | ExprKind::Cast { expr: e, .. } | ExprKind::Field { base: e, .. } => {
            prune_expr(e, flags);
        }
        ExprKind::Binary { lhs, rhs, .. } | ExprKind::Index { base: lhs, index: rhs } => {
            prune_expr(lhs, flags);
            prune_expr(rhs, flags);
        }
        ExprKind::Call { callee, args } => {
            prune_expr(callee, flags);
            for a in args {
                prune_expr(&mut a.expr, flags);
            }
        }
        ExprKind::StructLit { fields, .. } => {
            for (_, e) in fields {
                prune_expr(e, flags);
            }
        }
        ExprKind::ArrayLit(es) => {
            for e in es {
                prune_expr(e, flags);
            }
        }
        ExprKind::ArrayRepeat { elem, len } => {
            prune_expr(elem, flags);
            prune_expr(len, flags);
        }
        ExprKind::IfExpr { cond, then_br, else_br } => {
            prune_expr(cond, flags);
            prune_block(then_br, flags);
            prune_block(else_br, flags);
        }
        _ => {}
    }
}

/// Checks that a module's file name span is non-empty (helper for tests).
pub fn is_valid_ident(s: &str) -> bool {
    !s.is_empty()
        && s.bytes().enumerate().all(|(i, b)| {
            if i == 0 {
                b.is_ascii_alphabetic() || b == b'_'
            } else {
                b.is_ascii_alphanumeric() || b == b'_'
            }
        })
}

/// Helper to build a diagnostic at a synthetic span.
pub fn import_err(file: &str, msg: impl Into<String>) -> ShaderError {
    ShaderError::single(Diagnostic::new(ErrorCode::Import, Span::synthetic(file), msg))
}
