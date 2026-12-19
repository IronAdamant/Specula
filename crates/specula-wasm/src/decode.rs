//! Strict WebAssembly binary decoder with pre-allocation resource caps.

use crate::decode_ops::decode_instructions;
use crate::error::{WasmError, WasmResult};
use crate::module::{
    BlockType, CompiledFunc, DataMode, DataSegment, ElemMode, ElemSegment, Export, ExportKind,
    FuncType, GlobalDef, GlobalType, Import, ImportDesc, InitExpr, Limits, MemArg, Module,
    TableType, ValType, MAX_DATA_SEGMENTS, MAX_ELEM_SEGMENTS, MAX_EXPORTS, MAX_FUNCTIONS,
    MAX_GLOBALS, MAX_IMPORTS, MAX_LOCALS, MAX_MEMORY_PAGES, MAX_MODULE_BYTES, MAX_MODULE_LOCALS,
    MAX_NAME_BYTES, MAX_PARAMS, MAX_RESULTS, MAX_TABLE_ELEMS, MAX_TYPES,
};

const WASM_MAGIC: [u8; 4] = *b"\0asm";
const WASM_VERSION: [u8; 4] = [1, 0, 0, 0];

/// Cursor over a slice of a WebAssembly binary, tracking exact file byte offsets.
pub(crate) struct Reader<'a> {
    bytes: &'a [u8],
    at: usize,
    base_offset: usize,
}

impl<'a> Reader<'a> {
    pub(crate) fn new(bytes: &'a [u8], base_offset: usize) -> Self {
        Self { bytes, at: 0, base_offset }
    }

    pub(crate) fn pos(&self) -> usize {
        self.base_offset + self.at
    }

    pub(crate) fn remaining(&self) -> usize {
        self.bytes.len() - self.at
    }

    pub(crate) fn is_eof(&self) -> bool {
        self.at >= self.bytes.len()
    }

    pub(crate) fn peek_u8(&self) -> WasmResult<u8> {
        self.bytes
            .get(self.at)
            .copied()
            .ok_or_else(|| WasmError::at("truncated", self.pos(), "unexpected end of wasm binary"))
    }

    pub(crate) fn read_u8(&mut self) -> WasmResult<u8> {
        let b = self.peek_u8()?;
        self.at += 1;
        Ok(b)
    }

