//! Host bridge connecting `specula-wasm` to the `specula-sdk` WebAssembly module ABI.
//!
//! Enforces a strict import allowlist: a module may ONLY import `specula::host_request` and
//! `specula::host_reply`, and must export `memory`, `specula_wasm_abi_version`,
//! `specula_wasm_alloc`, `specula_wasm_dealloc`, and `specula_wasm_call`.

use crate::error::{Trap, WasmError, WasmResult};
use crate::exec::{ExecConfig, Host, HostImports, Instance, NoHost, DEFAULT_MAX_VALUE_STACK};
use crate::module::{ExportKind, FuncType, ImportDesc, Module, Val, ValType, MAX_MEMORY_PAGES};
use specula_sdk::abi::{status, ABI_VERSION};
use specula_sdk::Value as SdkValue;
use std::sync::Arc;

/// Default maximum reply/request payload accepted from a WASM module (256 KiB).
pub const DEFAULT_MAX_REPLY_BYTES: usize = 256 << 10;
/// Default fuel budget per module call.
pub const DEFAULT_FUEL: u64 = 50_000_000;
/// Default maximum `specula::host_request` calls allowed during one module invocation.
pub const DEFAULT_MAX_REQUESTS: u64 = 10_000;
const ABI_CHECK_FUEL: u64 = 10_000;

/// Answers a WASM module's `specula::host_request` calls during an entry invocation.
pub trait WasmHandler {
    /// Returns `Ok(answer)` or `Err(error_map)`.
    fn request(&mut self, req: &SdkValue) -> Result<SdkValue, SdkValue>;
}

/// Result of a single [`WasmModule::call`].
#[derive(Clone, Debug, PartialEq)]
pub struct WasmCallOutcome {
    /// [`specula_sdk::abi::status`] code (`OK`, `ERROR`, `PANIC`, `BAD_INPUT`, `UNKNOWN_ENTRY`).
    pub status: u32,
    /// Decoded reply value (result or structured error map `{code, message}`).
    pub reply: SdkValue,
    /// Number of `specula::host_request` calls made during this invocation.
    pub requests: u64,
    /// Total WebAssembly fuel consumed during this invocation.
    pub fuel_used: u64,
    /// Runtime VM trap if execution aborted abnormally (`None` on normal return).
    pub trap: Option<Trap>,
}

impl WasmCallOutcome {
    /// True when `status == specula_sdk::abi::status::OK`.
    pub fn ok(&self) -> bool {
        self.status == status::OK
    }
}

/// Resource caps for a [`WasmModule`].
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct WasmConfig {
    pub max_memory_pages: u32,
    pub max_call_depth: usize,
    pub max_reply_bytes: usize,
    pub default_fuel: u64,
    pub max_requests: u64,
}

impl Default for WasmConfig {
    fn default() -> Self {
        Self {
            max_memory_pages: MAX_MEMORY_PAGES,
            max_call_depth: 256,
            max_reply_bytes: DEFAULT_MAX_REPLY_BYTES,
            default_fuel: DEFAULT_FUEL,
            max_requests: DEFAULT_MAX_REQUESTS,
        }
    }
}

/// A validated, sandboxed Specula WebAssembly module ready to execute SDK entry points.
pub struct WasmModule {
    module: Arc<Module>,
    config: WasmConfig,
    instance: Option<Instance>,
    abi_version_fn: u32,
    alloc_fn: u32,
    dealloc_fn: u32,
    call_fn: u32,
    build_hash: u64,
    bytes_len: u64,
}

impl WasmModule {
    /// Loads, validates, and instantiates a `.wasm` module with [`WasmConfig::default()`].
    pub fn from_bytes(bytes: &[u8]) -> WasmResult<Self> {
        Self::load(bytes, WasmConfig::default())
    }

    /// Loads, validates, and instantiates a `.wasm` module under `config`.
    pub fn load(bytes: &[u8], config: WasmConfig) -> WasmResult<Self> {
        let module = Arc::new(Module::from_bytes(bytes)?);
        verify_imports(&module)?;
        let (abi_version_fn, alloc_fn, dealloc_fn, call_fn) = verify_exports(&module)?;

        let instance = instantiate_and_verify_abi(Arc::clone(&module), config, abi_version_fn)?;

        Ok(Self {
            module,
            config,
            instance: Some(instance),
            abi_version_fn,
            alloc_fn,
            dealloc_fn,
            call_fn,
            build_hash: specula_core::hash::hash_bytes(bytes),
            bytes_len: bytes.len() as u64,
        })
    }

