//! Specula module host, the engine's side of `specula-sdk`:
//!
//! - [`loader`]: load a module library (from a versioned copy, so Cargo can rebuild the
//!   original while it runs), check its ABI table, and call it with byte messages; requests the
//!   module makes go to a [`loader::Handler`]. Panics never cross the boundary.
//! - [`build`]: run Cargo for a module, one build at a time, merging duplicate requests from a
//!   swarm ([`build::BuildService`]).
//! - [`diag`]: Cargo's JSON messages as data (diagnostics with spans and suggested fixes).
//! - [`fix`]: apply rustc's machine-applicable suggestions inside a module's folder.
//! - [`digest`]: the digest of a module folder, which a proposal names and an approval pins.
//! - [`paths`]: compile-time paths (`#[path]`, `include_str!`...) must stay in a module's own folder.
//! - [`sdk_source`]: the SDK as a game project is given it, carried by the engine, and what makes
//!   a copy of it the engine's own.
//!
//! The engine (`specula::logic`) owns the world, the modules' state and the tick; this crate
//! knows nothing about either. All of the module host's `unsafe` lives in [`loader`].

#[cfg(feature = "build")]
pub mod build;
#[cfg(feature = "build")]
pub mod diag;
#[cfg(feature = "build")]
pub mod digest;
pub mod disk;
#[cfg(feature = "build")]
pub mod fix;
#[cfg(feature = "build")]
pub mod lint;
#[cfg(feature = "build")]
mod module_graph;
#[cfg(feature = "build")]
pub mod paths;
#[cfg(feature = "build")]
pub mod sdk_source;
#[doc(hidden)]
pub mod fixtures;
pub mod loader;
pub mod sandbox;

#[cfg(feature = "build")]
pub use build::{BuildReport, BuildRequest, BuildService};
pub use loader::{CallOutcome, Handler, LoadError, ModuleCode};
pub use sandbox::{
    InProcessSandbox, OsProcessSandboxHost, SandboxBackend, SandboxError, SandboxHost,
    SandboxLimits, WasmSandboxHost,
};
pub use specula_sdk::{abi, Value};
