//! WebAssembly instruction stream decoder (MVP + sign-ext + saturating trunc + bulk memory).

use crate::decode::Reader;
use crate::error::{WasmError, WasmResult};
use crate::module::{
    BrTableData, Instruction, MAX_BR_TABLE_TARGETS, MAX_CONTROL_DEPTH, MAX_INSTRUCTIONS,
};

/// Decodes one function body's instruction stream up to and including its closing `end` (`0x0B`).
pub(crate) fn decode_instructions(
    r: &mut Reader<'_>,
    total_instructions: &mut usize,
) -> WasmResult<Vec<Instruction>> {
    let mut out = Vec::new();
    let mut depth: usize = 1;

    while depth > 0 {
        let at = r.pos();
        let op = r.read_u8()?;
        let mut ins_cost: usize = 1;
        let ins = match op {
            // Control flow
            0x00 => Instruction::Unreachable,
            0x01 => Instruction::Nop,
            0x02 => {
                depth += 1;
                if depth > MAX_CONTROL_DEPTH {
                    return Err(WasmError::at("limit_exceeded", at, "control nesting depth exceeded"));
                }
                Instruction::Block { block_type: r.read_block_type()?, end_pc: 0 }
            }
            0x03 => {
                depth += 1;
                if depth > MAX_CONTROL_DEPTH {
                    return Err(WasmError::at("limit_exceeded", at, "control nesting depth exceeded"));
                }
                Instruction::Loop { block_type: r.read_block_type()?, end_pc: 0 }
            }
            0x04 => {
                depth += 1;
                if depth > MAX_CONTROL_DEPTH {
                    return Err(WasmError::at("limit_exceeded", at, "control nesting depth exceeded"));
                }
                Instruction::If { block_type: r.read_block_type()?, else_pc: 0, end_pc: 0 }
            }
            0x05 => {
                if depth < 2 {
                    return Err(WasmError::at("invalid_control", at, "unexpected else outside if block"));
                }
                Instruction::Else { end_pc: 0 }
            }
            0x0B => {
                depth -= 1;
                Instruction::End
            }
            0x0C => Instruction::Br(r.read_u32()?),
            0x0D => Instruction::BrIf(r.read_u32()?),
            0x0E => {
                let n_at = r.pos();
                let count = r.read_u32()? as usize;
                if count > MAX_BR_TABLE_TARGETS {
                    return Err(WasmError::at(
                        "limit_exceeded",
                        n_at,
                        format!("br_table target count {count} exceeds {MAX_BR_TABLE_TARGETS}"),
                    ));
                }
                ins_cost = 1usize.saturating_add(count);
                if total_instructions.saturating_add(ins_cost) > MAX_INSTRUCTIONS {
                    return Err(WasmError::at(
                        "limit_exceeded",
                        n_at,
                        format!("module instruction count exceeds cap {MAX_INSTRUCTIONS}"),
                    ));
                }
                let mut targets = Vec::with_capacity(count);
                for _ in 0..count {
                    targets.push(r.read_u32()?);
                }
                let default = r.read_u32()?;
                Instruction::BrTable(Box::new(BrTableData { targets, default }))
            }
            0x0F => Instruction::Return,
            0x10 => Instruction::Call(r.read_u32()?),
            0x11 => {
                let type_idx = r.read_u32()?;
                let table_idx = r.read_u32()?;
                Instruction::CallIndirect { type_idx, table_idx }
            }

            // Parametric
            0x1A => Instruction::Drop,
            0x1B => Instruction::Select(None),
            0x1C => {
                let n = r.read_u32()?;
                if n != 1 {
                    return Err(WasmError::at("invalid_select", at, format!("typed select expects 1 type, got {n}")));
                }
                Instruction::Select(Some(r.read_val_type()?))
            }

            // Variables
            0x20 => Instruction::LocalGet(r.read_u32()?),
            0x21 => Instruction::LocalSet(r.read_u32()?),
            0x22 => Instruction::LocalTee(r.read_u32()?),
            0x23 => Instruction::GlobalGet(r.read_u32()?),
            0x24 => Instruction::GlobalSet(r.read_u32()?),

            // Memory loads & stores
            0x28 => Instruction::I32Load(r.read_mem_arg()?),
            0x29 => Instruction::I64Load(r.read_mem_arg()?),
            0x2A => Instruction::F32Load(r.read_mem_arg()?),
            0x2B => Instruction::F64Load(r.read_mem_arg()?),
            0x2C => Instruction::I32Load8S(r.read_mem_arg()?),
            0x2D => Instruction::I32Load8U(r.read_mem_arg()?),
            0x2E => Instruction::I32Load16S(r.read_mem_arg()?),
            0x2F => Instruction::I32Load16U(r.read_mem_arg()?),
            0x30 => Instruction::I64Load8S(r.read_mem_arg()?),
            0x31 => Instruction::I64Load8U(r.read_mem_arg()?),
            0x32 => Instruction::I64Load16S(r.read_mem_arg()?),
            0x33 => Instruction::I64Load16U(r.read_mem_arg()?),
            0x34 => Instruction::I64Load32S(r.read_mem_arg()?),
            0x35 => Instruction::I64Load32U(r.read_mem_arg()?),
            0x36 => Instruction::I32Store(r.read_mem_arg()?),
            0x37 => Instruction::I64Store(r.read_mem_arg()?),
            0x38 => Instruction::F32Store(r.read_mem_arg()?),
            0x39 => Instruction::F64Store(r.read_mem_arg()?),
            0x3A => Instruction::I32Store8(r.read_mem_arg()?),
            0x3B => Instruction::I32Store16(r.read_mem_arg()?),
            0x3C => Instruction::I64Store8(r.read_mem_arg()?),
            0x3D => Instruction::I64Store16(r.read_mem_arg()?),
            0x3E => Instruction::I64Store32(r.read_mem_arg()?),
            0x3F => {
                expect_zero_byte(r, "memory.size")?;
                Instruction::MemorySize
            }
            0x40 => {
                expect_zero_byte(r, "memory.grow")?;
                Instruction::MemoryGrow
            }

            // Constants
            0x41 => Instruction::I32Const(r.read_i32()?),
            0x42 => Instruction::I64Const(r.read_i64()?),
            0x43 => Instruction::F32Const(r.read_f32_bits()?),
            0x44 => Instruction::F64Const(r.read_f64_bits()?),

            // Numeric & conversions
            0x45..=0xC4 => decode_numeric(op, at)?,

            // 0xFC prefixed ops (saturating float-to-int & bulk memory/table)
            0xFC => decode_fc_op(r, at)?,

            other => {
                return Err(WasmError::at("invalid_opcode", at, format!("unsupported opcode 0x{other:02x}")));
            }
        };

        *total_instructions = total_instructions.saturating_add(ins_cost);
        if *total_instructions > MAX_INSTRUCTIONS {
            return Err(WasmError::at(
                "limit_exceeded",
                at,
                format!("module instruction count exceeds cap {MAX_INSTRUCTIONS}"),
            ));
        }
        out.push(ins);
    }

    Ok(out)
}

