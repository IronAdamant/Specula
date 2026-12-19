//! Decoded and validated WebAssembly module IR types and resource limits.

use crate::error::WasmResult;

/// WebAssembly linear memory page size (64 KiB).
pub const PAGE_SIZE: usize = 65_536;

/// Maximum `.wasm` binary size accepted by the decoder (16 MiB).
pub const MAX_MODULE_BYTES: usize = 16 * 1024 * 1024;
/// Maximum type section entries.
pub const MAX_TYPES: usize = 4096;
/// Maximum total functions (imported + defined).
pub const MAX_FUNCTIONS: usize = 16_384;
/// Maximum locals per function (parameters + declared locals).
pub const MAX_LOCALS: usize = 4096;
/// Maximum total locals (parameters + declared locals) across the entire module.
pub const MAX_MODULE_LOCALS: usize = 1_048_576;
/// Maximum total globals (imported + defined).
pub const MAX_GLOBALS: usize = 4096;
/// Maximum linear memory pages (256 pages = 16 MiB).
pub const MAX_MEMORY_PAGES: u32 = 256;
/// Maximum table elements.
pub const MAX_TABLE_ELEMS: usize = 16_384;
/// Maximum data segments.
pub const MAX_DATA_SEGMENTS: usize = 4096;
/// Maximum total instructions across the entire module.
pub const MAX_INSTRUCTIONS: usize = 1_000_000;

/// Maximum element segments.
pub(crate) const MAX_ELEM_SEGMENTS: usize = 4096;
/// Maximum imports.
pub(crate) const MAX_IMPORTS: usize = 16_384;
/// Maximum exports.
pub(crate) const MAX_EXPORTS: usize = 16_384;
/// Maximum parameters in a function signature.
pub(crate) const MAX_PARAMS: usize = 1000;
/// Maximum results in a function signature.
pub(crate) const MAX_RESULTS: usize = 1000;
/// Maximum targets in a single `br_table`.
pub(crate) const MAX_BR_TABLE_TARGETS: usize = 16_384;
/// Maximum UTF-8 name length in bytes.
pub(crate) const MAX_NAME_BYTES: usize = 65_536;
/// Maximum control-flow nesting depth within one function.
pub(crate) const MAX_CONTROL_DEPTH: usize = 1024;

/// WebAssembly scalar value type.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum ValType {
    I32,
    I64,
    F32,
    F64,
}

/// Runtime WebAssembly value on the operand stack, in locals, or in globals.
#[derive(Clone, Copy, Debug)]
pub enum Val {
    I32(i32),
    I64(i64),
    F32(f32),
    F64(f64),
}

impl Val {
    /// Zero-initialized default value for `ty`.
    pub const fn default_for(ty: ValType) -> Self {
        match ty {
            ValType::I32 => Val::I32(0),
            ValType::I64 => Val::I64(0),
            ValType::F32 => Val::F32(0.0),
            ValType::F64 => Val::F64(0.0),
        }
    }

    /// The WebAssembly type of this runtime value.
    pub const fn val_type(self) -> ValType {
        match self {
            Val::I32(_) => ValType::I32,
            Val::I64(_) => ValType::I64,
            Val::F32(_) => ValType::F32,
            Val::F64(_) => ValType::F64,
        }
    }

    /// Bit-exact equality (treats identical NaN bit patterns as equal and distinguishes `-0.0` from `+0.0`).
    pub fn bit_eq(self, other: Self) -> bool {
        match (self, other) {
            (Val::I32(a), Val::I32(b)) => a == b,
            (Val::I64(a), Val::I64(b)) => a == b,
            (Val::F32(a), Val::F32(b)) => a.to_bits() == b.to_bits(),
            (Val::F64(a), Val::F64(b)) => a.to_bits() == b.to_bits(),
            _ => false,
        }
    }

