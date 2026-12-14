//! Deterministic WebAssembly stack-machine interpreter with fuel metering and sandboxing.

use crate::error::{Trap, WasmError, WasmResult};
use crate::exec_ops::{exec_bulk_op, exec_memory_op, exec_numeric_op};
use crate::module::{
    DataMode, ElemMode, ExportKind, FuncType, ImportDesc, InitExpr, Instruction, Limits, Module,
    Val, ValType, MAX_MEMORY_PAGES, MAX_TABLE_ELEMS, PAGE_SIZE,
};
use std::sync::Arc;

/// Default maximum linear memory pages (256 pages = 16 MiB).
pub const DEFAULT_MAX_MEMORY_PAGES: u32 = MAX_MEMORY_PAGES;
/// Default maximum nested WebAssembly call depth.
pub const DEFAULT_MAX_CALL_DEPTH: usize = 256;
/// Default maximum operand value stack entries.
pub const DEFAULT_MAX_VALUE_STACK: usize = 16_384;
/// Default fuel budget used when running a module's `start` function during instantiation.
pub const DEFAULT_START_FUEL: u64 = 1_000_000;

/// Runtime resource caps for a WebAssembly [`Instance`].
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct ExecConfig {
    pub max_memory_pages: u32,
    pub max_call_depth: usize,
    pub max_value_stack: usize,
}

impl Default for ExecConfig {
    fn default() -> Self {
        Self {
            max_memory_pages: DEFAULT_MAX_MEMORY_PAGES,
            max_call_depth: DEFAULT_MAX_CALL_DEPTH,
            max_value_stack: DEFAULT_MAX_VALUE_STACK,
        }
    }
}

/// Host-supplied import declarations validated during [`Instance::instantiate`].
#[derive(Clone, Debug, Default)]
pub struct HostImports {
    /// Allowed imported function signatures `(module, name, type)`.
    pub funcs: Vec<(String, String, FuncType)>,
    /// Imported global initial values `(module, name, value)`.
    pub globals: Vec<(String, String, Val)>,
}

impl HostImports {
    /// Registers an allowed host function import.
    pub fn with_func(
        mut self,
        module: impl Into<String>,
        name: impl Into<String>,
        params: Vec<ValType>,
        results: Vec<ValType>,
    ) -> Self {
        self.funcs.push((module.into(), name.into(), FuncType { params, results }));
        self
    }

    /// Registers an imported global value.
    pub fn with_global(mut self, module: impl Into<String>, name: impl Into<String>, value: Val) -> Self {
        self.globals.push((module.into(), name.into(), value));
        self
    }
}

/// Host callback interface invoked when a WebAssembly module calls an imported function.
pub trait Host {
    /// Handles an imported function call. The implementation may read/write `instance` memory
    /// and perform re-entrant calls via [`Instance::call_reentrant`].
    fn call_import(
        &mut self,
        instance: &mut Instance,
        module: &str,
        name: &str,
        args: &[Val],
    ) -> Result<Vec<Val>, Trap>;
}

/// Host implementation for modules with no function imports.
pub struct NoHost;

impl Host for NoHost {
    fn call_import(
        &mut self,
        _instance: &mut Instance,
        module: &str,
        name: &str,
        _args: &[Val],
    ) -> Result<Vec<Val>, Trap> {
        Err(Trap::HostError(format!("unexpected host import call {module}::{name}")))
    }
}

#[derive(Clone, Copy, Debug)]
struct Label {
    branch_pc: usize,
    stack_height: usize,
    arity: usize,
    is_loop: bool,
}

#[derive(Clone, Copy, Debug)]
struct CallFrame {
    def_idx: usize,
    pc: usize,
    locals_base: usize,
    label_base: usize,
}

/// Instantiated WebAssembly module with linear memory, globals, table, and execution stacks.
pub struct Instance {
    pub(crate) module: Arc<Module>,
    pub(crate) config: ExecConfig,
    imported_func_names: Vec<(String, String)>,
    pub(crate) memory: Vec<u8>,
    pub(crate) memory_limits: Option<Limits>,
    pub(crate) table: Vec<Option<u32>>,
    pub(crate) globals: Vec<Val>,
    pub(crate) data_segments: Vec<Vec<u8>>,
    pub(crate) elem_segments: Vec<Vec<u32>>,
    pub(crate) value_stack: Vec<Val>,
    locals: Vec<Val>,
    labels: Vec<Label>,
    call_stack: Vec<CallFrame>,
    fuel: u64,
    fuel_used: u64,
}

