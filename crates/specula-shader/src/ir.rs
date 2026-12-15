//! Typed structured intermediate representation (IR) shared by the SPIR-V 1.6 and MSL 3.x
//! backends, plus dead-input elimination and machine-readable shader reflection.

use crate::ast::{AssignOp, BinOp, CustomShaderKind, LoopControl, StageKind, UnOp};
use crate::types::{StructLayout, Ty};
use specula_core::Json;
use std::collections::BTreeSet;

/// Complete validated, lowered shader module for a single stage.
#[derive(Clone, Debug)]
pub struct IrModule {
    pub file: String,
    pub stage: StageKind,
    pub early_depth: bool,
    pub custom_kind: Option<CustomShaderKind>,
    pub entry_fn: u32,
    pub features: BTreeSet<String>,
    pub structs: Vec<IrStruct>,
    pub buffers: Vec<IrBuffer>,
    pub push: Option<IrPush>,
    pub bindings: Vec<IrBinding>,
    pub inputs: Vec<IrIo>,
    pub outputs: Vec<IrIo>,
    pub spec_consts: Vec<IrSpecConst>,
    pub consts: Vec<IrConst>,
    pub functions: Vec<IrFunction>,
}

#[derive(Clone, Debug)]
pub struct IrField {
    pub name: String,
    pub ty: Ty,
    pub offset: u32,
}

#[derive(Clone, Debug)]
pub struct IrStruct {
    pub name: String,
    pub fields: Vec<IrField>,
    pub layout: Option<StructLayout>,
}

#[derive(Clone, Debug)]
pub struct IrBuffer {
    pub name: String,
    pub readonly: bool,
    pub align: u32,
    pub fields: Vec<IrField>,
    pub layout: StructLayout,
}

#[derive(Clone, Debug)]
pub struct IrPush {
    pub name: String,
    pub fields: Vec<IrField>,
    pub layout: StructLayout,
}

#[derive(Clone, Debug)]
pub struct IrBinding {
    pub name: String,
    pub set: u32,
    pub binding: u32,
    pub ty: Ty,
}

#[derive(Clone, Debug)]
pub struct IrIo {
    pub name: String,
    pub location: u32,
    pub flat: bool,
    pub ty: Ty,
}

#[derive(Clone, Debug)]
pub struct IrSpecConst {
    pub name: String,
    pub spec_id: u32,
    pub ty: Ty,
    pub default: IrConstVal,
}

#[derive(Clone, Debug)]
pub struct IrConst {
    pub name: String,
    pub ty: Ty,
    pub value: IrConstInit,
}

#[derive(Clone, Debug)]
pub enum IrConstInit {
    /// Fully folded compile-time constant value.
    Literal(IrConstVal),
    /// Derived from one or more `#[spec(id)]` constants (emitted via `OpSpecConstantOp` in SPIR-V).
    SpecExpr(Box<IrExpr>),
}

#[derive(Clone, Debug, PartialEq)]
pub enum IrConstVal {
    Bool(bool),
    I32(i32),
    U32(u32),
    F32(f32),
    Composite(Ty, Vec<IrConstVal>),
}

#[derive(Clone, Debug)]
pub struct IrParam {
    pub name: String,
    pub ty: Ty,
    pub is_mut: bool,
}

#[derive(Clone, Debug)]
pub struct IrLocal {
    pub name: String,
    pub ty: Ty,
    pub is_mut: bool,
}

#[derive(Clone, Debug)]
pub struct IrFunction {
    pub name: String,
    pub params: Vec<IrParam>,
    pub ret: Ty,
    pub locals: Vec<IrLocal>,
    pub body: Vec<IrStmt>,
}

#[derive(Clone, Debug)]
pub enum IrStmt {
    Store { target: IrExpr, op: AssignOp, value: IrExpr },
    Expr(IrExpr),
    If { cond: IrExpr, then_body: Vec<IrStmt>, else_body: Vec<IrStmt> },
    /// Structured loop: `init` runs before header, `cond` tested in header, `step` runs in continue block.
    Loop {
        cond: Option<IrExpr>,
        body: Vec<IrStmt>,
        step: Vec<IrStmt>,
        control: LoopControl,
    },
    Break,
    Continue,
    Discard,
    Return(Option<IrExpr>),
}

#[derive(Clone, Debug)]
pub struct IrExpr {
    pub ty: Ty,
    pub kind: IrExprKind,
}

