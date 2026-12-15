//! Abstract syntax tree for `.spesh` shaders.

use crate::diag::Span;
use std::collections::BTreeSet;

/// Compilation stage of an entry point.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum StageKind {
    Vertex,
    Fragment,
}

impl StageKind {
    pub const fn as_str(self) -> &'static str {
        match self {
            Self::Vertex => "vertex",
            Self::Fragment => "fragment",
        }
    }
}

/// High-level custom project shader kind (expanded into full engine-compatible fragment stage).
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum CustomShaderKind {
    Surface,
    Post,
}

impl CustomShaderKind {
    pub const fn as_str(self) -> &'static str {
        match self {
            Self::Surface => "surface",
            Self::Post => "post",
        }
    }
}

/// Compile-time `#[cfg(...)]` predicate evaluated against the active feature flag set.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum CfgExpr {
    Flag(String),
    Not(Box<CfgExpr>),
    All(Vec<CfgExpr>),
    Any(Vec<CfgExpr>),
}

impl CfgExpr {
    pub fn eval(&self, flags: &BTreeSet<String>) -> bool {
        match self {
            Self::Flag(name) => flags.contains(name),
            Self::Not(inner) => !inner.eval(flags),
            Self::All(list) => list.iter().all(|c| c.eval(flags)),
            Self::Any(list) => list.iter().any(|c| c.eval(flags)),
        }
    }
}

/// Loop unrolling control hint (`#[unroll]` / `#[dont_unroll]`).
#[derive(Clone, Copy, Debug, PartialEq, Eq, Default)]
pub enum LoopControl {
    #[default]
    None,
    Unroll,
    DontUnroll,
}

/// Parsed `#[...]` attribute.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Attr {
    pub kind: AttrKind,
    pub span: Span,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub enum AttrKind {
    Cfg(CfgExpr),
    Stage { kind: StageKind, early_depth: bool },
    Shader(CustomShaderKind),
    Buffer { readonly: bool, align: u32 },
    Push,
    Spec(u32),
    Binding { set: u32, binding: u32 },
    In(u32),
    Out(u32),
    Flat,
    Unroll,
    DontUnroll,
}

/// Parsed source module (one `.spesh` file).
#[derive(Clone, Debug)]
pub struct Module {
    pub file: String,
    pub items: Vec<Item>,
}

/// Top-level item with optional `#[cfg(...)]` guards.
#[derive(Clone, Debug)]
pub struct Item {
    pub cfgs: Vec<CfgExpr>,
    pub kind: ItemKind,
    pub span: Span,
}

#[derive(Clone, Debug)]
pub enum ItemKind {
    Feature(String),
    Use(UseDecl),
    Struct(StructDef),
    Buffer(BufferDef),
    Push(PushDef),
    Binding(BindingDef),
    Io(IoVar),
    Const(ConstDef),
    Fn(FnDef),
}

#[derive(Clone, Debug)]
pub struct UseDecl {
    pub module: String,
    pub items: UseItems,
}

#[derive(Clone, Debug)]
pub enum UseItems {
    All,
    Named(Vec<String>),
}

#[derive(Clone, Debug)]
pub struct FieldDef {
    pub cfgs: Vec<CfgExpr>,
    pub name: String,
    pub ty: TypeExpr,
    pub span: Span,
}

#[derive(Clone, Debug)]
pub struct StructDef {
    pub name: String,
    pub fields: Vec<FieldDef>,
    pub span: Span,
}

#[derive(Clone, Debug)]
pub struct BufferDef {
    pub name: String,
    pub readonly: bool,
    pub align: u32,
    pub fields: Vec<FieldDef>,
    pub span: Span,
}

#[derive(Clone, Debug)]
pub struct PushDef {
    pub name: String,
    pub fields: Vec<FieldDef>,
    pub span: Span,
}

#[derive(Clone, Debug)]
pub struct BindingDef {
    pub name: String,
    pub set: u32,
    pub binding: u32,
    pub ty: TypeExpr,
    pub span: Span,
}

