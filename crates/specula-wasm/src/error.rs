//! Structured error and trap types for `specula-wasm`.

use std::fmt;

/// Convenience result alias for decode, validation, and instantiation errors.
pub type WasmResult<T> = Result<T, WasmError>;

/// Machine-readable WebAssembly decode, validation, or load error.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct WasmError {
    /// Machine-readable error code (`bad_magic`, `bad_version`, `truncated`, `invalid_leb128`,
    /// `bad_utf8`, `bad_section_order`, `limit_exceeded`, `type_mismatch`, `invalid_module`,
    /// `forbidden_import`, `missing_export`, `bad_export_type`, `abi_mismatch`, ...).
    pub code: &'static str,
    /// Byte offset in the `.wasm` binary where the failure was detected, if applicable.
    pub offset: Option<usize>,
    /// Human-readable diagnostic describing what failed and why.
    pub message: String,
}

impl WasmError {
    /// Creates an error without a byte offset.
    pub fn new(code: &'static str, message: impl Into<String>) -> Self {
        Self { code, offset: None, message: message.into() }
    }

    /// Creates an error tied to a specific byte offset in the binary.
    pub fn at(code: &'static str, offset: usize, message: impl Into<String>) -> Self {
        Self { code, offset: Some(offset), message: message.into() }
    }
}

impl fmt::Display for WasmError {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self.offset {
            Some(off) => write!(f, "{} at offset {off}: {}", self.code, self.message),
            None => write!(f, "{}: {}", self.code, self.message),
        }
    }
}

impl std::error::Error for WasmError {}

/// Runtime trap raised by WebAssembly execution.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum Trap {
    /// Executed `unreachable` (including Rust `panic!` on `wasm32`).
    Unreachable,
    /// Execution fuel reached zero.
    OutOfFuel,
    /// Call stack exceeded `max_call_depth`.
    CallStackOverflow,
    /// Operand value stack exceeded `max_value_stack`.
    ValueStackOverflow,
    /// Linear memory access exceeded allocated bounds or wrapped 32-bit addresses.
    MemoryOutOfBounds,
    /// Integer division or remainder by zero.
    IntegerDivideByZero,
    /// Signed integer division overflow (`MIN / -1`) or float-to-int range overflow.
    IntegerOverflow,
    /// Attempted trapping float-to-int conversion on NaN.
    InvalidConversionToInteger,
    /// Indirect call table index was out of range.
    UndefinedElement,
    /// Indirect call targeted an uninitialized (`null`) table slot.
    UninitializedElement,
    /// Indirect call target function signature did not match the expected type.
    IndirectCallTypeMismatch,
    /// Host import rejected the call or encountered a host-side error.
    HostError(String),
}

impl Trap {
    /// Stable machine-readable code for structured error reporting.
    pub fn code(&self) -> &'static str {
        match self {
            Trap::Unreachable => "unreachable",
            Trap::OutOfFuel => "out_of_fuel",
            Trap::CallStackOverflow => "call_stack_overflow",
            Trap::ValueStackOverflow => "value_stack_overflow",
            Trap::MemoryOutOfBounds => "memory_out_of_bounds",
            Trap::IntegerDivideByZero => "integer_divide_by_zero",
            Trap::IntegerOverflow => "integer_overflow",
            Trap::InvalidConversionToInteger => "invalid_conversion_to_integer",
            Trap::UndefinedElement => "undefined_element",
            Trap::UninitializedElement => "uninitialized_element",
            Trap::IndirectCallTypeMismatch => "indirect_call_type_mismatch",
            Trap::HostError(_) => "host_error",
        }
    }
}

impl fmt::Display for Trap {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            Trap::Unreachable => write!(f, "wasm trap: unreachable"),
            Trap::OutOfFuel => write!(f, "wasm trap: out of fuel"),
            Trap::CallStackOverflow => write!(f, "wasm trap: call stack overflow"),
            Trap::ValueStackOverflow => write!(f, "wasm trap: value stack overflow"),
            Trap::MemoryOutOfBounds => write!(f, "wasm trap: memory out of bounds"),
            Trap::IntegerDivideByZero => write!(f, "wasm trap: integer divide by zero"),
            Trap::IntegerOverflow => write!(f, "wasm trap: integer overflow"),
            Trap::InvalidConversionToInteger => write!(f, "wasm trap: invalid conversion to integer"),
            Trap::UndefinedElement => write!(f, "wasm trap: undefined element"),
            Trap::UninitializedElement => write!(f, "wasm trap: uninitialized element"),
            Trap::IndirectCallTypeMismatch => write!(f, "wasm trap: indirect call type mismatch"),
            Trap::HostError(msg) => write!(f, "wasm trap: host error: {msg}"),
        }
    }
}

impl std::error::Error for Trap {}