#[derive(Clone, Debug)]
pub enum IrExprKind {
    Const(IrConstVal),
    Local(u32),
    Param(u32),
    SpecConst(u32),
    GlobalConst(u32),
    Input(u32),
    Output(u32),
    Push,
    Binding(u32),
    VertexIndex,
    InstanceIndex,
    FragCoord,
    SetPosition(Box<IrExpr>),
    Unary { op: UnOp, expr: Box<IrExpr> },
    Binary { op: BinOp, lhs: Box<IrExpr>, rhs: Box<IrExpr> },
    Cast { expr: Box<IrExpr>, to: Ty },
    Construct { ty: Ty, args: Vec<IrExpr> },
    StructLit { struct_id: u32, fields: Vec<IrExpr> },
    ArrayLit(Vec<IrExpr>),
    Swizzle { base: Box<IrExpr>, indices: Vec<u8> },
    Field { base: Box<IrExpr>, field_idx: u32 },
    BufferField { base: Box<IrExpr>, buffer_id: u32, field_idx: u32 },
    PushField { field_idx: u32 },
    Index { base: Box<IrExpr>, index: Box<IrExpr>, nonuniform: bool },
    Select { cond: Box<IrExpr>, then_val: Box<IrExpr>, else_val: Box<IrExpr> },
    Call { fn_id: u32, args: Vec<IrCallArg> },
    Builtin { op: IrBuiltin, args: Vec<IrExpr> },
    BufferFromUvec2 { buffer_id: u32, expr: Box<IrExpr> },
    PtrToUvec2 { expr: Box<IrExpr> },
    Atomic { op: IrAtomicOp, target: Box<IrExpr>, args: Vec<IrExpr> },
}