impl Instance {
    /// Instantiates `module` with `config` and `host_imports` (runs `start` with [`NoHost`] if present).
    pub fn instantiate(module: Arc<Module>, config: ExecConfig, host_imports: &HostImports) -> WasmResult<Self> {
        Self::instantiate_with_host(module, config, host_imports, DEFAULT_START_FUEL, &mut NoHost)
    }

    /// Instantiates `module` and executes its `start` function (if any) using `host` and `start_fuel`.
    pub fn instantiate_with_host(
        module: Arc<Module>,
        config: ExecConfig,
        host_imports: &HostImports,
        start_fuel: u64,
        host: &mut dyn Host,
    ) -> WasmResult<Self> {
        let mut imported_func_names = Vec::with_capacity(module.imported_func_types.len());
        let mut imported_global_vals = Vec::with_capacity(module.imported_globals.len());

        for imp in &module.imports {
            match imp.desc {
                ImportDesc::Func(tidx) => {
                    let expected = &module.types[tidx as usize];
                    let found = host_imports
                        .funcs
                        .iter()
                        .find(|(m, n, _)| m == &imp.module && n == &imp.name);
                    let Some((_, _, provided)) = found else {
                        return Err(WasmError::new(
                            "missing_import",
                            format!("missing required host function import '{}::{}'", imp.module, imp.name),
                        ));
                    };
                    if provided != expected {
                        return Err(WasmError::new(
                            "import_type_mismatch",
                            format!(
                                "host import '{}::{}' signature mismatch: module expects {expected:?}, host provides {provided:?}",
                                imp.module, imp.name
                            ),
                        ));
                    }
                    imported_func_names.push((imp.module.clone(), imp.name.clone()));
                }
                ImportDesc::Global(gt) => {
                    let found = host_imports
                        .globals
                        .iter()
                        .find(|(m, n, _)| m == &imp.module && n == &imp.name);
                    let Some((_, _, val)) = found else {
                        return Err(WasmError::new(
                            "missing_import",
                            format!("missing required global import '{}::{}'", imp.module, imp.name),
                        ));
                    };
                    if val.val_type() != gt.val_type {
                        return Err(WasmError::new(
                            "import_type_mismatch",
                            format!("global import '{}::{}' type mismatch", imp.module, imp.name),
                        ));
                    }
                    imported_global_vals.push(*val);
                }
                ImportDesc::Memory(_) | ImportDesc::Table(_) => {
                    return Err(WasmError::new(
                        "unsupported_import",
                        format!("importing memory or table ('{}::{}') is not supported", imp.module, imp.name),
                    ));
                }
            }
        }

        // Initialize globals (imported + defined).
        let mut globals = imported_global_vals;
        for gdef in &module.globals {
            let val = eval_init_expr(gdef.init, &globals)?;
            globals.push(val);
        }

        // Allocate linear memory (if any).
        let (memory, memory_limits) = if let Some(&lim) = module.memories.first() {
            let cap = config.max_memory_pages.min(MAX_MEMORY_PAGES);
            if lim.min > cap {
                return Err(WasmError::new(
                    "limit_exceeded",
                    format!("memory initial {} pages exceeds instance cap {cap}", lim.min),
                ));
            }
            let byte_len = (lim.min as usize)
                .checked_mul(PAGE_SIZE)
                .ok_or_else(|| WasmError::new("limit_exceeded", "memory byte size overflow"))?;
            (vec![0u8; byte_len], Some(lim))
        } else {
            (Vec::new(), None)
        };

        // Allocate function table (if any).
        let mut table = if let Some(tt) = module.tables.first() {
            if tt.limits.min as usize > MAX_TABLE_ELEMS {
                return Err(WasmError::new(
                    "limit_exceeded",
                    format!("table size {} exceeds cap {MAX_TABLE_ELEMS}", tt.limits.min),
                ));
            }
            vec![None; tt.limits.min as usize]
        } else {
            Vec::new()
        };

        // Initialize active element segments; keep passive ones for table.init;
        // declarative segments start already dropped (empty) per WebAssembly Bulk Memory spec.
        let mut elem_segments = Vec::with_capacity(module.elems.len());
        for seg in &module.elems {
            match seg.mode {
                ElemMode::Active { table_index: _, offset } => {
                    let off = eval_init_i32(offset, &globals)? as u32 as u64;
                    let end = off
                        .checked_add(seg.funcs.len() as u64)
                        .ok_or_else(|| WasmError::new("elem_out_of_bounds", "element offset overflow"))?;
                    if end > table.len() as u64 {
                        return Err(WasmError::new(
                            "elem_out_of_bounds",
                            format!("element segment [{off}..{end}) exceeds table size {}", table.len()),
                        ));
                    }
                    for (i, &fidx) in seg.funcs.iter().enumerate() {
                        table[off as usize + i] = Some(fidx);
                    }
                    elem_segments.push(Vec::new());
                }
                ElemMode::Passive => elem_segments.push(seg.funcs.clone()),
                ElemMode::Declarative => elem_segments.push(Vec::new()),
            }
        }

        // Initialize active data segments; keep passive ones for memory.init.
        let mut memory = memory;
        let mut data_segments = Vec::with_capacity(module.data.len());
        for seg in &module.data {
            match seg.mode {
                DataMode::Active { memory_index: _, offset } => {
                    let off = eval_init_i32(offset, &globals)? as u32 as u64;
                    let end = off
                        .checked_add(seg.bytes.len() as u64)
                        .ok_or_else(|| WasmError::new("data_out_of_bounds", "data offset overflow"))?;
                    if end > memory.len() as u64 {
                        return Err(WasmError::new(
                            "data_out_of_bounds",
                            format!("data segment [{off}..{end}) exceeds memory size {}", memory.len()),
                        ));
                    }
                    memory[off as usize..end as usize].copy_from_slice(&seg.bytes);
                    // Active segments are dropped after instantiation per Bulk Memory spec.
                    data_segments.push(Vec::new());
                }
                DataMode::Passive => data_segments.push(seg.bytes.clone()),
            }
        }

        let mut instance = Self {
            module,
            config,
            imported_func_names,
            memory,
            memory_limits,
            table,
            globals,
            data_segments,
            elem_segments,
            value_stack: Vec::new(),
            locals: Vec::new(),
            labels: Vec::new(),
            call_stack: Vec::new(),
            fuel: 0,
            fuel_used: 0,
        };

        if let Some(start_idx) = instance.module.start {
            instance
                .call_func_root(start_idx, &[], start_fuel, host)
                .map_err(|t| WasmError::new("start_trapped", format!("start function trapped: {t}")))?;
        }

        Ok(instance)
    }