fn expect_zero_byte(r: &mut Reader<'_>, op_name: &str) -> WasmResult<()> {
    let at = r.pos();
    let b = r.read_u8()?;
    if b != 0x00 {
        return Err(WasmError::at("invalid_immediate", at, format!("{op_name} reserved byte must be 0x00, got 0x{b:02x}")));
    }
    Ok(())
}

fn decode_numeric(op: u8, at: usize) -> WasmResult<Instruction> {
    let ins = match op {
        0x45 => Instruction::I32Eqz,
        0x46 => Instruction::I32Eq,
        0x47 => Instruction::I32Ne,
        0x48 => Instruction::I32LtS,
        0x49 => Instruction::I32LtU,
        0x4A => Instruction::I32GtS,
        0x4B => Instruction::I32GtU,
        0x4C => Instruction::I32LeS,
        0x4D => Instruction::I32LeU,
        0x4E => Instruction::I32GeS,
        0x4F => Instruction::I32GeU,

        0x50 => Instruction::I64Eqz,
        0x51 => Instruction::I64Eq,
        0x52 => Instruction::I64Ne,
        0x53 => Instruction::I64LtS,
        0x54 => Instruction::I64LtU,
        0x55 => Instruction::I64GtS,
        0x56 => Instruction::I64GtU,
        0x57 => Instruction::I64LeS,
        0x58 => Instruction::I64LeU,
        0x59 => Instruction::I64GeS,
        0x5A => Instruction::I64GeU,

        0x5B => Instruction::F32Eq,
        0x5C => Instruction::F32Ne,
        0x5D => Instruction::F32Lt,
        0x5E => Instruction::F32Gt,
        0x5F => Instruction::F32Le,
        0x60 => Instruction::F32Ge,

        0x61 => Instruction::F64Eq,
        0x62 => Instruction::F64Ne,
        0x63 => Instruction::F64Lt,
        0x64 => Instruction::F64Gt,
        0x65 => Instruction::F64Le,
        0x66 => Instruction::F64Ge,

        0x67 => Instruction::I32Clz,
        0x68 => Instruction::I32Ctz,
        0x69 => Instruction::I32Popcnt,
        0x6A => Instruction::I32Add,
        0x6B => Instruction::I32Sub,
        0x6C => Instruction::I32Mul,
        0x6D => Instruction::I32DivS,
        0x6E => Instruction::I32DivU,
        0x6F => Instruction::I32RemS,
        0x70 => Instruction::I32RemU,
        0x71 => Instruction::I32And,
        0x72 => Instruction::I32Or,
        0x73 => Instruction::I32Xor,
        0x74 => Instruction::I32Shl,
        0x75 => Instruction::I32ShrS,
        0x76 => Instruction::I32ShrU,
        0x77 => Instruction::I32Rotl,
        0x78 => Instruction::I32Rotr,

        0x79 => Instruction::I64Clz,
        0x7A => Instruction::I64Ctz,
        0x7B => Instruction::I64Popcnt,
        0x7C => Instruction::I64Add,
        0x7D => Instruction::I64Sub,
        0x7E => Instruction::I64Mul,
        0x7F => Instruction::I64DivS,
        0x80 => Instruction::I64DivU,
        0x81 => Instruction::I64RemS,
        0x82 => Instruction::I64RemU,
        0x83 => Instruction::I64And,
        0x84 => Instruction::I64Or,
        0x85 => Instruction::I64Xor,
        0x86 => Instruction::I64Shl,
        0x87 => Instruction::I64ShrS,
        0x88 => Instruction::I64ShrU,
        0x89 => Instruction::I64Rotl,
        0x8A => Instruction::I64Rotr,

        0x8B => Instruction::F32Abs,
        0x8C => Instruction::F32Neg,
        0x8D => Instruction::F32Ceil,
        0x8E => Instruction::F32Floor,
        0x8F => Instruction::F32Trunc,
        0x90 => Instruction::F32Nearest,
        0x91 => Instruction::F32Sqrt,
        0x92 => Instruction::F32Add,
        0x93 => Instruction::F32Sub,
        0x94 => Instruction::F32Mul,
        0x95 => Instruction::F32Div,
        0x96 => Instruction::F32Min,
        0x97 => Instruction::F32Max,
        0x98 => Instruction::F32Copysign,

        0x99 => Instruction::F64Abs,
        0x9A => Instruction::F64Neg,
        0x9B => Instruction::F64Ceil,
        0x9C => Instruction::F64Floor,
        0x9D => Instruction::F64Trunc,
        0x9E => Instruction::F64Nearest,
        0x9F => Instruction::F64Sqrt,
        0xA0 => Instruction::F64Add,
        0xA1 => Instruction::F64Sub,
        0xA2 => Instruction::F64Mul,
        0xA3 => Instruction::F64Div,
        0xA4 => Instruction::F64Min,
        0xA5 => Instruction::F64Max,
        0xA6 => Instruction::F64Copysign,

        0xA7 => Instruction::I32WrapI64,
        0xA8 => Instruction::I32TruncF32S,
        0xA9 => Instruction::I32TruncF32U,
        0xAA => Instruction::I32TruncF64S,
        0xAB => Instruction::I32TruncF64U,
        0xAC => Instruction::I64ExtendI32S,
        0xAD => Instruction::I64ExtendI32U,
        0xAE => Instruction::I64TruncF32S,
        0xAF => Instruction::I64TruncF32U,
        0xB0 => Instruction::I64TruncF64S,
        0xB1 => Instruction::I64TruncF64U,
        0xB2 => Instruction::F32ConvertI32S,
        0xB3 => Instruction::F32ConvertI32U,
        0xB4 => Instruction::F32ConvertI64S,
        0xB5 => Instruction::F32ConvertI64U,
        0xB6 => Instruction::F32DemoteF64,
        0xB7 => Instruction::F64ConvertI32S,
        0xB8 => Instruction::F64ConvertI32U,
        0xB9 => Instruction::F64ConvertI64S,
        0xBA => Instruction::F64ConvertI64U,
        0xBB => Instruction::F64PromoteF32,
        0xBC => Instruction::I32ReinterpretF32,
        0xBD => Instruction::I64ReinterpretF64,
        0xBE => Instruction::F32ReinterpretI32,
        0xBF => Instruction::F64ReinterpretI64,

        0xC0 => Instruction::I32Extend8S,
        0xC1 => Instruction::I32Extend16S,
        0xC2 => Instruction::I64Extend8S,
        0xC3 => Instruction::I64Extend16S,
        0xC4 => Instruction::I64Extend32S,
        _ => return Err(WasmError::at("invalid_opcode", at, format!("unsupported opcode 0x{op:02x}"))),
    };
    Ok(ins)
}