    /// Deterministic hash of the `.wasm` binary bytes.
    pub fn build_hash(&self) -> u64 {
        self.build_hash
    }

    /// Size of the loaded `.wasm` binary in bytes.
    pub fn bytes_len(&self) -> u64 {
        self.bytes_len
    }

    /// Configuration active on this module.
    pub fn config(&self) -> WasmConfig {
        self.config
    }

    /// Underlying validated IR module.
    pub fn module(&self) -> &Module {
        &self.module
    }

    /// Discards the live linear memory/globals instance and creates a fresh clean instance.
    pub fn reset(&mut self) -> WasmResult<()> {
        let fresh = instantiate_and_verify_abi(Arc::clone(&self.module), self.config, self.abi_version_fn)?;
        self.instance = Some(fresh);
        Ok(())
    }

    /// Invokes SDK entry `entry` with encoded `input` and routes guest requests to `handler`.
    ///
    /// Never panics on guest bugs: traps (including `unreachable`, `OutOfFuel`, and
    /// `MemoryOutOfBounds`) are captured as structured error outcomes and automatically discard
    /// the poisoned VM instance so subsequent calls start clean.
    pub fn call(
        &mut self,
        entry: u32,
        input: &SdkValue,
        handler: &mut dyn WasmHandler,
        fuel_override: Option<u64>,
    ) -> WasmCallOutcome {
        if self.instance.is_none() {
            match instantiate_and_verify_abi(Arc::clone(&self.module), self.config, self.abi_version_fn) {
                Ok(inst) => self.instance = Some(inst),
                Err(e) => {
                    return WasmCallOutcome {
                        status: status::ERROR,
                        reply: err_value("reinstantiate_failed", &e.to_string()),
                        requests: 0,
                        fuel_used: 0,
                        trap: None,
                    };
                }
            }
        }
        let budget = fuel_override.unwrap_or(self.config.default_fuel);
        let input_bytes = if input.is_null() { Vec::new() } else { input.encode() };
        let mut total_fuel = 0u64;
        let mut bridge = BridgeHost {
            handler,
            alloc_fn: self.alloc_fn,
            max_reply_bytes: self.config.max_reply_bytes,
            max_requests: self.config.max_requests,
            reply: None,
            bad_reply: None,
            requests: 0,
        };

        let inst = self.instance.as_mut().unwrap();
        let (input_ptr, input_len) = if input_bytes.is_empty() {
            (0u32, 0u32)
        } else {
            let Ok(len_u32) = u32::try_from(input_bytes.len()) else {
                return WasmCallOutcome {
                    status: status::BAD_INPUT,
                    reply: err_value("input_too_large", "input exceeds 32-bit wasm address space"),
                    requests: 0,
                    fuel_used: 0,
                    trap: None,
                };
            };
            let alloc_res = inst.call_func_root(self.alloc_fn, &[Val::I32(len_u32 as i32)], budget, &mut NoHost);
            total_fuel = total_fuel.saturating_add(inst.fuel_used());
            match alloc_res {
                Ok(vals) => {
                    let ptr = vals.first().and_then(|v| v.as_i32()).unwrap_or(0) as u32;
                    if ptr == 0 {
                        return WasmCallOutcome {
                            status: status::ERROR,
                            reply: err_value("alloc_failed", "wasm module failed to allocate input buffer"),
                            requests: 0,
                            fuel_used: total_fuel,
                            trap: None,
                        };
                    }
                    if let Err(trap) = inst.write_memory(ptr, &input_bytes) {
                        self.instance = None;
                        return trap_outcome(trap, bridge.requests, total_fuel);
                    }
                    (ptr, len_u32)
                }
                Err(trap) => {
                    self.instance = None;
                    return trap_outcome(trap, bridge.requests, total_fuel);
                }
            }
        };

        let remaining_fuel = budget.saturating_sub(total_fuel);
        let call_res = inst.call_func_root(
            self.call_fn,
            &[Val::I32(entry as i32), Val::I32(input_ptr as i32), Val::I32(input_len as i32)],
            remaining_fuel,
            &mut bridge,
        );
        total_fuel = total_fuel.saturating_add(inst.fuel_used());

        let call_status = match call_res {
            Ok(vals) => vals.first().and_then(|v| v.as_i32()).unwrap_or(status::ERROR as i32) as u32,
            Err(trap) => {
                self.instance = None;
                return trap_outcome(trap, bridge.requests, total_fuel);
            }
        };

        // Release the host-allocated input buffer inside the guest (poison & report trap if it fails).
        if input_len > 0 {
            let free_budget = budget.saturating_sub(total_fuel);
            let dealloc_res = inst.call_func_root(
                self.dealloc_fn,
                &[Val::I32(input_ptr as i32), Val::I32(input_len as i32)],
                free_budget,
                &mut NoHost,
            );
            total_fuel = total_fuel.saturating_add(inst.fuel_used());
            if let Err(trap) = dealloc_res {
                self.instance = None;
                return trap_outcome(trap, bridge.requests, total_fuel);
            }
        }

        if let Some(err_val) = bridge.bad_reply.take() {
            return WasmCallOutcome {
                status: status::ERROR,
                reply: err_val,
                requests: bridge.requests,
                fuel_used: total_fuel,
                trap: None,
            };
        }

        let reply = match bridge.reply.take() {
            Some(bytes) if !bytes.is_empty() => match SdkValue::decode(&bytes) {
                Ok(v) => v,
                Err(e) => {
                    return WasmCallOutcome {
                        status: status::ERROR,
                        reply: err_value("bad_reply", &format!("wasm module reply was not a valid value: {e}")),
                        requests: bridge.requests,
                        fuel_used: total_fuel,
                        trap: None,
                    };
                }
            },
            _ => SdkValue::Null,
        };

        WasmCallOutcome {
            status: call_status,
            reply,
            requests: bridge.requests,
            fuel_used: total_fuel,
            trap: None,
        }
    }
}