    /// Fuel consumed during the most recent root call (including any re-entrant host calls).
    pub fn fuel_used(&self) -> u64 {
        self.fuel_used
    }

    /// Remaining fuel in the active call.
    pub fn fuel_remaining(&self) -> u64 {
        self.fuel
    }

    /// Read-only view of linear memory bytes.
    pub fn memory(&self) -> &[u8] {
        &self.memory
    }

    /// Current linear memory size in 64 KiB pages.
    pub fn memory_pages(&self) -> u32 {
        (self.memory.len() / PAGE_SIZE) as u32
    }

    /// Reads `len` bytes at `ptr` in linear memory with checked 64-bit bounds.
    pub fn read_memory(&self, ptr: u32, len: u32) -> Result<&[u8], Trap> {
        let start = u64::from(ptr);
        let end = start.checked_add(u64::from(len)).ok_or(Trap::MemoryOutOfBounds)?;
        if end > self.memory.len() as u64 {
            return Err(Trap::MemoryOutOfBounds);
        }
        Ok(&self.memory[start as usize..end as usize])
    }

    /// Writes `data` at `ptr` in linear memory with checked 64-bit bounds.
    pub fn write_memory(&mut self, ptr: u32, data: &[u8]) -> Result<(), Trap> {
        let start = u64::from(ptr);
        let end = start.checked_add(data.len() as u64).ok_or(Trap::MemoryOutOfBounds)?;
        if end > self.memory.len() as u64 {
            return Err(Trap::MemoryOutOfBounds);
        }
        self.memory[start as usize..end as usize].copy_from_slice(data);
        Ok(())
    }