#[derive(Clone, Debug)]
pub struct IoVar {
    pub name: String,
    pub is_input: bool,
    pub location: u32,
    pub flat: bool,
    pub ty: TypeExpr,
    pub span: Span,
}

#[derive(Clone, Debug)]
pub struct ConstDef {
    pub name: String,
    pub spec_id: Option<u32>,
    pub ty: TypeExpr,
    pub value: Expr,
    pub span: Span,
}

#[derive(Clone, Debug)]
pub struct Param {
    pub cfgs: Vec<CfgExpr>,
    pub name: String,
    pub is_mut: bool,
    pub ty: TypeExpr,
    pub span: Span,
}

#[derive(Clone, Debug)]
pub struct FnDef {
    pub name: String,
    pub stage: Option<(StageKind, bool)>,
    pub custom: Option<CustomShaderKind>,
    pub params: Vec<Param>,
    pub ret: Option<TypeExpr>,
    pub body: Block,
    pub span: Span,
}

#[derive(Clone, Debug)]
pub struct TypeExpr {
    pub kind: TypeExprKind,
    pub span: Span,
}

#[derive(Clone, Debug)]
pub enum TypeExprKind {
    Named(String),
    Array { elem: Box<TypeExpr>, len: Option<Box<Expr>> },
}

#[derive(Clone, Debug)]
pub struct Block {
    pub stmts: Vec<Stmt>,
    pub tail: Option<Box<Expr>>,
    pub span: Span,
}

#[derive(Clone, Debug)]
pub struct Stmt {
    pub cfgs: Vec<CfgExpr>,
    pub kind: StmtKind,
    pub span: Span,
}

#[derive(Clone, Debug)]
pub enum StmtKind {
    Let { name: String, is_mut: bool, ty: Option<TypeExpr>, init: Option<Expr> },
    Const { name: String, ty: TypeExpr, value: Expr },
    Assign { op: AssignOp, target: Expr, value: Expr },
    Expr(Expr),
    Block(Block),
    If { cond: Expr, then_br: Block, else_br: Option<ElseBranch> },
    For { var: String, start: Expr, end: Expr, inclusive: bool, control: LoopControl, body: Block },
    While { cond: Expr, control: LoopControl, body: Block },
    Loop { control: LoopControl, body: Block },
    Break,
    Continue,
    Discard,
    Return(Option<Expr>),
}

#[derive(Clone, Debug)]
pub enum ElseBranch {
    Block(Block),
    If(Box<Stmt>),
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum AssignOp {
    Assign,
    Add,
    Sub,
    Mul,
    Div,
    Rem,
    BitAnd,
    BitOr,
    BitXor,
    Shl,
    Shr,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum BinOp {
    Add,
    Sub,
    Mul,
    Div,
    Rem,
    BitAnd,
    BitOr,
    BitXor,
    Shl,
    Shr,
    Eq,
    Ne,
    Lt,
    Le,
    Gt,
    Ge,
    And,
    Or,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum UnOp {
    Neg,
    Not,
    BitNot,
}

#[derive(Clone, Debug)]
pub struct Expr {
    pub kind: ExprKind,
    pub span: Span,
}

#[derive(Clone, Debug)]
pub enum ExprKind {
    Bool(bool),
    Int(i64),
    Uint(u64),
    Float(f32),
    Ident(String),
    Path { base: String, member: String },
    Unary { op: UnOp, expr: Box<Expr> },
    Binary { op: BinOp, lhs: Box<Expr>, rhs: Box<Expr> },
    Cast { expr: Box<Expr>, ty: TypeExpr },
    Call { callee: Box<Expr>, args: Vec<CallArg> },
    Field { base: Box<Expr>, name: String },
    Index { base: Box<Expr>, index: Box<Expr> },
    StructLit { name: String, fields: Vec<(String, Expr)> },
    ArrayLit(Vec<Expr>),
    ArrayRepeat { elem: Box<Expr>, len: Box<Expr> },
    IfExpr { cond: Box<Expr>, then_br: Block, else_br: Block },
}

#[derive(Clone, Debug)]
pub struct CallArg {
    pub is_mut: bool,
    pub expr: Expr,
    pub span: Span,
}