struct BridgeHost<'a> {
    handler: &'a mut dyn WasmHandler,
    alloc_fn: u32,
    max_reply_bytes: usize,
    max_requests: u64,
    reply: Option<Vec<u8>>,
    bad_reply: Option<SdkValue>,
    requests: u64,
}

impl Host for BridgeHost<'_> {
    fn call_import(
        &mut self,
        instance: &mut Instance,
        module: &str,
        name: &str,
        args: &[Val],
    ) -> Result<Vec<Val>, Trap> {
        if module != "specula" {
            return Err(Trap::HostError(format!("forbidden import module '{module}'")));
        }
        match name {
            "host_reply" => {
                let ptr = args[0].as_i32().unwrap_or(0) as u32;
                let len = args[1].as_i32().unwrap_or(0) as u32;
                if (len as usize) > self.max_reply_bytes {
                    instance.consume_fuel(64)?;
                    self.bad_reply = Some(err_value(
                        "reply_too_large",
                        &format!("wasm module reply is {len} bytes; maximum is {}", self.max_reply_bytes),
                    ));
                    return Ok(Vec::new());
                }
                let cost = 64u64.saturating_add(u64::from(len).div_ceil(64));
                instance.consume_fuel(cost)?;
                let bytes = instance.read_memory(ptr, len)?.to_vec();
                self.reply = Some(bytes);
                Ok(Vec::new())
            }
            "host_request" => {
                let req_ptr = args[0].as_i32().unwrap_or(0) as u32;
                let req_len = args[1].as_i32().unwrap_or(0) as u32;
                let out_ptr = args[2].as_i32().unwrap_or(0) as u32;
                let out_len = args[3].as_i32().unwrap_or(0) as u32;
                self.requests = self.requests.saturating_add(1);
                if self.requests > self.max_requests {
                    return Err(Trap::HostError("too_many_requests".to_owned()));
                }
                if (req_len as usize) > self.max_reply_bytes {
                    return Err(Trap::HostError("request_too_large".to_owned()));
                }
                let cost = 64u64.saturating_add(u64::from(req_len).div_ceil(64));
                instance.consume_fuel(cost)?;

                // Validate 4-byte output pointer slots before invoking any side-effecting handler.
                let _ = instance.read_memory(out_ptr, 4)?;
                let _ = instance.read_memory(out_len, 4)?;

                let req_bytes = instance.read_memory(req_ptr, req_len)?.to_vec();
                let (ans_status, ans_bytes) = if req_bytes.is_empty() {
                    match self.handler.request(&SdkValue::Null) {
                        Ok(v) => (status::OK, if v.is_null() { Vec::new() } else { v.encode() }),
                        Err(e) => (status::ERROR, e.encode()),
                    }
                } else {
                    match SdkValue::decode(&req_bytes) {
                        Ok(req_val) => match self.handler.request(&req_val) {
                            Ok(v) => (status::OK, if v.is_null() { Vec::new() } else { v.encode() }),
                            Err(e) => (status::ERROR, e.encode()),
                        },
                        Err(e) => (
                            status::BAD_INPUT,
                            err_value("bad_input", &format!("bad request bytes: {e}")).encode(),
                        ),
                    }
                };

                let (guest_ptr, guest_len) = if ans_bytes.is_empty() {
                    (0u32, 0u32)
                } else {
                    let len_u32 = u32::try_from(ans_bytes.len())
                        .map_err(|_| Trap::HostError("host answer exceeds 32-bit wasm address space".to_owned()))?;
                    let alloc_out = instance.call_reentrant(self.alloc_fn, &[Val::I32(len_u32 as i32)], &mut NoHost)?;
                    let ptr = alloc_out.first().and_then(|v| v.as_i32()).unwrap_or(0) as u32;
                    if ptr == 0 {
                        return Err(Trap::HostError("guest allocation failed for host_request answer".to_owned()));
                    }
                    instance.write_memory(ptr, &ans_bytes)?;
                    (ptr, len_u32)
                };

                instance.write_memory(out_ptr, &guest_ptr.to_le_bytes())?;
                instance.write_memory(out_len, &guest_len.to_le_bytes())?;
                Ok(vec![Val::I32(ans_status as i32)])
            }
            other => Err(Trap::HostError(format!("unknown specula import '{other}'"))),
        }
    }
}

