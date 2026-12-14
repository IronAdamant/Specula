//! Zero-dependency, `#![forbid(unsafe_code)]`, deterministic WebAssembly interpreter for Specula.
//!
//! Executes sandboxed game modules compiled to `wasm32-unknown-unknown` with:
//! - Full WebAssembly 1.0 Core MVP + sign-extension (`0xC0..0xC4`) + non-trapping float-to-int
//!   (`0xFC 0x00..0x07`) + bulk memory (`0xFC 0x08..0x0E`, DataCount section 12, passive data
//!   segments) + multi-value blocks/functions;
//! - Strict load-time binary decoding with pre-allocation resource caps and full WebAssembly
//!   type and control-flow validation;
//! - Bit-exact cross-platform IEEE-754 floating point (canonical quiet NaNs on every float op,
//!   pure integer-bit `floor`/`ceil`/`trunc`/`nearest`/`sqrt`);
//! - Strict fuel metering, call-depth cap, value-stack cap, checked 64-bit memory bounds, and
//!   an import allowlist restricted to `specula::host_request` and `specula::host_reply`.

#![forbid(unsafe_code)]

pub mod bridge;
mod decode;
mod decode_ops;
pub mod error;
pub mod exec;
mod exec_ops;
pub mod float;
pub mod module;
mod validate;

#[cfg(test)]
mod test_builder;
#[cfg(test)]
mod tests;

pub use bridge::{WasmCallOutcome, WasmConfig, WasmHandler, WasmModule};
pub use error::{Trap, WasmError, WasmResult};
pub use exec::{ExecConfig, Host, HostImports, Instance, NoHost};
pub use module::{
    BlockType, CompiledFunc, DataMode, DataSegment, ElemMode, ElemSegment, Export, ExportKind,
    FuncType, GlobalDef, GlobalType, Import, ImportDesc, InitExpr, Instruction, Limits, MemArg,
    Module, TableType, Val, ValType, PAGE_SIZE,
};
