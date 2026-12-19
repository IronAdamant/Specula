//! Strict WebAssembly type and control-flow validator with jump-target resolution.

use crate::error::{WasmError, WasmResult};
use crate::module::{
    BlockType, CompiledFunc, DataMode, ElemMode, ExportKind, FuncType, GlobalType, ImportDesc, InitExpr,
    Instruction, Limits, MemArg, Module, ValType,
};
use std::collections::BTreeSet;

/// Maximum operand type stack depth permitted during function validation.
pub(crate) const MAX_VALIDATION_STACK: usize = 65_536;
/// Cumulative validation work budget (instructions, stack steps, and type comparisons) per module.
pub(crate) const MAX_VALIDATION_WORK: usize = 4_000_000;

static ONE_I32: [ValType; 1] = [ValType::I32];
static ONE_I64: [ValType; 1] = [ValType::I64];
static ONE_F32: [ValType; 1] = [ValType::F32];
static ONE_F64: [ValType; 1] = [ValType::F64];

fn val_type_slice(v: ValType) -> &'static [ValType] {
    match v {
        ValType::I32 => &ONE_I32,
        ValType::I64 => &ONE_I64,
        ValType::F32 => &ONE_F32,
        ValType::F64 => &ONE_F64,
    }
}

/// Validates a decoded [`Module`] and patches structured branch targets on every function body.
pub(crate) fn validate_module(module: &mut Module) -> WasmResult<()> {
    let type_count = module.types.len();

    // Validate imports.
    for imp in &module.imports {
        match imp.desc {
            ImportDesc::Func(tidx) => {
                if (tidx as usize) >= type_count {
                    return Err(WasmError::new("invalid_type_index", format!("import function type index {tidx} out of range")));
                }
            }
            ImportDesc::Table(tt) => validate_limits(tt.limits, u32::MAX, "imported table")?,
            ImportDesc::Memory(lim) => validate_limits(lim, 65_536, "imported memory")?,
            ImportDesc::Global(_) => {}
        }
    }

    let total_tables = module.imported_tables.len() + module.tables.len();
    if total_tables > 1 {
        return Err(WasmError::new("invalid_module", format!("at most 1 table is supported, found {total_tables}")));
    }
    let total_memories = module.imported_memories.len() + module.memories.len();
    if total_memories > 1 {
        return Err(WasmError::new("invalid_module", format!("at most 1 memory is supported, found {total_memories}")));
    }

    for tt in &module.tables {
        validate_limits(tt.limits, u32::MAX, "table")?;
    }
    for lim in &module.memories {
        validate_limits(*lim, 65_536, "memory")?;
    }

    // Validate defined globals against imported immutable globals.
    let mut all_globals: Vec<GlobalType> = module.imported_globals.clone();
    for g in &module.globals {
        validate_init_expr(g.init, g.ty.val_type, &module.imported_globals)?;
        all_globals.push(g.ty);
    }

    let total_funcs = module.total_func_count();
    let total_globals = all_globals.len();

    for f in &module.funcs {
        if (f.type_idx as usize) >= type_count {
            return Err(WasmError::new("invalid_type_index", format!("function type index {} out of range", f.type_idx)));
        }
    }

    // Validate exports (names must be unique and indices in range).
    let mut export_names = BTreeSet::new();
    for exp in &module.exports {
        if !export_names.insert(exp.name.as_str()) {
            return Err(WasmError::new("duplicate_export", format!("duplicate export name '{}'", exp.name)));
        }
        let limit = match exp.kind {
            ExportKind::Func => total_funcs,
            ExportKind::Table => total_tables,
            ExportKind::Memory => total_memories,
            ExportKind::Global => total_globals,
        };
        if (exp.index as usize) >= limit {
            return Err(WasmError::new(
                "invalid_export",
                format!("export '{}' index {} out of range ({limit})", exp.name, exp.index),
            ));
        }
    }

    // Validate start function.
    if let Some(start_idx) = module.start {
        let Some(ft) = module.func_type(start_idx) else {
            return Err(WasmError::new("invalid_start", format!("start function index {start_idx} out of range")));
        };
        if !ft.params.is_empty() || !ft.results.is_empty() {
            return Err(WasmError::new("invalid_start", "start function must have signature () -> ()"));
        }
    }

    // Validate element segments.
    for elem in &module.elems {
        if let ElemMode::Active { table_index, offset } = elem.mode {
            if (table_index as usize) >= total_tables {
                return Err(WasmError::new("invalid_elem", format!("element segment table index {table_index} out of range")));
            }
            validate_init_expr(offset, ValType::I32, &module.imported_globals)?;
        }
        for &fidx in &elem.funcs {
            if (fidx as usize) >= total_funcs {
                return Err(WasmError::new("invalid_elem", format!("element function index {fidx} out of range")));
            }
        }
    }

    // Validate data count and data segments.
    if let Some(dc) = module.data_count {
        if dc as usize != module.data.len() {
            return Err(WasmError::new(
                "data_count_mismatch",
                format!("data count section says {dc} segments, data section has {}", module.data.len()),
            ));
        }
    }
    for seg in &module.data {
        if let DataMode::Active { memory_index, offset } = seg.mode {
            if (memory_index as usize) >= total_memories {
                return Err(WasmError::new("invalid_data", format!("data segment memory index {memory_index} out of range")));
            }
            validate_init_expr(offset, ValType::I32, &module.imported_globals)?;
        }
    }

    // Validate every defined function body and resolve control-flow jump targets.
    let mut func_type_map = Vec::with_capacity(total_funcs);
    func_type_map.extend_from_slice(&module.imported_func_types);
    for f in &module.funcs {
        func_type_map.push(f.type_idx);
    }

    let ctx = ValidateCtx {
        types: &module.types,
        func_type_map: &func_type_map,
        globals: &all_globals,
        total_memories,
        total_tables,
        elem_count: module.elems.len(),
        data_count: module.data_count,
    };

    let mut funcs = std::mem::take(&mut module.funcs);
    let mut work: usize = 0;
    let res = (|| {
        for (i, func) in funcs.iter_mut().enumerate() {
            validate_func(&ctx, func, &mut work).map_err(|mut e| {
                e.message = format!("in function {}: {}", module.imported_func_types.len() + i, e.message);
                e
            })?;
        }
        Ok(())
    })();
    module.funcs = funcs;
    res
}