    pub fn as_i32(self) -> Option<i32> {
        match self {
            Val::I32(v) => Some(v),
            _ => None,
        }
    }

    pub fn as_i64(self) -> Option<i64> {
        match self {
            Val::I64(v) => Some(v),
            _ => None,
        }
    }

    pub fn as_f32(self) -> Option<f32> {
        match self {
            Val::F32(v) => Some(v),
            _ => None,
        }
    }

    pub fn as_f64(self) -> Option<f64> {
        match self {
            Val::F64(v) => Some(v),
            _ => None,
        }
    }
}

/// Function signature (`params -> results`).
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct FuncType {
    pub params: Vec<ValType>,
    pub results: Vec<ValType>,
}

/// Structured block type (`block`, `loop`, `if`).
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum BlockType {
    Empty,
    Val(ValType),
    TypeIndex(u32),
}

/// Resizable limits for linear memories and tables.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Limits {
    pub min: u32,
    pub max: Option<u32>,
}

/// Memory load/store immediate (`align` exponent and static byte `offset`).
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct MemArg {
    pub align: u32,
    pub offset: u32,
}

/// Global variable type and mutability.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct GlobalType {
    pub val_type: ValType,
    pub mutable: bool,
}

/// Function table descriptor (`funcref` only).
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct TableType {
    pub limits: Limits,
}

/// Kind and signature/limits of an import.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum ImportDesc {
    Func(u32),
    Table(TableType),
    Memory(Limits),
    Global(GlobalType),
}

/// Imported item from the host environment.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Import {
    pub module: String,
    pub name: String,
    pub desc: ImportDesc,
}

/// Export target kind.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum ExportKind {
    Func,
    Table,
    Memory,
    Global,
}

/// Exported item exposed by a module.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Export {
    pub name: String,
    pub kind: ExportKind,
    pub index: u32,
}

/// Constant initialization expression allowed for globals, data offsets, and element offsets.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum InitExpr {
    I32Const(i32),
    I64Const(i64),
    F32Const(u32),
    F64Const(u64),
    GlobalGet(u32),
}

/// Defined global variable.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct GlobalDef {
    pub ty: GlobalType,
    pub init: InitExpr,
}

/// Placement mode of a data segment.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum DataMode {
    Active { memory_index: u32, offset: InitExpr },
    Passive,
}

/// Linear memory data segment.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct DataSegment {
    pub mode: DataMode,
    pub bytes: Vec<u8>,
}

/// Placement mode of an element segment.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum ElemMode {
    Active { table_index: u32, offset: InitExpr },
    Passive,
    Declarative,
}

/// Function table element segment.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct ElemSegment {
    pub mode: ElemMode,
    pub funcs: Vec<u32>,
}

/// Boxed payload for `br_table` so [`Instruction`] stays compact.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct BrTableData {
    pub targets: Vec<u32>,
    pub default: u32,
}