    pub(crate) fn read_bytes(&mut self, n: usize) -> WasmResult<&'a [u8]> {
        if n > self.remaining() {
            return Err(WasmError::at(
                "truncated",
                self.pos(),
                format!("need {n} bytes, only {} remaining", self.remaining()),
            ));
        }
        let start = self.at;
        self.at += n;
        Ok(&self.bytes[start..self.at])
    }

    pub(crate) fn sub_reader(&mut self, n: usize) -> WasmResult<Reader<'a>> {
        let base = self.pos();
        let slice = self.read_bytes(n)?;
        Ok(Reader::new(slice, base))
    }

    /// Strict unsigned 32-bit LEB128 (at most 5 bytes, unused high bits must be zero).
    pub(crate) fn read_u32(&mut self) -> WasmResult<u32> {
        let start = self.pos();
        let mut result = 0u32;
        let mut shift = 0u32;
        for i in 0..5 {
            let byte = self.read_u8()?;
            if i == 4 && (byte & 0xF0) != 0 {
                return Err(WasmError::at("invalid_leb128", start, "u32 LEB128 overflow or non-zero padding bits"));
            }
            result |= u32::from(byte & 0x7F) << shift;
            if (byte & 0x80) == 0 {
                return Ok(result);
            }
            shift += 7;
        }
        Err(WasmError::at("invalid_leb128", start, "u32 LEB128 exceeds 5 bytes"))
    }

    /// Strict signed 32-bit LEB128 (at most 5 bytes, unused high bits must match sign bit).
    pub(crate) fn read_i32(&mut self) -> WasmResult<i32> {
        let start = self.pos();
        let mut result = 0i32;
        let mut shift = 0u32;
        for i in 0..5 {
            let byte = self.read_u8()?;
            if i == 4 {
                if (byte & 0x80) != 0 {
                    return Err(WasmError::at("invalid_leb128", start, "i32 LEB128 exceeds 5 bytes"));
                }
                let sign_ext = byte & 0x78;
                if sign_ext != 0x00 && sign_ext != 0x78 {
                    return Err(WasmError::at("invalid_leb128", start, "i32 LEB128 overflow or invalid sign bits"));
                }
            }
            result |= i32::from(byte & 0x7F) << shift;
            shift += 7;
            if (byte & 0x80) == 0 {
                if shift < 32 && (byte & 0x40) != 0 {
                    result |= !0i32 << shift;
                }
                return Ok(result);
            }
        }
        Err(WasmError::at("invalid_leb128", start, "i32 LEB128 exceeds 5 bytes"))
    }

    /// Strict signed 64-bit LEB128 (at most 10 bytes, unused high bits must match sign bit).
    pub(crate) fn read_i64(&mut self) -> WasmResult<i64> {
        let start = self.pos();
        let mut result = 0i64;
        let mut shift = 0u32;
        for i in 0..10 {
            let byte = self.read_u8()?;
            if i == 9 {
                if (byte & 0x80) != 0 {
                    return Err(WasmError::at("invalid_leb128", start, "i64 LEB128 exceeds 10 bytes"));
                }
                if byte != 0x00 && byte != 0x7F {
                    return Err(WasmError::at("invalid_leb128", start, "i64 LEB128 overflow or invalid sign bits"));
                }
            }
            result |= i64::from(byte & 0x7F) << shift;
            shift += 7;
            if (byte & 0x80) == 0 {
                if shift < 64 && (byte & 0x40) != 0 {
                    result |= !0i64 << shift;
                }
                return Ok(result);
            }
        }
        Err(WasmError::at("invalid_leb128", start, "i64 LEB128 exceeds 10 bytes"))
    }

    /// Strict signed 33-bit LEB128 (used for `blocktype` type indices).
    pub(crate) fn read_s33(&mut self) -> WasmResult<i64> {
        let start = self.pos();
        let mut result = 0i64;
        let mut shift = 0u32;
        for i in 0..5 {
            let byte = self.read_u8()?;
            if i == 4 {
                if (byte & 0x80) != 0 {
                    return Err(WasmError::at("invalid_leb128", start, "s33 LEB128 exceeds 5 bytes"));
                }
                let sign_ext = byte & 0x70;
                if sign_ext != 0x00 && sign_ext != 0x70 {
                    return Err(WasmError::at("invalid_leb128", start, "s33 LEB128 overflow"));
                }
            }
            result |= i64::from(byte & 0x7F) << shift;
            shift += 7;
            if (byte & 0x80) == 0 {
                if shift < 64 && (byte & 0x40) != 0 {
                    result |= !0i64 << shift;
                }
                return Ok(result);
            }
        }
        Err(WasmError::at("invalid_leb128", start, "s33 LEB128 exceeds 5 bytes"))
    }

    pub(crate) fn read_f32_bits(&mut self) -> WasmResult<u32> {
        let b = self.read_bytes(4)?;
        Ok(u32::from_le_bytes([b[0], b[1], b[2], b[3]]))
    }

    pub(crate) fn read_f64_bits(&mut self) -> WasmResult<u64> {
        let b = self.read_bytes(8)?;
        Ok(u64::from_le_bytes([b[0], b[1], b[2], b[3], b[4], b[5], b[6], b[7]]))
    }

    pub(crate) fn read_name(&mut self) -> WasmResult<String> {
        let start = self.pos();
        let len = self.read_u32()? as usize;
        if len > MAX_NAME_BYTES {
            return Err(WasmError::at("limit_exceeded", start, format!("name length {len} exceeds {MAX_NAME_BYTES}")));
        }
        let raw = self.read_bytes(len)?;
        let s = std::str::from_utf8(raw).map_err(|_| WasmError::at("bad_utf8", start, "name is not valid UTF-8"))?;
        Ok(s.to_owned())
    }

    pub(crate) fn read_val_type(&mut self) -> WasmResult<ValType> {
        let at = self.pos();
        match self.read_u8()? {
            0x7F => Ok(ValType::I32),
            0x7E => Ok(ValType::I64),
            0x7D => Ok(ValType::F32),
            0x7C => Ok(ValType::F64),
            other => Err(WasmError::at("invalid_val_type", at, format!("unsupported value type 0x{other:02x}"))),
        }
    }

    pub(crate) fn read_block_type(&mut self) -> WasmResult<BlockType> {
        let at = self.pos();
        let peek = self.peek_u8()?;
        match peek {
            0x40 => {
                self.at += 1;
                Ok(BlockType::Empty)
            }
            0x7C..=0x7F => Ok(BlockType::Val(self.read_val_type()?)),
            _ => {
                let idx = self.read_s33()?;
                if idx < 0 || idx > i64::from(u32::MAX) {
                    return Err(WasmError::at("invalid_block_type", at, format!("invalid block type index {idx}")));
                }
                Ok(BlockType::TypeIndex(idx as u32))
            }
        }
    }

    pub(crate) fn read_mem_arg(&mut self) -> WasmResult<MemArg> {
        let align = self.read_u32()?;
        let offset = self.read_u32()?;
        Ok(MemArg { align, offset })
    }

    fn read_limits(&mut self) -> WasmResult<Limits> {
        let at = self.pos();
        match self.read_u8()? {
            0x00 => {
                let min = self.read_u32()?;
                Ok(Limits { min, max: None })
            }
            0x01 => {
                let min = self.read_u32()?;
                let max = self.read_u32()?;
                Ok(Limits { min, max: Some(max) })
            }
            other => Err(WasmError::at("invalid_limits", at, format!("invalid limits flag 0x{other:02x}"))),
        }
    }

    fn read_table_type(&mut self) -> WasmResult<TableType> {
        let at = self.pos();
        let elem_ty = self.read_u8()?;
        if elem_ty != 0x70 {
            return Err(WasmError::at("invalid_table_type", at, format!("unsupported table element type 0x{elem_ty:02x}")));
        }
        let limits = self.read_limits()?;
        if limits.min as usize > MAX_TABLE_ELEMS {
            return Err(WasmError::at(
                "limit_exceeded",
                at,
                format!("table min {} exceeds {MAX_TABLE_ELEMS}", limits.min),
            ));
        }
        Ok(TableType { limits })
    }

    fn read_memory_limits(&mut self) -> WasmResult<Limits> {
        let at = self.pos();
        let limits = self.read_limits()?;
        if limits.min > MAX_MEMORY_PAGES {
            return Err(WasmError::at(
                "limit_exceeded",
                at,
                format!("memory initial {} pages exceeds cap {MAX_MEMORY_PAGES}", limits.min),
            ));
        }
        Ok(limits)
    }

    fn read_global_type(&mut self) -> WasmResult<GlobalType> {
        let val_type = self.read_val_type()?;
        let at = self.pos();
        let mutable = match self.read_u8()? {
            0x00 => false,
            0x01 => true,
            other => return Err(WasmError::at("invalid_global_type", at, format!("invalid mutability byte 0x{other:02x}"))),
        };
        Ok(GlobalType { val_type, mutable })
    }

    fn read_init_expr(&mut self) -> WasmResult<InitExpr> {
        let at = self.pos();
        let expr = match self.read_u8()? {
            0x41 => InitExpr::I32Const(self.read_i32()?),
            0x42 => InitExpr::I64Const(self.read_i64()?),
            0x43 => InitExpr::F32Const(self.read_f32_bits()?),
            0x44 => InitExpr::F64Const(self.read_f64_bits()?),
            0x23 => InitExpr::GlobalGet(self.read_u32()?),
            other => {
                return Err(WasmError::at(
                    "invalid_init_expr",
                    at,
                    format!("non-constant opcode 0x{other:02x} in init expression"),
                ))
            }
        };
        let end_at = self.pos();
        let end = self.read_u8()?;
        if end != 0x0B {
            return Err(WasmError::at(
                "invalid_init_expr",
                end_at,
                format!("expected 0x0B end in init expression, got 0x{end:02x}"),
            ));
        }
        Ok(expr)
    }
}