fn validate_limits(lim: Limits, max_allowed: u32, what: &str) -> WasmResult<()> {
    if lim.min > max_allowed {
        return Err(WasmError::new("invalid_limits", format!("{what} min {} exceeds {max_allowed}", lim.min)));
    }
    if let Some(max) = lim.max {
        if max > max_allowed {
            return Err(WasmError::new("invalid_limits", format!("{what} max {max} exceeds {max_allowed}")));
        }
        if lim.min > max {
            return Err(WasmError::new("invalid_limits", format!("{what} min {} exceeds max {max}", lim.min)));
        }
    }
    Ok(())
}

fn validate_init_expr(expr: InitExpr, expected: ValType, imported_globals: &[GlobalType]) -> WasmResult<()> {
    let actual = match expr {
        InitExpr::I32Const(_) => ValType::I32,
        InitExpr::I64Const(_) => ValType::I64,
        InitExpr::F32Const(_) => ValType::F32,
        InitExpr::F64Const(_) => ValType::F64,
        InitExpr::GlobalGet(idx) => {
            let Some(gt) = imported_globals.get(idx as usize) else {
                return Err(WasmError::new(
                    "invalid_init_expr",
                    format!("init expr global.get {idx} must reference an imported global"),
                ));
            };
            if gt.mutable {
                return Err(WasmError::new(
                    "invalid_init_expr",
                    format!("init expr global.get {idx} references a mutable global"),
                ));
            }
            gt.val_type
        }
    };
    if actual != expected {
        return Err(WasmError::new(
            "type_mismatch",
            format!("init expr has type {actual:?}, expected {expected:?}"),
        ));
    }
    Ok(())
}

struct ValidateCtx<'a> {
    types: &'a [crate::module::FuncType],
    func_type_map: &'a [u32],
    globals: &'a [GlobalType],
    total_memories: usize,
    total_tables: usize,
    elem_count: usize,
    data_count: Option<u32>,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum StackType {
    Known(ValType),
    Unknown,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum CtrlOp {
    Function,
    Block,
    Loop,
    If,
    Else,
}

struct CtrlFrame {
    opcode: CtrlOp,
    block_type: BlockType,
    height: usize,
    unreachable: bool,
    start_pc: usize,
    else_pc: Option<usize>,
}

impl CtrlFrame {
    fn start_types<'c>(&self, types: &'c [FuncType]) -> &'c [ValType] {
        if self.opcode == CtrlOp::Function {
            &[]
        } else {
            match self.block_type {
                BlockType::Empty | BlockType::Val(_) => &[],
                BlockType::TypeIndex(idx) => &types[idx as usize].params,
            }
        }
    }

    fn end_types<'c>(&self, types: &'c [FuncType]) -> &'c [ValType] {
        match self.block_type {
            BlockType::Empty => &[],
            BlockType::Val(v) => val_type_slice(v),
            BlockType::TypeIndex(idx) => &types[idx as usize].results,
        }
    }

    fn label_types<'c>(&self, types: &'c [FuncType]) -> &'c [ValType] {
        if self.opcode == CtrlOp::Loop {
            self.start_types(types)
        } else {
            self.end_types(types)
        }
    }
}