/// Decoded and jump-resolved WebAssembly instruction.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum Instruction {
    // Control flow
    Unreachable,
    Nop,
    Block { block_type: BlockType, end_pc: u32 },
    Loop { block_type: BlockType, end_pc: u32 },
    If { block_type: BlockType, else_pc: u32, end_pc: u32 },
    Else { end_pc: u32 },
    End,
    Br(u32),
    BrIf(u32),
    BrTable(Box<BrTableData>),
    Return,
    Call(u32),
    CallIndirect { type_idx: u32, table_idx: u32 },

    // Parametric
    Drop,
    Select(Option<ValType>),

    // Variable access
    LocalGet(u32),
    LocalSet(u32),
    LocalTee(u32),
    GlobalGet(u32),
    GlobalSet(u32),

    // Linear memory loads & stores
    I32Load(MemArg),
    I64Load(MemArg),
    F32Load(MemArg),
    F64Load(MemArg),
    I32Load8S(MemArg),
    I32Load8U(MemArg),
    I32Load16S(MemArg),
    I32Load16U(MemArg),
    I64Load8S(MemArg),
    I64Load8U(MemArg),
    I64Load16S(MemArg),
    I64Load16U(MemArg),
    I64Load32S(MemArg),
    I64Load32U(MemArg),
    I32Store(MemArg),
    I64Store(MemArg),
    F32Store(MemArg),
    F64Store(MemArg),
    I32Store8(MemArg),
    I32Store16(MemArg),
    I64Store8(MemArg),
    I64Store16(MemArg),
    I64Store32(MemArg),
    MemorySize,
    MemoryGrow,

    // Constants (floats stored as raw IEEE-754 bits)
    I32Const(i32),
    I64Const(i64),
    F32Const(u32),
    F64Const(u64),

    // i32 comparisons
    I32Eqz,
    I32Eq,
    I32Ne,
    I32LtS,
    I32LtU,
    I32GtS,
    I32GtU,
    I32LeS,
    I32LeU,
    I32GeS,
    I32GeU,

    // i64 comparisons
    I64Eqz,
    I64Eq,
    I64Ne,
    I64LtS,
    I64LtU,
    I64GtS,
    I64GtU,
    I64LeS,
    I64LeU,
    I64GeS,
    I64GeU,

    // f32 comparisons
    F32Eq,
    F32Ne,
    F32Lt,
    F32Gt,
    F32Le,
    F32Ge,

    // f64 comparisons
    F64Eq,
    F64Ne,
    F64Lt,
    F64Gt,
    F64Le,
    F64Ge,

    // i32 numeric
    I32Clz,
    I32Ctz,
    I32Popcnt,
    I32Add,
    I32Sub,
    I32Mul,
    I32DivS,
    I32DivU,
    I32RemS,
    I32RemU,
    I32And,
    I32Or,
    I32Xor,
    I32Shl,
    I32ShrS,
    I32ShrU,
    I32Rotl,
    I32Rotr,

    // i64 numeric
    I64Clz,
    I64Ctz,
    I64Popcnt,
    I64Add,
    I64Sub,
    I64Mul,
    I64DivS,
    I64DivU,
    I64RemS,
    I64RemU,
    I64And,
    I64Or,
    I64Xor,
    I64Shl,
    I64ShrS,
    I64ShrU,
    I64Rotl,
    I64Rotr,

    // f32 numeric
    F32Abs,
    F32Neg,
    F32Ceil,
    F32Floor,
    F32Trunc,
    F32Nearest,
    F32Sqrt,
    F32Add,
    F32Sub,
    F32Mul,
    F32Div,
    F32Min,
    F32Max,
    F32Copysign,

    // f64 numeric
    F64Abs,
    F64Neg,
    F64Ceil,
    F64Floor,
    F64Trunc,
    F64Nearest,
    F64Sqrt,
    F64Add,
    F64Sub,
    F64Mul,
    F64Div,
    F64Min,
    F64Max,
    F64Copysign,

    // Conversions
    I32WrapI64,
    I32TruncF32S,
    I32TruncF32U,
    I32TruncF64S,
    I32TruncF64U,
    I64ExtendI32S,
    I64ExtendI32U,
    I64TruncF32S,
    I64TruncF32U,
    I64TruncF64S,
    I64TruncF64U,
    F32ConvertI32S,
    F32ConvertI32U,
    F32ConvertI64S,
    F32ConvertI64U,
    F32DemoteF64,
    F64ConvertI32S,
    F64ConvertI32U,
    F64ConvertI64S,
    F64ConvertI64U,
    F64PromoteF32,
    I32ReinterpretF32,
    I64ReinterpretF64,
    F32ReinterpretI32,
    F64ReinterpretI64,

    // Sign-extension (0xC0..0xC4)
    I32Extend8S,
    I32Extend16S,
    I64Extend8S,
    I64Extend16S,
    I64Extend32S,

    // Non-trapping float-to-int (0xFC 0x00..0x07)
    I32TruncSatF32S,
    I32TruncSatF32U,
    I32TruncSatF64S,
    I32TruncSatF64U,
    I64TruncSatF32S,
    I64TruncSatF32U,
    I64TruncSatF64S,
    I64TruncSatF64U,

    // Bulk memory & table ops (0xFC 0x08..0x0E)
    MemoryInit { data_idx: u32 },
    DataDrop { data_idx: u32 },
    MemoryCopy,
    MemoryFill,
    TableInit { elem_idx: u32, table_idx: u32 },
    ElemDrop { elem_idx: u32 },
    TableCopy { dst_table: u32, src_table: u32 },
}