fn check_cap(count: usize, max: usize, what: &str, at: usize) -> WasmResult<()> {
    if count > max {
        Err(WasmError::at("limit_exceeded", at, format!("{what} count {count} exceeds cap {max}")))
    } else {
        Ok(())
    }
}

/// Official WebAssembly section order (including Bulk Memory DataCount section 12 between 9 and 10).
fn section_rank(id: u8) -> Option<u8> {
    match id {
        1 => Some(1),  // Type
        2 => Some(2),  // Import
        3 => Some(3),  // Function
        4 => Some(4),  // Table
        5 => Some(5),  // Memory
        6 => Some(6),  // Global
        7 => Some(7),  // Export
        8 => Some(8),  // Start
        9 => Some(9),  // Element
        12 => Some(10), // DataCount
        10 => Some(11), // Code
        11 => Some(12), // Data
        _ => None,
    }
}

/// Decodes a WebAssembly binary into a raw (not yet type-validated) [`Module`].
pub(crate) fn decode_module(bytes: &[u8]) -> WasmResult<Module> {
    if bytes.len() > MAX_MODULE_BYTES {
        return Err(WasmError::at(
            "limit_exceeded",
            0,
            format!("module size {} bytes exceeds cap {MAX_MODULE_BYTES}", bytes.len()),
        ));
    }
    let mut r = Reader::new(bytes, 0);
    if r.read_bytes(4)? != WASM_MAGIC {
        return Err(WasmError::at("bad_magic", 0, "missing \\0asm magic header"));
    }
    if r.read_bytes(4)? != WASM_VERSION {
        return Err(WasmError::at("bad_version", 4, "unsupported wasm binary version (expected 1)"));
    }

    let mut module = Module {
        types: Vec::new(),
        imports: Vec::new(),
        imported_func_types: Vec::new(),
        funcs: Vec::new(),
        tables: Vec::new(),
        memories: Vec::new(),
        globals: Vec::new(),
        exports: Vec::new(),
        start: None,
        elems: Vec::new(),
        data_count: None,
        data: Vec::new(),
        imported_tables: Vec::new(),
        imported_memories: Vec::new(),
        imported_globals: Vec::new(),
    };
    let mut func_type_indices: Vec<u32> = Vec::new();
    let mut total_instructions: usize = 0;
    let mut last_rank: u8 = 0;

    while !r.is_eof() {
        let sec_at = r.pos();
        let id = r.read_u8()?;
        let size = r.read_u32()? as usize;
        let mut sec = r.sub_reader(size)?;

        if id == 0 {
            let _name = sec.read_name()?;
            continue;
        }
        let Some(rank) = section_rank(id) else {
            return Err(WasmError::at("unknown_section", sec_at, format!("unknown wasm section id {id}")));
        };
        if rank <= last_rank {
            return Err(WasmError::at(
                "bad_section_order",
                sec_at,
                format!("section id {id} is out of order or duplicated"),
            ));
        }
        last_rank = rank;

        match id {
            1 => decode_type_section(&mut sec, &mut module)?,
            2 => decode_import_section(&mut sec, &mut module)?,
            3 => decode_function_section(&mut sec, &module, &mut func_type_indices)?,
            4 => decode_table_section(&mut sec, &mut module)?,
            5 => decode_memory_section(&mut sec, &mut module)?,
            6 => decode_global_section(&mut sec, &mut module)?,
            7 => decode_export_section(&mut sec, &mut module)?,
            8 => module.start = Some(sec.read_u32()?),
            9 => decode_element_section(&mut sec, &mut module)?,
            12 => {
                let count = sec.read_u32()?;
                check_cap(count as usize, MAX_DATA_SEGMENTS, "data_count", sec_at)?;
                module.data_count = Some(count);
            }
            10 => decode_code_section(&mut sec, &mut module, &func_type_indices, &mut total_instructions)?,
            11 => decode_data_section(&mut sec, &mut module)?,
            _ => unreachable!(),
        }

        if !sec.is_eof() {
            return Err(WasmError::at(
                "section_size_mismatch",
                sec.pos(),
                format!("section {id} has {} unconsumed trailing bytes", sec.remaining()),
            ));
        }
    }

    if func_type_indices.len() != module.funcs.len() {
        return Err(WasmError::new(
            "function_code_mismatch",
            format!(
                "function section declares {} functions but code section defines {}",
                func_type_indices.len(),
                module.funcs.len()
            ),
        ));
    }

    Ok(module)
}