    /// Looks up an exported function index by name.
    pub fn export_func_index(&self, name: &str) -> Option<u32> {
        self.module
            .find_export(name)
            .filter(|e| e.kind == ExportKind::Func)
            .map(|e| e.index)
    }

    /// Invokes an exported function by name with a fresh execution stack and `fuel` budget.
    pub fn call_export(
        &mut self,
        name: &str,
        args: &[Val],
        fuel: u64,
        host: &mut dyn Host,
    ) -> Result<Vec<Val>, Trap> {
        let Some(fidx) = self.export_func_index(name) else {
            return Err(Trap::HostError(format!("export function '{name}' not found")));
        };
        self.call_func_root(fidx, args, fuel, host)
    }

    /// Invokes function `func_idx` as a top-level call (resets stacks and fuel counters).
    pub fn call_func_root(
        &mut self,
        func_idx: u32,
        args: &[Val],
        fuel: u64,
        host: &mut dyn Host,
    ) -> Result<Vec<Val>, Trap> {
        self.value_stack.clear();
        self.locals.clear();
        self.labels.clear();
        self.call_stack.clear();
        self.fuel = fuel;
        self.fuel_used = 0;
        self.call_reentrant(func_idx, args, host)
    }

    /// Invokes `func_idx` using the current call stack and remaining fuel (safe to call from [`Host::call_import`]).
    pub fn call_reentrant(
        &mut self,
        func_idx: u32,
        args: &[Val],
        host: &mut dyn Host,
    ) -> Result<Vec<Val>, Trap> {
        let module = Arc::clone(&self.module);
        let ft = module
            .func_type(func_idx)
            .ok_or_else(|| Trap::HostError(format!("function index {func_idx} out of range")))?;
        if args.len() != ft.params.len()
            || args.iter().zip(&ft.params).any(|(v, &t)| v.val_type() != t)
        {
            return Err(Trap::HostError(format!(
                "call argument type mismatch for function {func_idx}"
            )));
        }

        let target_depth = self.call_stack.len();
        for &arg in args {
            self.push_val(arg)?;
        }
        self.dispatch_call(&module, func_idx, host)?;
        if self.call_stack.len() > target_depth {
            self.run_until(&module, target_depth, host)?;
        }

        let res_count = ft.results.len();
        let split_at = self.value_stack.len().saturating_sub(res_count);
        Ok(self.value_stack.split_off(split_at))
    }

    /// Charges `cost` units of execution fuel, trapping [`Trap::OutOfFuel`] when insufficient.
    #[inline]
    pub fn consume_fuel(&mut self, cost: u64) -> Result<(), Trap> {
        if self.fuel < cost {
            self.fuel_used = self.fuel_used.saturating_add(self.fuel);
            self.fuel = 0;
            return Err(Trap::OutOfFuel);
        }
        self.fuel -= cost;
        self.fuel_used = self.fuel_used.saturating_add(cost);
        Ok(())
    }

    #[inline]
    pub(crate) fn push_val(&mut self, v: Val) -> Result<(), Trap> {
        if self.value_stack.len() >= self.config.max_value_stack {
            return Err(Trap::ValueStackOverflow);
        }
        self.value_stack.push(v);
        Ok(())
    }

    #[inline]
    pub(crate) fn pop_val(&mut self) -> Result<Val, Trap> {
        self.value_stack
            .pop()
            .ok_or_else(|| Trap::HostError("internal error: operand stack underflow".to_owned()))
    }

    #[inline]
    pub(crate) fn pop_i32(&mut self) -> Result<i32, Trap> {
        match self.pop_val()? {
            Val::I32(v) => Ok(v),
            _ => Err(Trap::HostError("internal error: expected i32".to_owned())),
        }
    }

    #[inline]
    pub(crate) fn pop_i64(&mut self) -> Result<i64, Trap> {
        match self.pop_val()? {
            Val::I64(v) => Ok(v),
            _ => Err(Trap::HostError("internal error: expected i64".to_owned())),
        }
    }

    #[inline]
    pub(crate) fn pop_f32(&mut self) -> Result<f32, Trap> {
        match self.pop_val()? {
            Val::F32(v) => Ok(v),
            _ => Err(Trap::HostError("internal error: expected f32".to_owned())),
        }
    }