fn allowed_imports() -> HostImports {
    HostImports::default()
        .with_func(
            "specula",
            "host_request",
            vec![ValType::I32, ValType::I32, ValType::I32, ValType::I32],
            vec![ValType::I32],
        )
        .with_func("specula", "host_reply", vec![ValType::I32, ValType::I32], vec![])
}

fn instantiate_clean(module: Arc<Module>, config: WasmConfig) -> WasmResult<Instance> {
    let exec_cfg = ExecConfig {
        max_memory_pages: config.max_memory_pages,
        max_call_depth: config.max_call_depth,
        max_value_stack: DEFAULT_MAX_VALUE_STACK,
    };
    let start_fuel = config.default_fuel.min(crate::exec::DEFAULT_START_FUEL);
    Instance::instantiate_with_host(module, exec_cfg, &allowed_imports(), start_fuel, &mut NoHost)
}

fn instantiate_and_verify_abi(
    module: Arc<Module>,
    config: WasmConfig,
    abi_version_fn: u32,
) -> WasmResult<Instance> {
    let mut instance = instantiate_clean(module, config)?;
    let abi_fuel = config.default_fuel.min(ABI_CHECK_FUEL);
    let ver_vals = instance
        .call_func_root(abi_version_fn, &[], abi_fuel, &mut NoHost)
        .map_err(|t| WasmError::new("abi_check_failed", format!("specula_wasm_abi_version trapped: {t}")))?;
    let version = ver_vals.first().and_then(|v| v.as_i32()).unwrap_or(0) as u32;
    if version != ABI_VERSION {
        return Err(WasmError::new(
            "abi_mismatch",
            format!("wasm module reports ABI version {version}, engine expects {ABI_VERSION}"),
        ));
    }
    Ok(instance)
}