fn decode_type_section(sec: &mut Reader<'_>, module: &mut Module) -> WasmResult<()> {
    let at = sec.pos();
    let count = sec.read_u32()? as usize;
    check_cap(count, MAX_TYPES, "type", at)?;
    module.types.reserve(count);
    for _ in 0..count {
        let tag_at = sec.pos();
        let tag = sec.read_u8()?;
        if tag != 0x60 {
            return Err(WasmError::at("invalid_type", tag_at, format!("expected 0x60 functype tag, got 0x{tag:02x}")));
        }
        let p_at = sec.pos();
        let p_count = sec.read_u32()? as usize;
        check_cap(p_count, MAX_PARAMS, "param", p_at)?;
        let mut params = Vec::with_capacity(p_count);
        for _ in 0..p_count {
            params.push(sec.read_val_type()?);
        }
        let r_at = sec.pos();
        let r_count = sec.read_u32()? as usize;
        check_cap(r_count, MAX_RESULTS, "result", r_at)?;
        let mut results = Vec::with_capacity(r_count);
        for _ in 0..r_count {
            results.push(sec.read_val_type()?);
        }
        module.types.push(FuncType { params, results });
    }
    Ok(())
}

fn decode_import_section(sec: &mut Reader<'_>, module: &mut Module) -> WasmResult<()> {
    let at = sec.pos();
    let count = sec.read_u32()? as usize;
    check_cap(count, MAX_IMPORTS, "import", at)?;
    module.imports.reserve(count);
    for _ in 0..count {
        let mod_name = sec.read_name()?;
        let field_name = sec.read_name()?;
        let kind_at = sec.pos();
        let desc = match sec.read_u8()? {
            0x00 => {
                let tidx = sec.read_u32()?;
                check_cap(module.imported_func_types.len() + 1, MAX_FUNCTIONS, "function", kind_at)?;
                module.imported_func_types.push(tidx);
                ImportDesc::Func(tidx)
            }
            0x01 => {
                let tt = sec.read_table_type()?;
                module.imported_tables.push(tt);
                ImportDesc::Table(tt)
            }
            0x02 => {
                let lim = sec.read_memory_limits()?;
                module.imported_memories.push(lim);
                ImportDesc::Memory(lim)
            }
            0x03 => {
                let gt = sec.read_global_type()?;
                check_cap(module.imported_globals.len() + 1, MAX_GLOBALS, "global", kind_at)?;
                module.imported_globals.push(gt);
                ImportDesc::Global(gt)
            }
            other => {
                return Err(WasmError::at("invalid_import", kind_at, format!("unknown import kind 0x{other:02x}")));
            }
        };
        module.imports.push(Import { module: mod_name, name: field_name, desc });
    }
    Ok(())
}