struct FuncValidator<'a, 'b> {
    ctx: &'a ValidateCtx<'a>,
    work: &'b mut usize,
    locals: Vec<ValType>,
    vals: Vec<StackType>,
    ctrls: Vec<CtrlFrame>,
    br_seen: Vec<u32>,
    br_gen: u32,
}

impl<'a, 'b> FuncValidator<'a, 'b> {
    fn charge_work(&mut self, units: usize) -> WasmResult<()> {
        *self.work = self.work.saturating_add(units);
        if *self.work > MAX_VALIDATION_WORK {
            return Err(WasmError::new(
                "limit_exceeded",
                format!("validation work budget exceeded ({MAX_VALIDATION_WORK} steps)"),
            ));
        }
        Ok(())
    }

    fn push_val(&mut self, t: StackType) -> WasmResult<()> {
        self.charge_work(1)?;
        if self.vals.len() >= MAX_VALIDATION_STACK {
            return Err(WasmError::new(
                "limit_exceeded",
                format!("validation operand stack exceeds cap {MAX_VALIDATION_STACK}"),
            ));
        }
        self.vals.push(t);
        Ok(())
    }

    fn push_known(&mut self, t: ValType) -> WasmResult<()> {
        self.push_val(StackType::Known(t))
    }

    fn push_vals(&mut self, ts: &[ValType]) -> WasmResult<()> {
        if ts.is_empty() {
            return Ok(());
        }
        self.charge_work(ts.len())?;
        if self.vals.len().saturating_add(ts.len()) > MAX_VALIDATION_STACK {
            return Err(WasmError::new(
                "limit_exceeded",
                format!("validation operand stack exceeds cap {MAX_VALIDATION_STACK}"),
            ));
        }
        for &t in ts {
            self.vals.push(StackType::Known(t));
        }
        Ok(())
    }

    fn pop_val(&mut self) -> WasmResult<StackType> {
        self.charge_work(1)?;
        let frame = self.ctrls.last().ok_or_else(|| WasmError::new("invalid_control", "control stack empty"))?;
        if self.vals.len() == frame.height {
            if frame.unreachable {
                Ok(StackType::Unknown)
            } else {
                Err(WasmError::new("type_mismatch", "operand stack underflow"))
            }
        } else {
            Ok(self.vals.pop().unwrap())
        }
    }

    fn pop_val_expect(&mut self, expected: StackType) -> WasmResult<StackType> {
        let actual = self.pop_val()?;
        match (actual, expected) {
            (StackType::Unknown, _) => Ok(expected),
            (_, StackType::Unknown) => Ok(actual),
            (a, e) if a == e => Ok(actual),
            (a, e) => Err(WasmError::new("type_mismatch", format!("expected {e:?}, got {a:?}"))),
        }
    }

    fn pop_known(&mut self, expected: ValType) -> WasmResult<()> {
        self.pop_val_expect(StackType::Known(expected))?;
        Ok(())
    }

    fn pop_vals(&mut self, expected: &[ValType]) -> WasmResult<()> {
        for &t in expected.iter().rev() {
            self.pop_known(t)?;
        }
        Ok(())
    }

    fn mark_unreachable(&mut self) -> WasmResult<()> {
        let frame = self.ctrls.last_mut().ok_or_else(|| WasmError::new("invalid_control", "control stack empty"))?;
        self.vals.truncate(frame.height);
        frame.unreachable = true;
        Ok(())
    }

    fn pop_ctrl(&mut self) -> WasmResult<CtrlFrame> {
        let frame = self.ctrls.last().ok_or_else(|| WasmError::new("invalid_control", "control stack empty"))?;
        let end_types = frame.end_types(self.ctx.types);
        let height = frame.height;
        self.pop_vals(end_types)?;
        if self.vals.len() != height {
            return Err(WasmError::new(
                "type_mismatch",
                format!("extra values left on operand stack at block end ({} != {height})", self.vals.len()),
            ));
        }
        Ok(self.ctrls.pop().unwrap())
    }