fn decode_fc_op(r: &mut Reader<'_>, at: usize) -> WasmResult<Instruction> {
    let sub = r.read_u32()?;
    let ins = match sub {
        0x00 => Instruction::I32TruncSatF32S,
        0x01 => Instruction::I32TruncSatF32U,
        0x02 => Instruction::I32TruncSatF64S,
        0x03 => Instruction::I32TruncSatF64U,
        0x04 => Instruction::I64TruncSatF32S,
        0x05 => Instruction::I64TruncSatF32U,
        0x06 => Instruction::I64TruncSatF64S,
        0x07 => Instruction::I64TruncSatF64U,
        0x08 => {
            let data_idx = r.read_u32()?;
            expect_zero_byte(r, "memory.init")?;
            Instruction::MemoryInit { data_idx }
        }
        0x09 => {
            let data_idx = r.read_u32()?;
            Instruction::DataDrop { data_idx }
        }
        0x0A => {
            expect_zero_byte(r, "memory.copy dst")?;
            expect_zero_byte(r, "memory.copy src")?;
            Instruction::MemoryCopy
        }
        0x0B => {
            expect_zero_byte(r, "memory.fill")?;
            Instruction::MemoryFill
        }
        0x0C => {
            let elem_idx = r.read_u32()?;
            let table_idx = r.read_u32()?;
            Instruction::TableInit { elem_idx, table_idx }
        }
        0x0D => {
            let elem_idx = r.read_u32()?;
            Instruction::ElemDrop { elem_idx }
        }
        0x0E => {
            let dst_table = r.read_u32()?;
            let src_table = r.read_u32()?;
            Instruction::TableCopy { dst_table, src_table }
        }
        other => {
            return Err(WasmError::at("invalid_opcode", at, format!("unsupported 0xFC sub-opcode {other}")));
        }
    };
    Ok(ins)
}