fn verify_imports(module: &Module) -> WasmResult<()> {
    let req_ty = FuncType {
        params: vec![ValType::I32, ValType::I32, ValType::I32, ValType::I32],
        results: vec![ValType::I32],
    };
    let reply_ty = FuncType { params: vec![ValType::I32, ValType::I32], results: vec![] };

    for imp in &module.imports {
        let ImportDesc::Func(tidx) = imp.desc else {
            return Err(WasmError::new(
                "forbidden_import",
                format!("non-function import '{}::{}' is not allowed in Specula WASM modules", imp.module, imp.name),
            ));
        };
        if imp.module != "specula" {
            return Err(WasmError::new(
                "forbidden_import",
                format!("import '{}::{}' is not allowed (only specula::host_request and specula::host_reply)", imp.module, imp.name),
            ));
        }
        let actual = &module.types[tidx as usize];
        let expected = match imp.name.as_str() {
            "host_request" => &req_ty,
            "host_reply" => &reply_ty,
            other => {
                return Err(WasmError::new(
                    "forbidden_import",
                    format!("import 'specula::{other}' is not allowed (only host_request and host_reply)"),
                ));
            }
        };
        if actual != expected {
            return Err(WasmError::new(
                "forbidden_import",
                format!("import 'specula::{}' has wrong signature: expected {expected:?}, got {actual:?}", imp.name),
            ));
        }
    }
    Ok(())
}

fn verify_exports(module: &Module) -> WasmResult<(u32, u32, u32, u32)> {
    let has_memory = module
        .find_export("memory")
        .is_some_and(|e| e.kind == ExportKind::Memory);
    if !has_memory {
        return Err(WasmError::new("missing_export", "wasm module must export linear memory 'memory'"));
    }

    let abi_version_fn = expect_export_func(module, "specula_wasm_abi_version", &[], &[ValType::I32])?;
    let alloc_fn = expect_export_func(module, "specula_wasm_alloc", &[ValType::I32], &[ValType::I32])?;
    let dealloc_fn = expect_export_func(module, "specula_wasm_dealloc", &[ValType::I32, ValType::I32], &[])?;
    let call_fn = expect_export_func(
        module,
        "specula_wasm_call",
        &[ValType::I32, ValType::I32, ValType::I32],
        &[ValType::I32],
    )?;

    Ok((abi_version_fn, alloc_fn, dealloc_fn, call_fn))
}

fn expect_export_func(module: &Module, name: &str, params: &[ValType], results: &[ValType]) -> WasmResult<u32> {
    let Some(exp) = module.find_export(name) else {
        return Err(WasmError::new("missing_export", format!("wasm module must export function '{name}'")));
    };
    if exp.kind != ExportKind::Func {
        return Err(WasmError::new("bad_export_type", format!("export '{name}' must be a function")));
    }
    let Some(ft) = module.func_type(exp.index) else {
        return Err(WasmError::new("bad_export_type", format!("export '{name}' function index out of range")));
    };
    if ft.params.as_slice() != params || ft.results.as_slice() != results {
        return Err(WasmError::new(
            "bad_export_type",
            format!("export '{name}' has wrong signature: expected ({params:?}) -> ({results:?}), got ({:?}) -> ({:?})", ft.params, ft.results),
        ));
    }
    Ok(exp.index)
}

fn err_value(code: &str, message: &str) -> SdkValue {
    SdkValue::map().with("code", code).with("message", message)
}

fn trap_outcome(trap: Trap, requests: u64, fuel_used: u64) -> WasmCallOutcome {
    let (st, code, msg) = match &trap {
        Trap::Unreachable => (status::PANIC, "panic", trap.to_string()),
        Trap::OutOfFuel => (status::ERROR, "out_of_fuel", trap.to_string()),
        Trap::HostError(m) => {
            let code = match m.as_str() {
                "request_too_large" => "request_too_large",
                "too_many_requests" => "too_many_requests",
                _ => "host_error",
            };
            (status::ERROR, code, m.clone())
        }
        other => (status::PANIC, other.code(), other.to_string()),
    };
    WasmCallOutcome {
        status: st,
        reply: err_value(code, &msg),
        requests,
        fuel_used,
        trap: Some(trap),
    }
}