/// Validated, jump-resolved function body.
#[derive(Clone, Debug)]
pub struct CompiledFunc {
    /// Index into [`Module::types`].
    pub type_idx: u32,
    /// Types of non-parameter local variables (parameters come from `types[type_idx].params`).
    pub locals: Vec<ValType>,
    /// Instruction stream ending with the function-closing `Instruction::End`.
    pub instructions: Vec<Instruction>,
}

/// Decoded and validated WebAssembly module ready for instantiation.
#[derive(Clone, Debug)]
pub struct Module {
    pub types: Vec<FuncType>,
    pub imports: Vec<Import>,
    /// Type index for each imported function, in function-index order (`0..imported_func_count`).
    pub imported_func_types: Vec<u32>,
    /// Defined functions (`imported_func_count..total_funcs`).
    pub funcs: Vec<CompiledFunc>,
    pub tables: Vec<TableType>,
    pub memories: Vec<Limits>,
    pub globals: Vec<GlobalDef>,
    pub exports: Vec<Export>,
    pub start: Option<u32>,
    pub elems: Vec<ElemSegment>,
    pub data_count: Option<u32>,
    pub data: Vec<DataSegment>,
    /// Imported tables/memories/globals counts (for index-space resolution).
    pub imported_tables: Vec<TableType>,
    pub imported_memories: Vec<Limits>,
    pub imported_globals: Vec<GlobalType>,
}

impl Module {
    /// Decodes and validates a WebAssembly binary module.
    pub fn from_bytes(bytes: &[u8]) -> WasmResult<Self> {
        let mut module = crate::decode::decode_module(bytes)?;
        crate::validate::validate_module(&mut module)?;
        Ok(module)
    }

    /// Number of imported functions.
    pub fn imported_func_count(&self) -> usize {
        self.imported_func_types.len()
    }

    /// Total number of functions (imported + defined).
    pub fn total_func_count(&self) -> usize {
        self.imported_func_types.len() + self.funcs.len()
    }

    /// Returns the type index of any function in the module's function index space.
    pub fn func_type_idx(&self, func_idx: u32) -> Option<u32> {
        let idx = func_idx as usize;
        if idx < self.imported_func_types.len() {
            Some(self.imported_func_types[idx])
        } else {
            self.funcs.get(idx - self.imported_func_types.len()).map(|f| f.type_idx)
        }
    }

    /// Returns the [`FuncType`] of any function in the module's function index space.
    pub fn func_type(&self, func_idx: u32) -> Option<&FuncType> {
        let tidx = self.func_type_idx(func_idx)? as usize;
        self.types.get(tidx)
    }

    /// Looks up an export by name.
    pub fn find_export(&self, name: &str) -> Option<&Export> {
        self.exports.iter().find(|e| e.name == name)
    }

    /// Returns `(param_count, result_count)` for a [`BlockType`].
    pub fn block_arity(&self, bt: BlockType) -> (usize, usize) {
        match bt {
            BlockType::Empty => (0, 0),
            BlockType::Val(_) => (0, 1),
            BlockType::TypeIndex(idx) => {
                let ft = &self.types[idx as usize];
                (ft.params.len(), ft.results.len())
            }
        }
    }
}