    fn label_types(&self, depth: u32) -> WasmResult<&'a [ValType]> {
        let d = depth as usize;
        if d >= self.ctrls.len() {
            return Err(WasmError::new("invalid_label", format!("branch depth {depth} out of range ({})", self.ctrls.len())));
        }
        let frame = &self.ctrls[self.ctrls.len() - 1 - d];
        Ok(frame.label_types(self.ctx.types))
    }

    fn resolve_block_type(&self, bt: BlockType) -> WasmResult<(&'a [ValType], &'a [ValType])> {
        match bt {
            BlockType::Empty => Ok((&[], &[])),
            BlockType::Val(v) => Ok((&[], val_type_slice(v))),
            BlockType::TypeIndex(idx) => {
                let ft = self
                    .ctx
                    .types
                    .get(idx as usize)
                    .ok_or_else(|| WasmError::new("invalid_type_index", format!("block type index {idx} out of range")))?;
                Ok((&ft.params, &ft.results))
            }
        }
    }

    fn check_mem(&self, arg: MemArg, max_align: u32) -> WasmResult<()> {
        if self.ctx.total_memories == 0 {
            return Err(WasmError::new("no_memory", "memory instruction in module with no memory"));
        }
        if arg.align > max_align {
            return Err(WasmError::new(
                "invalid_alignment",
                format!("memory alignment 2^{} exceeds natural alignment 2^{max_align}", arg.align),
            ));
        }
        Ok(())
    }

    fn check_load(&mut self, arg: MemArg, max_align: u32, out: ValType) -> WasmResult<()> {
        self.check_mem(arg, max_align)?;
        self.pop_known(ValType::I32)?;
        self.push_known(out)
    }

    fn check_store(&mut self, arg: MemArg, max_align: u32, val: ValType) -> WasmResult<()> {
        self.check_mem(arg, max_align)?;
        self.pop_known(val)?;
        self.pop_known(ValType::I32)?;
        Ok(())
    }

    fn check_unop(&mut self, ty: ValType) -> WasmResult<()> {
        self.pop_known(ty)?;
        self.push_known(ty)
    }

    fn check_binop(&mut self, ty: ValType) -> WasmResult<()> {
        self.pop_known(ty)?;
        self.pop_known(ty)?;
        self.push_known(ty)
    }

    fn check_cmp(&mut self, ty: ValType) -> WasmResult<()> {
        self.pop_known(ty)?;
        self.pop_known(ty)?;
        self.push_known(ValType::I32)
    }

    fn check_conv(&mut self, from: ValType, to: ValType) -> WasmResult<()> {
        self.pop_known(from)?;
        self.push_known(to)
    }
}