    #[inline]
    pub(crate) fn pop_f64(&mut self) -> Result<f64, Trap> {
        match self.pop_val()? {
            Val::F64(v) => Ok(v),
            _ => Err(Trap::HostError("internal error: expected f64".to_owned())),
        }
    }

    fn dispatch_call(&mut self, module: &Module, func_idx: u32, host: &mut dyn Host) -> Result<(), Trap> {
        let imported_count = module.imported_func_types.len();
        let idx = func_idx as usize;
        if idx < imported_count {
            let tidx = module.imported_func_types[idx] as usize;
            let ft = &module.types[tidx];
            let arg_start = self.value_stack.len() - ft.params.len();
            let args = self.value_stack.split_off(arg_start);
            let (mod_name, field_name) = self.imported_func_names[idx].clone();
            let results = host.call_import(self, &mod_name, &field_name, &args)?;
            if results.len() != ft.results.len()
                || results.iter().zip(&ft.results).any(|(v, &t)| v.val_type() != t)
            {
                return Err(Trap::HostError(format!(
                    "host import '{mod_name}::{field_name}' returned wrong result types"
                )));
            }
            for r in results {
                self.push_val(r)?;
            }
            return Ok(());
        }

        if self.call_stack.len() >= self.config.max_call_depth {
            return Err(Trap::CallStackOverflow);
        }
        let def_idx = idx - imported_count;
        let func = &module.funcs[def_idx];
        let ft = &module.types[func.type_idx as usize];
        self.consume_fuel((ft.params.len() + func.locals.len()).div_ceil(16) as u64)?;
        let locals_base = self.locals.len();
        let arg_start = self.value_stack.len() - ft.params.len();
        self.locals.extend_from_slice(&self.value_stack[arg_start..]);
        self.value_stack.truncate(arg_start);
        for &lty in &func.locals {
            self.locals.push(Val::default_for(lty));
        }

        let label_base = self.labels.len();
        self.labels.push(Label {
            branch_pc: func.instructions.len(),
            stack_height: self.value_stack.len(),
            arity: ft.results.len(),
            is_loop: false,
        });
        self.call_stack.push(CallFrame { def_idx, pc: 0, locals_base, label_base });
        Ok(())
    }

    fn do_branch(&mut self, depth: u32) -> Result<(), Trap> {
        let target_idx = self.labels.len() - 1 - (depth as usize);
        let target = self.labels[target_idx];
        self.consume_fuel(target.arity.div_ceil(16) as u64)?;
        let keep_from = self.value_stack.len() - target.arity;
        if keep_from > target.stack_height {
            self.value_stack.copy_within(keep_from.., target.stack_height);
            self.value_stack.truncate(target.stack_height + target.arity);
        }
        if target.is_loop {
            self.labels.truncate(target_idx + 1);
            self.call_stack.last_mut().unwrap().pc = target.branch_pc;
        } else {
            self.labels.truncate(target_idx);
            let label_base = self.call_stack.last().unwrap().label_base;
            if self.labels.len() == label_base {
                let popped = self.call_stack.pop().unwrap();
                self.locals.truncate(popped.locals_base);
            } else {
                self.call_stack.last_mut().unwrap().pc = target.branch_pc;
            }
        }
        Ok(())
    }