fn decode_function_section(
    sec: &mut Reader<'_>,
    module: &Module,
    func_type_indices: &mut Vec<u32>,
) -> WasmResult<()> {
    let at = sec.pos();
    let count = sec.read_u32()? as usize;
    let total = module
        .imported_func_types
        .len()
        .checked_add(count)
        .ok_or_else(|| WasmError::at("limit_exceeded", at, "function count overflow"))?;
    check_cap(total, MAX_FUNCTIONS, "function", at)?;
    func_type_indices.reserve(count);
    for _ in 0..count {
        func_type_indices.push(sec.read_u32()?);
    }
    Ok(())
}

fn decode_table_section(sec: &mut Reader<'_>, module: &mut Module) -> WasmResult<()> {
    let at = sec.pos();
    let count = sec.read_u32()? as usize;
    check_cap(count, 16, "table", at)?;
    module.tables.reserve(count);
    for _ in 0..count {
        module.tables.push(sec.read_table_type()?);
    }
    Ok(())
}

fn decode_memory_section(sec: &mut Reader<'_>, module: &mut Module) -> WasmResult<()> {
    let at = sec.pos();
    let count = sec.read_u32()? as usize;
    check_cap(count, 16, "memory", at)?;
    module.memories.reserve(count);
    for _ in 0..count {
        module.memories.push(sec.read_memory_limits()?);
    }
    Ok(())
}