fn validate_func(ctx: &ValidateCtx<'_>, func: &mut CompiledFunc, work: &mut usize) -> WasmResult<()> {
    let ft = &ctx.types[func.type_idx as usize];
    let mut locals = Vec::with_capacity(ft.params.len() + func.locals.len());
    locals.extend_from_slice(&ft.params);
    locals.extend_from_slice(&func.locals);

    let mut v = FuncValidator {
        ctx,
        work,
        locals,
        vals: Vec::new(),
        ctrls: vec![CtrlFrame {
            opcode: CtrlOp::Function,
            block_type: BlockType::TypeIndex(func.type_idx),
            height: 0,
            unreachable: false,
            start_pc: usize::MAX,
            else_pc: None,
        }],
        br_seen: Vec::new(),
        br_gen: 0,
    };

    // Collect jump-target patches while validating sequentially.
    let mut patches: Vec<(usize, u32, u32)> = Vec::new(); // (pc, else_pc, end_pc)

    for (pc, ins) in func.instructions.iter().enumerate() {
        if v.ctrls.is_empty() {
            return Err(WasmError::new("trailing_code", "instructions found after function end"));
        }
        v.charge_work(1)?;
        match ins {
            Instruction::Unreachable => v.mark_unreachable()?,
            Instruction::Nop => {}
            Instruction::Block { block_type, .. } => {
                let (st, _et) = v.resolve_block_type(*block_type)?;
                v.pop_vals(st)?;
                let height = v.vals.len();
                v.ctrls.push(CtrlFrame {
                    opcode: CtrlOp::Block,
                    block_type: *block_type,
                    height,
                    unreachable: false,
                    start_pc: pc,
                    else_pc: None,
                });
                v.push_vals(st)?;
            }
            Instruction::Loop { block_type, .. } => {
                let (st, _et) = v.resolve_block_type(*block_type)?;
                v.pop_vals(st)?;
                let height = v.vals.len();
                v.ctrls.push(CtrlFrame {
                    opcode: CtrlOp::Loop,
                    block_type: *block_type,
                    height,
                    unreachable: false,
                    start_pc: pc,
                    else_pc: None,
                });
                v.push_vals(st)?;
            }
            Instruction::If { block_type, .. } => {
                v.pop_known(ValType::I32)?;
                let (st, _et) = v.resolve_block_type(*block_type)?;
                v.pop_vals(st)?;
                let height = v.vals.len();
                v.ctrls.push(CtrlFrame {
                    opcode: CtrlOp::If,
                    block_type: *block_type,
                    height,
                    unreachable: false,
                    start_pc: pc,
                    else_pc: None,
                });
                v.push_vals(st)?;
            }
            Instruction::Else { .. } => {
                let top = v.ctrls.last().ok_or_else(|| WasmError::new("invalid_control", "unexpected else"))?;
                if top.opcode != CtrlOp::If {
                    return Err(WasmError::new("invalid_control", "else does not match an if block"));
                }
                let frame = v.pop_ctrl()?;
                let st = frame.start_types(ctx.types);
                v.ctrls.push(CtrlFrame {
                    opcode: CtrlOp::Else,
                    block_type: frame.block_type,
                    height: frame.height,
                    unreachable: false,
                    start_pc: frame.start_pc,
                    else_pc: Some(pc),
                });
                v.push_vals(st)?;
            }
            Instruction::End => {
                let top = v.ctrls.last().ok_or_else(|| WasmError::new("invalid_control", "unexpected end"))?;
                if top.opcode == CtrlOp::If {
                    let st = top.start_types(ctx.types);
                    let et = top.end_types(ctx.types);
                    v.charge_work(st.len().max(et.len()))?;
                    if st != et {
                        return Err(WasmError::new(
                            "type_mismatch",
                            "if without else must have identical param and result types",
                        ));
                    }
                }
                let frame = v.pop_ctrl()?;
                let end_pc = pc as u32;
                match frame.opcode {
                    CtrlOp::Block | CtrlOp::Loop => patches.push((frame.start_pc, 0, end_pc)),
                    CtrlOp::If => patches.push((frame.start_pc, 0, end_pc)),
                    CtrlOp::Else => {
                        let ep = frame.else_pc.unwrap();
                        patches.push((frame.start_pc, ep as u32, end_pc));
                        patches.push((ep, 0, end_pc));
                    }
                    CtrlOp::Function => {}
                }
                if !v.ctrls.is_empty() {
                    let et = frame.end_types(ctx.types);
                    v.push_vals(et)?;
                }
            }
            Instruction::Br(depth) => {
                let lt = v.label_types(*depth)?;
                v.pop_vals(lt)?;
                v.mark_unreachable()?;
            }
            Instruction::BrIf(depth) => {
                v.pop_known(ValType::I32)?;
                let lt = v.label_types(*depth)?;
                v.pop_vals(lt)?;
                v.push_vals(lt)?;
            }
            Instruction::BrTable(bt) => {
                v.pop_known(ValType::I32)?;
                let def_types = v.label_types(bt.default)?;
                v.br_gen = v.br_gen.wrapping_add(1);
                if v.br_gen == 0 {
                    v.br_seen.fill(0);
                    v.br_gen = 1;
                }
                if v.br_seen.len() < v.ctrls.len() {
                    v.br_seen.resize(v.ctrls.len(), 0);
                }
                v.br_seen[bt.default as usize] = v.br_gen;
                for &t in &bt.targets {
                    v.charge_work(1)?;
                    let d = t as usize;
                    if d >= v.ctrls.len() {
                        return Err(WasmError::new(
                            "invalid_label",
                            format!("branch depth {t} out of range ({})", v.ctrls.len()),
                        ));
                    }
                    if v.br_seen[d] != v.br_gen {
                        v.br_seen[d] = v.br_gen;
                        let tt = v.label_types(t)?;
                        v.charge_work(tt.len())?;
                        if tt != def_types {
                            return Err(WasmError::new(
                                "type_mismatch",
                                "br_table targets have mismatched label types",
                            ));
                        }
                    }
                }
                v.pop_vals(def_types)?;
                v.mark_unreachable()?;
            }
            Instruction::Return => {
                let ret = v.ctrls[0].end_types(ctx.types);
                v.pop_vals(ret)?;
                v.mark_unreachable()?;
            }
            Instruction::Call(fidx) => {
                let &tidx = ctx
                    .func_type_map
                    .get(*fidx as usize)
                    .ok_or_else(|| WasmError::new("invalid_func_index", format!("call target {fidx} out of range")))?;
                let callee = &ctx.types[tidx as usize];
                v.pop_vals(&callee.params)?;
                v.push_vals(&callee.results)?;
            }
            Instruction::CallIndirect { type_idx, table_idx } => {
                if (*table_idx as usize) >= ctx.total_tables {
                    return Err(WasmError::new("no_table", format!("call_indirect table index {table_idx} out of range")));
                }
                let callee = ctx
                    .types
                    .get(*type_idx as usize)
                    .ok_or_else(|| WasmError::new("invalid_type_index", format!("call_indirect type {type_idx} out of range")))?;
                v.pop_known(ValType::I32)?;
                v.pop_vals(&callee.params)?;
                v.push_vals(&callee.results)?;
            }
            Instruction::Drop => {
                v.pop_val()?;
            }
            Instruction::Select(None) => {
                v.pop_known(ValType::I32)?;
                let t1 = v.pop_val()?;
                let t2 = v.pop_val_expect(t1)?;
                v.push_val(t2)?;
            }
            Instruction::Select(Some(ty)) => {
                v.pop_known(ValType::I32)?;
                v.pop_known(*ty)?;
                v.pop_known(*ty)?;
                v.push_known(*ty)?;
            }
            Instruction::LocalGet(idx) => {
                let &ty = v
                    .locals
                    .get(*idx as usize)
                    .ok_or_else(|| WasmError::new("invalid_local", format!("local.get {idx} out of range")))?;
                v.push_known(ty)?;
            }
            Instruction::LocalSet(idx) => {
                let &ty = v
                    .locals
                    .get(*idx as usize)
                    .ok_or_else(|| WasmError::new("invalid_local", format!("local.set {idx} out of range")))?;
                v.pop_known(ty)?;
            }
            Instruction::LocalTee(idx) => {
                let &ty = v
                    .locals
                    .get(*idx as usize)
                    .ok_or_else(|| WasmError::new("invalid_local", format!("local.tee {idx} out of range")))?;
                v.pop_known(ty)?;
                v.push_known(ty)?;
            }
            Instruction::GlobalGet(idx) => {
                let g = ctx
                    .globals
                    .get(*idx as usize)
                    .ok_or_else(|| WasmError::new("invalid_global", format!("global.get {idx} out of range")))?;
                v.push_known(g.val_type)?;
            }
            Instruction::GlobalSet(idx) => {
                let g = ctx
                    .globals
                    .get(*idx as usize)
                    .ok_or_else(|| WasmError::new("invalid_global", format!("global.set {idx} out of range")))?;
                if !g.mutable {
                    return Err(WasmError::new("immutable_global", format!("cannot set immutable global {idx}")));
                }
                v.pop_known(g.val_type)?;
            }

            // Loads & stores
            Instruction::I32Load(a) => v.check_load(*a, 2, ValType::I32)?,
            Instruction::I64Load(a) => v.check_load(*a, 3, ValType::I64)?,
            Instruction::F32Load(a) => v.check_load(*a, 2, ValType::F32)?,
            Instruction::F64Load(a) => v.check_load(*a, 3, ValType::F64)?,
            Instruction::I32Load8S(a) | Instruction::I32Load8U(a) => v.check_load(*a, 0, ValType::I32)?,
            Instruction::I32Load16S(a) | Instruction::I32Load16U(a) => v.check_load(*a, 1, ValType::I32)?,
            Instruction::I64Load8S(a) | Instruction::I64Load8U(a) => v.check_load(*a, 0, ValType::I64)?,
            Instruction::I64Load16S(a) | Instruction::I64Load16U(a) => v.check_load(*a, 1, ValType::I64)?,
            Instruction::I64Load32S(a) | Instruction::I64Load32U(a) => v.check_load(*a, 2, ValType::I64)?,
            Instruction::I32Store(a) => v.check_store(*a, 2, ValType::I32)?,
            Instruction::I64Store(a) => v.check_store(*a, 3, ValType::I64)?,
            Instruction::F32Store(a) => v.check_store(*a, 2, ValType::F32)?,
            Instruction::F64Store(a) => v.check_store(*a, 3, ValType::F64)?,
            Instruction::I32Store8(a) => v.check_store(*a, 0, ValType::I32)?,
            Instruction::I32Store16(a) => v.check_store(*a, 1, ValType::I32)?,
            Instruction::I64Store8(a) => v.check_store(*a, 0, ValType::I64)?,
            Instruction::I64Store16(a) => v.check_store(*a, 1, ValType::I64)?,
            Instruction::I64Store32(a) => v.check_store(*a, 2, ValType::I64)?,
            Instruction::MemorySize => {
                if ctx.total_memories == 0 {
                    return Err(WasmError::new("no_memory", "memory.size in module with no memory"));
                }
                v.push_known(ValType::I32)?;
            }
            Instruction::MemoryGrow => {
                if ctx.total_memories == 0 {
                    return Err(WasmError::new("no_memory", "memory.grow in module with no memory"));
                }
                v.check_unop(ValType::I32)?;
            }

            // Constants
            Instruction::I32Const(_) => v.push_known(ValType::I32)?,
            Instruction::I64Const(_) => v.push_known(ValType::I64)?,
            Instruction::F32Const(_) => v.push_known(ValType::F32)?,
            Instruction::F64Const(_) => v.push_known(ValType::F64)?,

            // Comparisons
            Instruction::I32Eqz => v.check_conv(ValType::I32, ValType::I32)?,
            Instruction::I32Eq
            | Instruction::I32Ne
            | Instruction::I32LtS
            | Instruction::I32LtU
            | Instruction::I32GtS
            | Instruction::I32GtU
            | Instruction::I32LeS
            | Instruction::I32LeU
            | Instruction::I32GeS
            | Instruction::I32GeU => v.check_cmp(ValType::I32)?,
            Instruction::I64Eqz => v.check_conv(ValType::I64, ValType::I32)?,
            Instruction::I64Eq
            | Instruction::I64Ne
            | Instruction::I64LtS
            | Instruction::I64LtU
            | Instruction::I64GtS
            | Instruction::I64GtU
            | Instruction::I64LeS
            | Instruction::I64LeU
            | Instruction::I64GeS
            | Instruction::I64GeU => v.check_cmp(ValType::I64)?,
            Instruction::F32Eq
            | Instruction::F32Ne
            | Instruction::F32Lt
            | Instruction::F32Gt
            | Instruction::F32Le
            | Instruction::F32Ge => v.check_cmp(ValType::F32)?,
            Instruction::F64Eq
            | Instruction::F64Ne
            | Instruction::F64Lt
            | Instruction::F64Gt
            | Instruction::F64Le
            | Instruction::F64Ge => v.check_cmp(ValType::F64)?,

            // Numeric unary & binary
            Instruction::I32Clz
            | Instruction::I32Ctz
            | Instruction::I32Popcnt
            | Instruction::I32Extend8S
            | Instruction::I32Extend16S => v.check_unop(ValType::I32)?,
            Instruction::I32Add
            | Instruction::I32Sub
            | Instruction::I32Mul
            | Instruction::I32DivS
            | Instruction::I32DivU
            | Instruction::I32RemS
            | Instruction::I32RemU
            | Instruction::I32And
            | Instruction::I32Or
            | Instruction::I32Xor
            | Instruction::I32Shl
            | Instruction::I32ShrS
            | Instruction::I32ShrU
            | Instruction::I32Rotl
            | Instruction::I32Rotr => v.check_binop(ValType::I32)?,

            Instruction::I64Clz
            | Instruction::I64Ctz
            | Instruction::I64Popcnt
            | Instruction::I64Extend8S
            | Instruction::I64Extend16S
            | Instruction::I64Extend32S => v.check_unop(ValType::I64)?,
            Instruction::I64Add
            | Instruction::I64Sub
            | Instruction::I64Mul
            | Instruction::I64DivS
            | Instruction::I64DivU
            | Instruction::I64RemS
            | Instruction::I64RemU
            | Instruction::I64And
            | Instruction::I64Or
            | Instruction::I64Xor
            | Instruction::I64Shl
            | Instruction::I64ShrS
            | Instruction::I64ShrU
            | Instruction::I64Rotl
            | Instruction::I64Rotr => v.check_binop(ValType::I64)?,

            Instruction::F32Abs
            | Instruction::F32Neg
            | Instruction::F32Ceil
            | Instruction::F32Floor
            | Instruction::F32Trunc
            | Instruction::F32Nearest
            | Instruction::F32Sqrt => v.check_unop(ValType::F32)?,
            Instruction::F32Add
            | Instruction::F32Sub
            | Instruction::F32Mul
            | Instruction::F32Div
            | Instruction::F32Min
            | Instruction::F32Max
            | Instruction::F32Copysign => v.check_binop(ValType::F32)?,

            Instruction::F64Abs
            | Instruction::F64Neg
            | Instruction::F64Ceil
            | Instruction::F64Floor
            | Instruction::F64Trunc
            | Instruction::F64Nearest
            | Instruction::F64Sqrt => v.check_unop(ValType::F64)?,
            Instruction::F64Add
            | Instruction::F64Sub
            | Instruction::F64Mul
            | Instruction::F64Div
            | Instruction::F64Min
            | Instruction::F64Max
            | Instruction::F64Copysign => v.check_binop(ValType::F64)?,

            // Conversions
            Instruction::I32WrapI64 => v.check_conv(ValType::I64, ValType::I32)?,
            Instruction::I32TruncF32S
            | Instruction::I32TruncF32U
            | Instruction::I32ReinterpretF32
            | Instruction::I32TruncSatF32S
            | Instruction::I32TruncSatF32U => v.check_conv(ValType::F32, ValType::I32)?,
            Instruction::I32TruncF64S
            | Instruction::I32TruncF64U
            | Instruction::I32TruncSatF64S
            | Instruction::I32TruncSatF64U => v.check_conv(ValType::F64, ValType::I32)?,
            Instruction::I64ExtendI32S | Instruction::I64ExtendI32U => v.check_conv(ValType::I32, ValType::I64)?,
            Instruction::I64TruncF32S
            | Instruction::I64TruncF32U
            | Instruction::I64TruncSatF32S
            | Instruction::I64TruncSatF32U => v.check_conv(ValType::F32, ValType::I64)?,
            Instruction::I64TruncF64S
            | Instruction::I64TruncF64U
            | Instruction::I64ReinterpretF64
            | Instruction::I64TruncSatF64S
            | Instruction::I64TruncSatF64U => v.check_conv(ValType::F64, ValType::I64)?,
            Instruction::F32ConvertI32S | Instruction::F32ConvertI32U | Instruction::F32ReinterpretI32 => {
                v.check_conv(ValType::I32, ValType::F32)?
            }
            Instruction::F32ConvertI64S | Instruction::F32ConvertI64U => v.check_conv(ValType::I64, ValType::F32)?,
            Instruction::F32DemoteF64 => v.check_conv(ValType::F64, ValType::F32)?,
            Instruction::F64ConvertI32S | Instruction::F64ConvertI32U => v.check_conv(ValType::I32, ValType::F64)?,
            Instruction::F64ConvertI64S | Instruction::F64ConvertI64U | Instruction::F64ReinterpretI64 => {
                v.check_conv(ValType::I64, ValType::F64)?
            }
            Instruction::F64PromoteF32 => v.check_conv(ValType::F32, ValType::F64)?,

            // Bulk memory & table ops
            Instruction::MemoryInit { data_idx } => {
                if ctx.total_memories == 0 {
                    return Err(WasmError::new("no_memory", "memory.init in module with no memory"));
                }
                let Some(dc) = ctx.data_count else {
                    return Err(WasmError::new("missing_data_count", "memory.init requires a DataCount section"));
                };
                if *data_idx >= dc {
                    return Err(WasmError::new("invalid_data", format!("memory.init data index {data_idx} out of range ({dc})")));
                }
                v.pop_vals(&[ValType::I32, ValType::I32, ValType::I32])?;
            }
            Instruction::DataDrop { data_idx } => {
                let Some(dc) = ctx.data_count else {
                    return Err(WasmError::new("missing_data_count", "data.drop requires a DataCount section"));
                };
                if *data_idx >= dc {
                    return Err(WasmError::new("invalid_data", format!("data.drop index {data_idx} out of range ({dc})")));
                }
            }
            Instruction::MemoryCopy | Instruction::MemoryFill => {
                if ctx.total_memories == 0 {
                    return Err(WasmError::new("no_memory", "bulk memory op in module with no memory"));
                }
                v.pop_vals(&[ValType::I32, ValType::I32, ValType::I32])?;
            }
            Instruction::TableInit { elem_idx, table_idx } => {
                if (*table_idx as usize) >= ctx.total_tables {
                    return Err(WasmError::new("no_table", format!("table.init table index {table_idx} out of range")));
                }
                if (*elem_idx as usize) >= ctx.elem_count {
                    return Err(WasmError::new("invalid_elem", format!("table.init elem index {elem_idx} out of range")));
                }
                v.pop_vals(&[ValType::I32, ValType::I32, ValType::I32])?;
            }
            Instruction::ElemDrop { elem_idx } => {
                if (*elem_idx as usize) >= ctx.elem_count {
                    return Err(WasmError::new("invalid_elem", format!("elem.drop index {elem_idx} out of range")));
                }
            }
            Instruction::TableCopy { dst_table, src_table } => {
                if (*dst_table as usize) >= ctx.total_tables || (*src_table as usize) >= ctx.total_tables {
                    return Err(WasmError::new("no_table", "table.copy table index out of range"));
                }
                v.pop_vals(&[ValType::I32, ValType::I32, ValType::I32])?;
            }
        }
    }

    if !v.ctrls.is_empty() {
        return Err(WasmError::new("invalid_control", "unclosed block at end of function"));
    }

    for (pc, ep, end_pc) in patches {
        match &mut func.instructions[pc] {
            Instruction::Block { end_pc: e, .. } | Instruction::Loop { end_pc: e, .. } => *e = end_pc,
            Instruction::If { else_pc, end_pc: e, .. } => {
                *else_pc = ep;
                *e = end_pc;
            }
            Instruction::Else { end_pc: e } => *e = end_pc,
            _ => {}
        }
    }

    Ok(())
}