    fn run_until(&mut self, module: &Module, target_depth: usize, host: &mut dyn Host) -> Result<(), Trap> {
        while self.call_stack.len() > target_depth {
            self.consume_fuel(1)?;
            let frame = *self.call_stack.last().unwrap();
            let ins = &module.funcs[frame.def_idx].instructions[frame.pc];

            match ins {
                Instruction::Unreachable => return Err(Trap::Unreachable),
                Instruction::Nop => {
                    self.call_stack.last_mut().unwrap().pc = frame.pc + 1;
                }
                Instruction::Block { block_type, end_pc } => {
                    let (params_n, results_n) = module.block_arity(*block_type);
                    let stack_height = self.value_stack.len() - params_n;
                    self.labels.push(Label {
                        branch_pc: (*end_pc as usize) + 1,
                        stack_height,
                        arity: results_n,
                        is_loop: false,
                    });
                    self.call_stack.last_mut().unwrap().pc = frame.pc + 1;
                }
                Instruction::Loop { block_type, .. } => {
                    let (params_n, _) = module.block_arity(*block_type);
                    let stack_height = self.value_stack.len() - params_n;
                    self.labels.push(Label {
                        branch_pc: frame.pc + 1,
                        stack_height,
                        arity: params_n,
                        is_loop: true,
                    });
                    self.call_stack.last_mut().unwrap().pc = frame.pc + 1;
                }
                Instruction::If { block_type, else_pc, end_pc } => {
                    let cond = self.pop_i32()?;
                    let (params_n, results_n) = module.block_arity(*block_type);
                    let stack_height = self.value_stack.len() - params_n;
                    if cond != 0 {
                        self.labels.push(Label {
                            branch_pc: (*end_pc as usize) + 1,
                            stack_height,
                            arity: results_n,
                            is_loop: false,
                        });
                        self.call_stack.last_mut().unwrap().pc = frame.pc + 1;
                    } else if *else_pc != 0 {
                        self.labels.push(Label {
                            branch_pc: (*end_pc as usize) + 1,
                            stack_height,
                            arity: results_n,
                            is_loop: false,
                        });
                        self.call_stack.last_mut().unwrap().pc = (*else_pc as usize) + 1;
                    } else {
                        self.call_stack.last_mut().unwrap().pc = (*end_pc as usize) + 1;
                    }
                }
                Instruction::Else { end_pc } => {
                    self.labels.pop();
                    self.call_stack.last_mut().unwrap().pc = (*end_pc as usize) + 1;
                }
                Instruction::End => {
                    self.labels.pop();
                    if self.labels.len() == frame.label_base {
                        let popped = self.call_stack.pop().unwrap();
                        self.locals.truncate(popped.locals_base);
                    } else {
                        self.call_stack.last_mut().unwrap().pc = frame.pc + 1;
                    }
                }
                Instruction::Br(depth) => self.do_branch(*depth)?,
                Instruction::BrIf(depth) => {
                    if self.pop_i32()? != 0 {
                        self.do_branch(*depth)?;
                    } else {
                        self.call_stack.last_mut().unwrap().pc = frame.pc + 1;
                    }
                }
                Instruction::BrTable(bt) => {
                    let idx = self.pop_i32()? as u32 as usize;
                    let depth = bt.targets.get(idx).copied().unwrap_or(bt.default);
                    self.do_branch(depth)?;
                }
                Instruction::Return => {
                    let depth = (self.labels.len() - 1 - frame.label_base) as u32;
                    self.do_branch(depth)?;
                }
                Instruction::Call(fidx) => {
                    self.call_stack.last_mut().unwrap().pc = frame.pc + 1;
                    self.dispatch_call(module, *fidx, host)?;
                }
                Instruction::CallIndirect { type_idx, table_idx: _ } => {
                    let elem_idx = self.pop_i32()? as u32 as usize;
                    let slot = *self.table.get(elem_idx).ok_or(Trap::UndefinedElement)?;
                    let target_fidx = slot.ok_or(Trap::UninitializedElement)?;
                    let expected = &module.types[*type_idx as usize];
                    let actual = module.func_type(target_fidx).ok_or(Trap::IndirectCallTypeMismatch)?;
                    if actual != expected {
                        return Err(Trap::IndirectCallTypeMismatch);
                    }
                    self.call_stack.last_mut().unwrap().pc = frame.pc + 1;
                    self.dispatch_call(module, target_fidx, host)?;
                }

                // Parametric & variables
                Instruction::Drop => {
                    self.pop_val()?;
                    self.call_stack.last_mut().unwrap().pc = frame.pc + 1;
                }
                Instruction::Select(_) => {
                    let cond = self.pop_i32()?;
                    let v2 = self.pop_val()?;
                    let v1 = self.pop_val()?;
                    self.push_val(if cond != 0 { v1 } else { v2 })?;
                    self.call_stack.last_mut().unwrap().pc = frame.pc + 1;
                }
                Instruction::LocalGet(idx) => {
                    let v = self.locals[frame.locals_base + (*idx as usize)];
                    self.push_val(v)?;
                    self.call_stack.last_mut().unwrap().pc = frame.pc + 1;
                }
                Instruction::LocalSet(idx) => {
                    let v = self.pop_val()?;
                    self.locals[frame.locals_base + (*idx as usize)] = v;
                    self.call_stack.last_mut().unwrap().pc = frame.pc + 1;
                }
                Instruction::LocalTee(idx) => {
                    let v = *self.value_stack.last().ok_or_else(|| Trap::HostError("stack empty".to_owned()))?;
                    self.locals[frame.locals_base + (*idx as usize)] = v;
                    self.call_stack.last_mut().unwrap().pc = frame.pc + 1;
                }
                Instruction::GlobalGet(idx) => {
                    let v = self.globals[*idx as usize];
                    self.push_val(v)?;
                    self.call_stack.last_mut().unwrap().pc = frame.pc + 1;
                }
                Instruction::GlobalSet(idx) => {
                    let v = self.pop_val()?;
                    self.globals[*idx as usize] = v;
                    self.call_stack.last_mut().unwrap().pc = frame.pc + 1;
                }

                // Constants
                Instruction::I32Const(v) => {
                    self.push_val(Val::I32(*v))?;
                    self.call_stack.last_mut().unwrap().pc = frame.pc + 1;
                }
                Instruction::I64Const(v) => {
                    self.push_val(Val::I64(*v))?;
                    self.call_stack.last_mut().unwrap().pc = frame.pc + 1;
                }
                Instruction::F32Const(bits) => {
                    self.push_val(Val::F32(f32::from_bits(*bits)))?;
                    self.call_stack.last_mut().unwrap().pc = frame.pc + 1;
                }
                Instruction::F64Const(bits) => {
                    self.push_val(Val::F64(f64::from_bits(*bits)))?;
                    self.call_stack.last_mut().unwrap().pc = frame.pc + 1;
                }

                // Linear memory
                Instruction::I32Load(_)
                | Instruction::I64Load(_)
                | Instruction::F32Load(_)
                | Instruction::F64Load(_)
                | Instruction::I32Load8S(_)
                | Instruction::I32Load8U(_)
                | Instruction::I32Load16S(_)
                | Instruction::I32Load16U(_)
                | Instruction::I64Load8S(_)
                | Instruction::I64Load8U(_)
                | Instruction::I64Load16S(_)
                | Instruction::I64Load16U(_)
                | Instruction::I64Load32S(_)
                | Instruction::I64Load32U(_)
                | Instruction::I32Store(_)
                | Instruction::I64Store(_)
                | Instruction::F32Store(_)
                | Instruction::F64Store(_)
                | Instruction::I32Store8(_)
                | Instruction::I32Store16(_)
                | Instruction::I64Store8(_)
                | Instruction::I64Store16(_)
                | Instruction::I64Store32(_)
                | Instruction::MemorySize
                | Instruction::MemoryGrow => {
                    exec_memory_op(self, ins)?;
                    self.call_stack.last_mut().unwrap().pc = frame.pc + 1;
                }

                // Bulk memory & table
                Instruction::MemoryInit { .. }
                | Instruction::DataDrop { .. }
                | Instruction::MemoryCopy
                | Instruction::MemoryFill
                | Instruction::TableInit { .. }
                | Instruction::ElemDrop { .. }
                | Instruction::TableCopy { .. } => {
                    exec_bulk_op(self, ins)?;
                    self.call_stack.last_mut().unwrap().pc = frame.pc + 1;
                }

                // Numeric, comparison, conversion, sign-extension, saturating trunc
                _ => {
                    exec_numeric_op(self, ins)?;
                    self.call_stack.last_mut().unwrap().pc = frame.pc + 1;
                }
            }
        }
        Ok(())
    }
}

fn eval_init_expr(expr: InitExpr, globals: &[Val]) -> WasmResult<Val> {
    match expr {
        InitExpr::I32Const(v) => Ok(Val::I32(v)),
        InitExpr::I64Const(v) => Ok(Val::I64(v)),
        InitExpr::F32Const(b) => Ok(Val::F32(f32::from_bits(b))),
        InitExpr::F64Const(b) => Ok(Val::F64(f64::from_bits(b))),
        InitExpr::GlobalGet(idx) => globals
            .get(idx as usize)
            .copied()
            .ok_or_else(|| WasmError::new("invalid_global", format!("init global.get {idx} out of range"))),
    }
}

fn eval_init_i32(expr: InitExpr, globals: &[Val]) -> WasmResult<i32> {
    match eval_init_expr(expr, globals)? {
        Val::I32(v) => Ok(v),
        _ => Err(WasmError::new("type_mismatch", "expected i32 offset init expr")),
    }
}