fn decode_global_section(sec: &mut Reader<'_>, module: &mut Module) -> WasmResult<()> {
    let at = sec.pos();
    let count = sec.read_u32()? as usize;
    let total = module
        .imported_globals
        .len()
        .checked_add(count)
        .ok_or_else(|| WasmError::at("limit_exceeded", at, "global count overflow"))?;
    check_cap(total, MAX_GLOBALS, "global", at)?;
    module.globals.reserve(count);
    for _ in 0..count {
        let ty = sec.read_global_type()?;
        let init = sec.read_init_expr()?;
        module.globals.push(GlobalDef { ty, init });
    }
    Ok(())
}

fn decode_export_section(sec: &mut Reader<'_>, module: &mut Module) -> WasmResult<()> {
    let at = sec.pos();
    let count = sec.read_u32()? as usize;
    check_cap(count, MAX_EXPORTS, "export", at)?;
    module.exports.reserve(count);
    for _ in 0..count {
        let name = sec.read_name()?;
        let kind_at = sec.pos();
        let kind = match sec.read_u8()? {
            0x00 => ExportKind::Func,
            0x01 => ExportKind::Table,
            0x02 => ExportKind::Memory,
            0x03 => ExportKind::Global,
            other => return Err(WasmError::at("invalid_export", kind_at, format!("unknown export kind 0x{other:02x}"))),
        };
        let index = sec.read_u32()?;
        module.exports.push(Export { name, kind, index });
    }
    Ok(())
}

fn decode_element_section(sec: &mut Reader<'_>, module: &mut Module) -> WasmResult<()> {
    let at = sec.pos();
    let count = sec.read_u32()? as usize;
    check_cap(count, MAX_ELEM_SEGMENTS, "element segment", at)?;
    module.elems.reserve(count);
    for _ in 0..count {
        let seg_at = sec.pos();
        let flags = sec.read_u32()?;
        let mode = match flags {
            0 => {
                let offset = sec.read_init_expr()?;
                ElemMode::Active { table_index: 0, offset }
            }
            1 => {
                let elemkind = sec.read_u8()?;
                if elemkind != 0x00 {
                    return Err(WasmError::at("invalid_elem", seg_at, format!("expected elemkind 0x00, got 0x{elemkind:02x}")));
                }
                ElemMode::Passive
            }
            3 => {
                let elemkind = sec.read_u8()?;
                if elemkind != 0x00 {
                    return Err(WasmError::at("invalid_elem", seg_at, format!("expected elemkind 0x00, got 0x{elemkind:02x}")));
                }
                ElemMode::Declarative
            }
            2 => {
                let table_index = sec.read_u32()?;
                let offset = sec.read_init_expr()?;
                let elemkind = sec.read_u8()?;
                if elemkind != 0x00 {
                    return Err(WasmError::at("invalid_elem", seg_at, format!("expected elemkind 0x00, got 0x{elemkind:02x}")));
                }
                ElemMode::Active { table_index, offset }
            }
            other => {
                return Err(WasmError::at(
                    "invalid_elem",
                    seg_at,
                    format!("unsupported element segment flags {other}"),
                ));
            }
        };
        let fn_at = sec.pos();
        let fn_count = sec.read_u32()? as usize;
        check_cap(fn_count, MAX_TABLE_ELEMS, "element entries", fn_at)?;
        let mut funcs = Vec::with_capacity(fn_count);
        for _ in 0..fn_count {
            funcs.push(sec.read_u32()?);
        }
        module.elems.push(ElemSegment { mode, funcs });
    }
    Ok(())
}