#[derive(Clone, Debug)]
pub struct IrCallArg {
    pub is_mut: bool,
    pub expr: IrExpr,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum IrAtomicOp {
    Add,
    Max,
    CompareExchange,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum IrBuiltin {
    Abs,
    Sign,
    Floor,
    Ceil,
    Round,
    Trunc,
    Fract,
    Min,
    Max,
    Clamp,
    Mix,
    Step,
    Smoothstep,
    Sqrt,
    InverseSqrt,
    Exp,
    Exp2,
    Log,
    Log2,
    Pow,
    Sin,
    Cos,
    Tan,
    Asin,
    Acos,
    Atan,
    Atan2,
    Length,
    Distance,
    Dot,
    Cross,
    Normalize,
    Reflect,
    Refract,
    Transpose,
    LessThan,
    LessThanEqual,
    GreaterThan,
    GreaterThanEqual,
    Equal,
    NotEqual,
    All,
    Any,
    Not,
    Dfdx,
    Dfdy,
    Fwidth,
    BitcastF32,
    BitcastU32,
    BitcastVec4,
    UnpackHalf2x16,
    Sample,
    SampleLod,
    SampleGrad,
    SampleShadow,
    Gather,
    GatherOffset,
    TexelFetch,
    TextureSize,
    Mod,
}

impl IrModule {
    /// Removes stage inputs that are never referenced by any reachable function, remapping
    /// `IrExprKind::Input(idx)` cleanly. Guarantees dead inputs (such as `v_tint` in
    /// `mesh_tex.frag` / `mesh_tex_form.frag`) are absent from SPIR-V and MSL interfaces.
    pub fn eliminate_dead_inputs(&mut self) {
        let mut used = BTreeSet::new();
        for f in &self.functions {
            collect_used_inputs_stmts(&f.body, &mut used);
        }
        if used.len() == self.inputs.len() {
            return;
        }
        let mut remap = vec![u32::MAX; self.inputs.len()];
        let mut kept = Vec::new();
        for (old_idx, io) in self.inputs.iter().enumerate() {
            if used.contains(&(old_idx as u32)) {
                remap[old_idx] = kept.len() as u32;
                kept.push(io.clone());
            }
        }
        self.inputs = kept;
        for f in &mut self.functions {
            remap_inputs_stmts(&mut f.body, &remap);
        }
    }

    /// Produces structured reflection metadata for engine tooling and ABI assertions.
    pub fn reflection(&self) -> Reflection {
        let s_names: Vec<String> = self.structs.iter().map(|s| s.name.clone()).collect();
        let b_names: Vec<String> = self.buffers.iter().map(|b| b.name.clone()).collect();
        Reflection {
            file: self.file.clone(),
            stage: self.stage,
            early_depth: self.early_depth,
            custom_kind: self.custom_kind,
            push_size: self.push.as_ref().map_or(0, |p| p.layout.size),
            push_fields: self.push.as_ref().map_or_else(Vec::new, |p| {
                p.fields
                    .iter()
                    .map(|f| ReflectedField {
                        name: f.name.clone(),
                        ty: f.ty.display_with(&s_names, &b_names),
                        offset: f.offset,
                    })
                    .collect()
            }),
            inputs: self
                .inputs
                .iter()
                .map(|i| ReflectedIo {
                    name: i.name.clone(),
                    location: i.location,
                    flat: i.flat,
                    ty: i.ty.display_with(&s_names, &b_names),
                })
                .collect(),
            outputs: self
                .outputs
                .iter()
                .map(|o| ReflectedIo {
                    name: o.name.clone(),
                    location: o.location,
                    flat: o.flat,
                    ty: o.ty.display_with(&s_names, &b_names),
                })
                .collect(),
            bindings: self
                .bindings
                .iter()
                .map(|b| ReflectedBinding {
                    name: b.name.clone(),
                    set: b.set,
                    binding: b.binding,
                    ty: b.ty.display_with(&s_names, &b_names),
                })
                .collect(),
            spec_consts: self
                .spec_consts
                .iter()
                .map(|s| ReflectedSpec {
                    name: s.name.clone(),
                    spec_id: s.spec_id,
                    ty: s.ty.display_with(&s_names, &b_names),
                })
                .collect(),
            uses_buffer_addresses: !self.buffers.is_empty(),
        }
    }
}

/// Machine-readable shader reflection summary.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Reflection {
    pub file: String,
    pub stage: StageKind,
    pub early_depth: bool,
    pub custom_kind: Option<CustomShaderKind>,
    pub push_size: u32,
    pub push_fields: Vec<ReflectedField>,
    pub inputs: Vec<ReflectedIo>,
    pub outputs: Vec<ReflectedIo>,
    pub bindings: Vec<ReflectedBinding>,
    pub spec_consts: Vec<ReflectedSpec>,
    pub uses_buffer_addresses: bool,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct ReflectedField {
    pub name: String,
    pub ty: String,
    pub offset: u32,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct ReflectedIo {
    pub name: String,
    pub location: u32,
    pub flat: bool,
    pub ty: String,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct ReflectedBinding {
    pub name: String,
    pub set: u32,
    pub binding: u32,
    pub ty: String,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct ReflectedSpec {
    pub name: String,
    pub spec_id: u32,
    pub ty: String,
}

impl Reflection {
    pub fn to_json(&self) -> Json {
        let mut fields = vec![
            ("file", Json::from(self.file.as_str())),
            ("stage", Json::from(self.stage.as_str())),
            ("early_depth", Json::from(self.early_depth)),
            ("push_size", Json::from(self.push_size)),
            ("uses_buffer_addresses", Json::from(self.uses_buffer_addresses)),
            (
                "push_fields",
                Json::arr(self.push_fields.iter().map(|f| {
                    Json::obj([
                        ("name", Json::from(f.name.as_str())),
                        ("type", Json::from(f.ty.as_str())),
                        ("offset", Json::from(f.offset)),
                    ])
                })),
            ),
            (
                "inputs",
                Json::arr(self.inputs.iter().map(|i| {
                    Json::obj([
                        ("name", Json::from(i.name.as_str())),
                        ("location", Json::from(i.location)),
                        ("flat", Json::from(i.flat)),
                        ("type", Json::from(i.ty.as_str())),
                    ])
                })),
            ),
            (
                "outputs",
                Json::arr(self.outputs.iter().map(|o| {
                    Json::obj([
                        ("name", Json::from(o.name.as_str())),
                        ("location", Json::from(o.location)),
                        ("flat", Json::from(o.flat)),
                        ("type", Json::from(o.ty.as_str())),
                    ])
                })),
            ),
            (
                "bindings",
                Json::arr(self.bindings.iter().map(|b| {
                    Json::obj([
                        ("name", Json::from(b.name.as_str())),
                        ("set", Json::from(b.set)),
                        ("binding", Json::from(b.binding)),
                        ("type", Json::from(b.ty.as_str())),
                    ])
                })),
            ),
            (
                "spec_consts",
                Json::arr(self.spec_consts.iter().map(|s| {
                    Json::obj([
                        ("name", Json::from(s.name.as_str())),
                        ("spec_id", Json::from(s.spec_id)),
                        ("type", Json::from(s.ty.as_str())),
                    ])
                })),
            ),
        ];
        if let Some(ck) = self.custom_kind {
            fields.push(("custom_kind", Json::from(ck.as_str())));
        }
        Json::obj(fields)
    }
}

fn collect_used_inputs_stmts(stmts: &[IrStmt], used: &mut BTreeSet<u32>) {
    for s in stmts {
        match s {
            IrStmt::Store { target, value, .. } => {
                collect_used_inputs_expr(target, used);
                collect_used_inputs_expr(value, used);
            }
            IrStmt::Expr(e) | IrStmt::Return(Some(e)) => collect_used_inputs_expr(e, used),
            IrStmt::If { cond, then_body, else_body } => {
                collect_used_inputs_expr(cond, used);
                collect_used_inputs_stmts(then_body, used);
                collect_used_inputs_stmts(else_body, used);
            }
            IrStmt::Loop { cond, body, step, .. } => {
                if let Some(c) = cond {
                    collect_used_inputs_expr(c, used);
                }
                collect_used_inputs_stmts(body, used);
                collect_used_inputs_stmts(step, used);
            }
            IrStmt::Break | IrStmt::Continue | IrStmt::Discard | IrStmt::Return(None) => {}
        }
    }
}

fn collect_used_inputs_expr(expr: &IrExpr, used: &mut BTreeSet<u32>) {
    match &expr.kind {
        IrExprKind::Input(idx) => {
            used.insert(*idx);
        }
        IrExprKind::SetPosition(e)
        | IrExprKind::Unary { expr: e, .. }
        | IrExprKind::Cast { expr: e, .. }
        | IrExprKind::Swizzle { base: e, .. }
        | IrExprKind::Field { base: e, .. }
        | IrExprKind::BufferField { base: e, .. }
        | IrExprKind::BufferFromUvec2 { expr: e, .. }
        | IrExprKind::PtrToUvec2 { expr: e } => collect_used_inputs_expr(e, used),
        IrExprKind::Binary { lhs, rhs, .. } | IrExprKind::Index { base: lhs, index: rhs, .. } => {
            collect_used_inputs_expr(lhs, used);
            collect_used_inputs_expr(rhs, used);
        }
        IrExprKind::Select { cond, then_val, else_val } => {
            collect_used_inputs_expr(cond, used);
            collect_used_inputs_expr(then_val, used);
            collect_used_inputs_expr(else_val, used);
        }
        IrExprKind::Construct { args, .. }
        | IrExprKind::StructLit { fields: args, .. }
        | IrExprKind::ArrayLit(args)
        | IrExprKind::Builtin { args, .. } => {
            for a in args {
                collect_used_inputs_expr(a, used);
            }
        }
        IrExprKind::Call { args, .. } => {
            for a in args {
                collect_used_inputs_expr(&a.expr, used);
            }
        }
        IrExprKind::Atomic { target, args, .. } => {
            collect_used_inputs_expr(target, used);
            for a in args {
                collect_used_inputs_expr(a, used);
            }
        }
        _ => {}
    }
}

fn remap_inputs_stmts(stmts: &mut [IrStmt], remap: &[u32]) {
    for s in stmts {
        match s {
            IrStmt::Store { target, value, .. } => {
                remap_inputs_expr(target, remap);
                remap_inputs_expr(value, remap);
            }
            IrStmt::Expr(e) | IrStmt::Return(Some(e)) => remap_inputs_expr(e, remap),
            IrStmt::If { cond, then_body, else_body } => {
                remap_inputs_expr(cond, remap);
                remap_inputs_stmts(then_body, remap);
                remap_inputs_stmts(else_body, remap);
            }
            IrStmt::Loop { cond, body, step, .. } => {
                if let Some(c) = cond {
                    remap_inputs_expr(c, remap);
                }
                remap_inputs_stmts(body, remap);
                remap_inputs_stmts(step, remap);
            }
            IrStmt::Break | IrStmt::Continue | IrStmt::Discard | IrStmt::Return(None) => {}
        }
    }
}

fn remap_inputs_expr(expr: &mut IrExpr, remap: &[u32]) {
    match &mut expr.kind {
        IrExprKind::Input(idx) => *idx = remap[*idx as usize],
        IrExprKind::SetPosition(e)
        | IrExprKind::Unary { expr: e, .. }
        | IrExprKind::Cast { expr: e, .. }
        | IrExprKind::Swizzle { base: e, .. }
        | IrExprKind::Field { base: e, .. }
        | IrExprKind::BufferField { base: e, .. }
        | IrExprKind::BufferFromUvec2 { expr: e, .. }
        | IrExprKind::PtrToUvec2 { expr: e } => remap_inputs_expr(e, remap),
        IrExprKind::Binary { lhs, rhs, .. } | IrExprKind::Index { base: lhs, index: rhs, .. } => {
            remap_inputs_expr(lhs, remap);
            remap_inputs_expr(rhs, remap);
        }
        IrExprKind::Select { cond, then_val, else_val } => {
            remap_inputs_expr(cond, remap);
            remap_inputs_expr(then_val, remap);
            remap_inputs_expr(else_val, remap);
        }
        IrExprKind::Construct { args, .. }
        | IrExprKind::StructLit { fields: args, .. }
        | IrExprKind::ArrayLit(args)
        | IrExprKind::Builtin { args, .. } => {
            for a in args {
                remap_inputs_expr(a, remap);
            }
        }
        IrExprKind::Call { args, .. } => {
            for a in args {
                remap_inputs_expr(&mut a.expr, remap);
            }
        }
        IrExprKind::Atomic { target, args, .. } => {
            remap_inputs_expr(target, remap);
            for a in args {
                remap_inputs_expr(a, remap);
            }
        }
        _ => {}
    }
}