fn decode_code_section(
    sec: &mut Reader<'_>,
    module: &mut Module,
    func_type_indices: &[u32],
    total_instructions: &mut usize,
) -> WasmResult<()> {
    let at = sec.pos();
    let count = sec.read_u32()? as usize;
    if count != func_type_indices.len() {
        return Err(WasmError::at(
            "function_code_mismatch",
            at,
            format!("code section has {count} bodies, function section has {}", func_type_indices.len()),
        ));
    }
    module.funcs.reserve(count);
    let mut module_locals: usize = 0;
    for &type_idx in func_type_indices {
        let body_size = sec.read_u32()? as usize;
        let mut body = sec.sub_reader(body_size)?;
        let param_count = module.types.get(type_idx as usize).map_or(0, |t| t.params.len());
        let group_at = body.pos();
        module_locals = module_locals
            .checked_add(param_count)
            .ok_or_else(|| WasmError::at("limit_exceeded", group_at, "module local count overflow"))?;
        check_cap(module_locals, MAX_MODULE_LOCALS, "module locals", group_at)?;
        let group_count = body.read_u32()? as usize;
        check_cap(group_count, MAX_LOCALS, "local groups", group_at)?;
        let mut locals = Vec::new();
        let mut local_total = param_count;
        for _ in 0..group_count {
            let loc_at = body.pos();
            let n = body.read_u32()? as usize;
            let ty = body.read_val_type()?;
            local_total = local_total
                .checked_add(n)
                .ok_or_else(|| WasmError::at("limit_exceeded", loc_at, "local count overflow"))?;
            check_cap(local_total, MAX_LOCALS, "locals", loc_at)?;
            module_locals = module_locals
                .checked_add(n)
                .ok_or_else(|| WasmError::at("limit_exceeded", loc_at, "module local count overflow"))?;
            check_cap(module_locals, MAX_MODULE_LOCALS, "module locals", loc_at)?;
            locals.reserve(n);
            for _ in 0..n {
                locals.push(ty);
            }
        }
        let instructions = decode_instructions(&mut body, total_instructions)?;
        if !body.is_eof() {
            return Err(WasmError::at(
                "trailing_code",
                body.pos(),
                format!("function body has {} trailing bytes after final end", body.remaining()),
            ));
        }
        module.funcs.push(CompiledFunc { type_idx, locals, instructions });
    }
    Ok(())
}

fn decode_data_section(sec: &mut Reader<'_>, module: &mut Module) -> WasmResult<()> {
    let at = sec.pos();
    let count = sec.read_u32()? as usize;
    check_cap(count, MAX_DATA_SEGMENTS, "data segment", at)?;
    module.data.reserve(count);
    for _ in 0..count {
        let seg_at = sec.pos();
        let flag = sec.read_u32()?;
        let mode = match flag {
            0 => DataMode::Active { memory_index: 0, offset: sec.read_init_expr()? },
            1 => DataMode::Passive,
            2 => {
                let memory_index = sec.read_u32()?;
                let offset = sec.read_init_expr()?;
                DataMode::Active { memory_index, offset }
            }
            other => {
                return Err(WasmError::at("invalid_data", seg_at, format!("invalid data segment flag {other}")));
            }
        };
        let byte_len = sec.read_u32()? as usize;
        let bytes = sec.read_bytes(byte_len)?.to_vec();
        module.data.push(DataSegment { mode, bytes });
    }
    Ok(())
}
