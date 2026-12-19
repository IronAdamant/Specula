//! Memory, bulk-memory, and numeric opcode execution helpers for [`Instance`].

use crate::error::Trap;
use crate::exec::Instance;
use crate::float;
use crate::module::{Instruction, MemArg, Val, MAX_MEMORY_PAGES, PAGE_SIZE};

#[inline]
fn mem_range(memory_len: usize, base: u32, arg: MemArg, width: usize) -> Result<(usize, usize), Trap> {
    let ea = u64::from(base).checked_add(u64::from(arg.offset)).ok_or(Trap::MemoryOutOfBounds)?;
    let end = ea.checked_add(width as u64).ok_or(Trap::MemoryOutOfBounds)?;
    if end > memory_len as u64 {
        return Err(Trap::MemoryOutOfBounds);
    }
    Ok((ea as usize, end as usize))
}

#[inline]
fn load_bytes<const N: usize>(vm: &mut Instance, arg: MemArg) -> Result<[u8; N], Trap> {
    let base = vm.pop_i32()? as u32;
    let (s, e) = mem_range(vm.memory.len(), base, arg, N)?;
    let mut buf = [0u8; N];
    buf.copy_from_slice(&vm.memory[s..e]);
    Ok(buf)
}

#[inline]
fn store_bytes<const N: usize>(vm: &mut Instance, arg: MemArg, base: u32, bytes: [u8; N]) -> Result<(), Trap> {
    let (s, e) = mem_range(vm.memory.len(), base, arg, N)?;
    vm.memory[s..e].copy_from_slice(&bytes);
    Ok(())
}

/// Executes linear memory load/store/size/grow instructions.
pub(crate) fn exec_memory_op(vm: &mut Instance, ins: &Instruction) -> Result<(), Trap> {
    match *ins {
        Instruction::I32Load(a) => {
            let v = i32::from_le_bytes(load_bytes::<4>(vm, a)?);
            vm.push_val(Val::I32(v))?;
        }
        Instruction::I64Load(a) => {
            let v = i64::from_le_bytes(load_bytes::<8>(vm, a)?);
            vm.push_val(Val::I64(v))?;
        }
        Instruction::F32Load(a) => {
            let v = f32::from_bits(u32::from_le_bytes(load_bytes::<4>(vm, a)?));
            vm.push_val(Val::F32(v))?;
        }
        Instruction::F64Load(a) => {
            let v = f64::from_bits(u64::from_le_bytes(load_bytes::<8>(vm, a)?));
            vm.push_val(Val::F64(v))?;
        }
        Instruction::I32Load8S(a) => {
            let v = i32::from(load_bytes::<1>(vm, a)?[0] as i8);
            vm.push_val(Val::I32(v))?;
        }
        Instruction::I32Load8U(a) => {
            let v = i32::from(load_bytes::<1>(vm, a)?[0]);
            vm.push_val(Val::I32(v))?;
        }
        Instruction::I32Load16S(a) => {
            let v = i32::from(i16::from_le_bytes(load_bytes::<2>(vm, a)?));
            vm.push_val(Val::I32(v))?;
        }
        Instruction::I32Load16U(a) => {
            let v = i32::from(u16::from_le_bytes(load_bytes::<2>(vm, a)?));
            vm.push_val(Val::I32(v))?;
        }
        Instruction::I64Load8S(a) => {
            let v = i64::from(load_bytes::<1>(vm, a)?[0] as i8);
            vm.push_val(Val::I64(v))?;
        }
        Instruction::I64Load8U(a) => {
            let v = i64::from(load_bytes::<1>(vm, a)?[0]);
            vm.push_val(Val::I64(v))?;
        }
        Instruction::I64Load16S(a) => {
            let v = i64::from(i16::from_le_bytes(load_bytes::<2>(vm, a)?));
            vm.push_val(Val::I64(v))?;
        }
        Instruction::I64Load16U(a) => {
            let v = i64::from(u16::from_le_bytes(load_bytes::<2>(vm, a)?));
            vm.push_val(Val::I64(v))?;
        }
        Instruction::I64Load32S(a) => {
            let v = i64::from(i32::from_le_bytes(load_bytes::<4>(vm, a)?));
            vm.push_val(Val::I64(v))?;
        }
        Instruction::I64Load32U(a) => {
            let v = i64::from(u32::from_le_bytes(load_bytes::<4>(vm, a)?));
            vm.push_val(Val::I64(v))?;
        }
        Instruction::I32Store(a) => {
            let val = vm.pop_i32()?;
            let base = vm.pop_i32()? as u32;
            store_bytes(vm, a, base, val.to_le_bytes())?;
        }
        Instruction::I64Store(a) => {
            let val = vm.pop_i64()?;
            let base = vm.pop_i32()? as u32;
            store_bytes(vm, a, base, val.to_le_bytes())?;
        }
        Instruction::F32Store(a) => {
            let val = vm.pop_f32()?;
            let base = vm.pop_i32()? as u32;
            store_bytes(vm, a, base, val.to_bits().to_le_bytes())?;
        }
        Instruction::F64Store(a) => {
            let val = vm.pop_f64()?;
            let base = vm.pop_i32()? as u32;
            store_bytes(vm, a, base, val.to_bits().to_le_bytes())?;
        }
        Instruction::I32Store8(a) => {
            let val = vm.pop_i32()?;
            let base = vm.pop_i32()? as u32;
            store_bytes(vm, a, base, [val as u8])?;
        }
        Instruction::I32Store16(a) => {
            let val = vm.pop_i32()?;
            let base = vm.pop_i32()? as u32;
            store_bytes(vm, a, base, (val as u16).to_le_bytes())?;
        }
        Instruction::I64Store8(a) => {
            let val = vm.pop_i64()?;
            let base = vm.pop_i32()? as u32;
            store_bytes(vm, a, base, [val as u8])?;
        }
        Instruction::I64Store16(a) => {
            let val = vm.pop_i64()?;
            let base = vm.pop_i32()? as u32;
            store_bytes(vm, a, base, (val as u16).to_le_bytes())?;
        }
        Instruction::I64Store32(a) => {
            let val = vm.pop_i64()?;
            let base = vm.pop_i32()? as u32;
            store_bytes(vm, a, base, (val as u32).to_le_bytes())?;
        }
        Instruction::MemorySize => {
            let pages = (vm.memory.len() / PAGE_SIZE) as i32;
            vm.push_val(Val::I32(pages))?;
        }
        Instruction::MemoryGrow => {
            let delta = vm.pop_i32()? as u32;
            let old_pages = (vm.memory.len() / PAGE_SIZE) as u32;
            let mod_max = vm.memory_limits.and_then(|l| l.max).unwrap_or(65_536);
            let hard_cap = vm.config.max_memory_pages.min(MAX_MEMORY_PAGES).min(mod_max);
            let grown = old_pages.checked_add(delta).filter(|&n| n <= hard_cap);
            if let Some(new_pages) = grown {
                let extra_fuel = u64::from(delta).saturating_mul((PAGE_SIZE / 64) as u64);
                vm.consume_fuel(extra_fuel)?;
                let new_bytes = (new_pages as usize) * PAGE_SIZE;
                if vm.memory.try_reserve(new_bytes - vm.memory.len()).is_ok() {
                    vm.memory.resize(new_bytes, 0);
                    vm.push_val(Val::I32(old_pages as i32))?;
                } else {
                    vm.push_val(Val::I32(-1))?;
                }
            } else {
                vm.push_val(Val::I32(-1))?;
            }
        }
        _ => return Err(Trap::HostError("internal error: non-memory op in exec_memory_op".to_owned())),
    }
    Ok(())
}

/// Executes bulk memory and bulk table instructions (`0xFC 0x08..0x0E`).
pub(crate) fn exec_bulk_op(vm: &mut Instance, ins: &Instruction) -> Result<(), Trap> {
    match *ins {
        Instruction::MemoryInit { data_idx } => {
            let len = vm.pop_i32()? as u32;
            let src = vm.pop_i32()? as u32;
            let dst = vm.pop_i32()? as u32;
            let seg = &vm.data_segments[data_idx as usize];
            let dst_end = u64::from(dst).checked_add(u64::from(len)).ok_or(Trap::MemoryOutOfBounds)?;
            let src_end = u64::from(src).checked_add(u64::from(len)).ok_or(Trap::MemoryOutOfBounds)?;
            if dst_end > vm.memory.len() as u64 || src_end > seg.len() as u64 {
                return Err(Trap::MemoryOutOfBounds);
            }
            vm.consume_fuel(u64::from(len).div_ceil(64))?;
            if len > 0 {
                let bytes = &vm.data_segments[data_idx as usize][src as usize..src_end as usize];
                vm.memory[dst as usize..dst_end as usize].copy_from_slice(bytes);
            }
        }
        Instruction::DataDrop { data_idx } => {
            vm.data_segments[data_idx as usize].clear();
        }
        Instruction::MemoryCopy => {
            let len = vm.pop_i32()? as u32;
            let src = vm.pop_i32()? as u32;
            let dst = vm.pop_i32()? as u32;
            let dst_end = u64::from(dst).checked_add(u64::from(len)).ok_or(Trap::MemoryOutOfBounds)?;
            let src_end = u64::from(src).checked_add(u64::from(len)).ok_or(Trap::MemoryOutOfBounds)?;
            if dst_end > vm.memory.len() as u64 || src_end > vm.memory.len() as u64 {
                return Err(Trap::MemoryOutOfBounds);
            }
            vm.consume_fuel(u64::from(len).div_ceil(64))?;
            if len > 0 {
                vm.memory.copy_within(src as usize..src_end as usize, dst as usize);
            }
        }
        Instruction::MemoryFill => {
            let len = vm.pop_i32()? as u32;
            let val = vm.pop_i32()? as u8;
            let dst = vm.pop_i32()? as u32;
            let dst_end = u64::from(dst).checked_add(u64::from(len)).ok_or(Trap::MemoryOutOfBounds)?;
            if dst_end > vm.memory.len() as u64 {
                return Err(Trap::MemoryOutOfBounds);
            }
            vm.consume_fuel(u64::from(len).div_ceil(64))?;
            if len > 0 {
                vm.memory[dst as usize..dst_end as usize].fill(val);
            }
        }
        Instruction::TableInit { elem_idx, table_idx: _ } => {
            let len = vm.pop_i32()? as u32;
            let src = vm.pop_i32()? as u32;
            let dst = vm.pop_i32()? as u32;
            let seg_len = vm.elem_segments[elem_idx as usize].len() as u64;
            let dst_end = u64::from(dst).checked_add(u64::from(len)).ok_or(Trap::UndefinedElement)?;
            let src_end = u64::from(src).checked_add(u64::from(len)).ok_or(Trap::UndefinedElement)?;
            if dst_end > vm.table.len() as u64 || src_end > seg_len {
                return Err(Trap::UndefinedElement);
            }
            vm.consume_fuel(u64::from(len).div_ceil(16))?;
            for i in 0..len as usize {
                let fidx = vm.elem_segments[elem_idx as usize][src as usize + i];
                vm.table[dst as usize + i] = Some(fidx);
            }
        }
        Instruction::ElemDrop { elem_idx } => {
            vm.elem_segments[elem_idx as usize].clear();
        }
        Instruction::TableCopy { dst_table: _, src_table: _ } => {
            let len = vm.pop_i32()? as u32;
            let src = vm.pop_i32()? as u32;
            let dst = vm.pop_i32()? as u32;
            let dst_end = u64::from(dst).checked_add(u64::from(len)).ok_or(Trap::UndefinedElement)?;
            let src_end = u64::from(src).checked_add(u64::from(len)).ok_or(Trap::UndefinedElement)?;
            if dst_end > vm.table.len() as u64 || src_end > vm.table.len() as u64 {
                return Err(Trap::UndefinedElement);
            }
            vm.consume_fuel(u64::from(len).div_ceil(16))?;
            if len > 0 {
                vm.table.copy_within(src as usize..src_end as usize, dst as usize);
            }
        }
        _ => return Err(Trap::HostError("internal error: non-bulk op in exec_bulk_op".to_owned())),
    }
    Ok(())
}

/// Executes integer/float arithmetic, comparison, sign-extension, and conversion instructions.
pub(crate) fn exec_numeric_op(vm: &mut Instance, ins: &Instruction) -> Result<(), Trap> {
    match *ins {
        // i32 comparisons
        Instruction::I32Eqz => {
            let a = vm.pop_i32()?;
            vm.push_val(Val::I32(i32::from(a == 0)))?;
        }
        Instruction::I32Eq => bin_i32_cmp(vm, |a, b| a == b)?,
        Instruction::I32Ne => bin_i32_cmp(vm, |a, b| a != b)?,
        Instruction::I32LtS => bin_i32_cmp(vm, |a, b| a < b)?,
        Instruction::I32LtU => bin_i32_cmp(vm, |a, b| (a as u32) < (b as u32))?,
        Instruction::I32GtS => bin_i32_cmp(vm, |a, b| a > b)?,
        Instruction::I32GtU => bin_i32_cmp(vm, |a, b| (a as u32) > (b as u32))?,
        Instruction::I32LeS => bin_i32_cmp(vm, |a, b| a <= b)?,
        Instruction::I32LeU => bin_i32_cmp(vm, |a, b| (a as u32) <= (b as u32))?,
        Instruction::I32GeS => bin_i32_cmp(vm, |a, b| a >= b)?,
        Instruction::I32GeU => bin_i32_cmp(vm, |a, b| (a as u32) >= (b as u32))?,

        // i64 comparisons
        Instruction::I64Eqz => {
            let a = vm.pop_i64()?;
            vm.push_val(Val::I32(i32::from(a == 0)))?;
        }
        Instruction::I64Eq => bin_i64_cmp(vm, |a, b| a == b)?,
        Instruction::I64Ne => bin_i64_cmp(vm, |a, b| a != b)?,
        Instruction::I64LtS => bin_i64_cmp(vm, |a, b| a < b)?,
        Instruction::I64LtU => bin_i64_cmp(vm, |a, b| (a as u64) < (b as u64))?,
        Instruction::I64GtS => bin_i64_cmp(vm, |a, b| a > b)?,
        Instruction::I64GtU => bin_i64_cmp(vm, |a, b| (a as u64) > (b as u64))?,
        Instruction::I64LeS => bin_i64_cmp(vm, |a, b| a <= b)?,
        Instruction::I64LeU => bin_i64_cmp(vm, |a, b| (a as u64) <= (b as u64))?,
        Instruction::I64GeS => bin_i64_cmp(vm, |a, b| a >= b)?,
        Instruction::I64GeU => bin_i64_cmp(vm, |a, b| (a as u64) >= (b as u64))?,

        // f32 comparisons
        Instruction::F32Eq => bin_f32_cmp(vm, |a, b| a == b)?,
        Instruction::F32Ne => bin_f32_cmp(vm, |a, b| a != b)?,
        Instruction::F32Lt => bin_f32_cmp(vm, |a, b| a < b)?,
        Instruction::F32Gt => bin_f32_cmp(vm, |a, b| a > b)?,
        Instruction::F32Le => bin_f32_cmp(vm, |a, b| a <= b)?,
        Instruction::F32Ge => bin_f32_cmp(vm, |a, b| a >= b)?,

        // f64 comparisons
        Instruction::F64Eq => bin_f64_cmp(vm, |a, b| a == b)?,
        Instruction::F64Ne => bin_f64_cmp(vm, |a, b| a != b)?,
        Instruction::F64Lt => bin_f64_cmp(vm, |a, b| a < b)?,
        Instruction::F64Gt => bin_f64_cmp(vm, |a, b| a > b)?,
        Instruction::F64Le => bin_f64_cmp(vm, |a, b| a <= b)?,
        Instruction::F64Ge => bin_f64_cmp(vm, |a, b| a >= b)?,

        // i32 numeric
        Instruction::I32Clz => un_i32(vm, |a| a.leading_zeros() as i32)?,
        Instruction::I32Ctz => un_i32(vm, |a| a.trailing_zeros() as i32)?,
        Instruction::I32Popcnt => un_i32(vm, |a| a.count_ones() as i32)?,
        Instruction::I32Add => bin_i32(vm, i32::wrapping_add)?,
        Instruction::I32Sub => bin_i32(vm, i32::wrapping_sub)?,
        Instruction::I32Mul => bin_i32(vm, i32::wrapping_mul)?,
        Instruction::I32DivS => {
            let b = vm.pop_i32()?;
            let a = vm.pop_i32()?;
            if b == 0 {
                return Err(Trap::IntegerDivideByZero);
            }
            if a == i32::MIN && b == -1 {
                return Err(Trap::IntegerOverflow);
            }
            vm.push_val(Val::I32(a.wrapping_div(b)))?;
        }
        Instruction::I32DivU => {
            let b = vm.pop_i32()? as u32;
            let a = vm.pop_i32()? as u32;
            if b == 0 {
                return Err(Trap::IntegerDivideByZero);
            }
            vm.push_val(Val::I32((a / b) as i32))?;
        }
        Instruction::I32RemS => {
            let b = vm.pop_i32()?;
            let a = vm.pop_i32()?;
            if b == 0 {
                return Err(Trap::IntegerDivideByZero);
            }
            let r = if a == i32::MIN && b == -1 { 0 } else { a.wrapping_rem(b) };
            vm.push_val(Val::I32(r))?;
        }
        Instruction::I32RemU => {
            let b = vm.pop_i32()? as u32;
            let a = vm.pop_i32()? as u32;
            if b == 0 {
                return Err(Trap::IntegerDivideByZero);
            }
            vm.push_val(Val::I32((a % b) as i32))?;
        }
        Instruction::I32And => bin_i32(vm, |a, b| a & b)?,
        Instruction::I32Or => bin_i32(vm, |a, b| a | b)?,
        Instruction::I32Xor => bin_i32(vm, |a, b| a ^ b)?,
        Instruction::I32Shl => bin_i32(vm, |a, b| a.wrapping_shl(b as u32))?,
        Instruction::I32ShrS => bin_i32(vm, |a, b| a.wrapping_shr(b as u32))?,
        Instruction::I32ShrU => bin_i32(vm, |a, b| (a as u32).wrapping_shr(b as u32) as i32)?,
        Instruction::I32Rotl => bin_i32(vm, |a, b| (a as u32).rotate_left(b as u32 & 31) as i32)?,
        Instruction::I32Rotr => bin_i32(vm, |a, b| (a as u32).rotate_right(b as u32 & 31) as i32)?,

        // i64 numeric
        Instruction::I64Clz => un_i64(vm, |a| i64::from(a.leading_zeros()))?,
        Instruction::I64Ctz => un_i64(vm, |a| i64::from(a.trailing_zeros()))?,
        Instruction::I64Popcnt => un_i64(vm, |a| i64::from(a.count_ones()))?,
        Instruction::I64Add => bin_i64(vm, i64::wrapping_add)?,
        Instruction::I64Sub => bin_i64(vm, i64::wrapping_sub)?,
        Instruction::I64Mul => bin_i64(vm, i64::wrapping_mul)?,
        Instruction::I64DivS => {
            let b = vm.pop_i64()?;
            let a = vm.pop_i64()?;
            if b == 0 {
                return Err(Trap::IntegerDivideByZero);
            }
            if a == i64::MIN && b == -1 {
                return Err(Trap::IntegerOverflow);
            }
            vm.push_val(Val::I64(a.wrapping_div(b)))?;
        }
        Instruction::I64DivU => {
            let b = vm.pop_i64()? as u64;
            let a = vm.pop_i64()? as u64;
            if b == 0 {
                return Err(Trap::IntegerDivideByZero);
            }
            vm.push_val(Val::I64((a / b) as i64))?;
        }
        Instruction::I64RemS => {
            let b = vm.pop_i64()?;
            let a = vm.pop_i64()?;
            if b == 0 {
                return Err(Trap::IntegerDivideByZero);
            }
            let r = if a == i64::MIN && b == -1 { 0 } else { a.wrapping_rem(b) };
            vm.push_val(Val::I64(r))?;
        }
        Instruction::I64RemU => {
            let b = vm.pop_i64()? as u64;
            let a = vm.pop_i64()? as u64;
            if b == 0 {
                return Err(Trap::IntegerDivideByZero);
            }
            vm.push_val(Val::I64((a % b) as i64))?;
        }
        Instruction::I64And => bin_i64(vm, |a, b| a & b)?,
        Instruction::I64Or => bin_i64(vm, |a, b| a | b)?,
        Instruction::I64Xor => bin_i64(vm, |a, b| a ^ b)?,
        Instruction::I64Shl => bin_i64(vm, |a, b| a.wrapping_shl(b as u32))?,
        Instruction::I64ShrS => bin_i64(vm, |a, b| a.wrapping_shr(b as u32))?,
        Instruction::I64ShrU => bin_i64(vm, |a, b| (a as u64).wrapping_shr(b as u32) as i64)?,
        Instruction::I64Rotl => bin_i64(vm, |a, b| (a as u64).rotate_left((b as u64 & 63) as u32) as i64)?,
        Instruction::I64Rotr => bin_i64(vm, |a, b| (a as u64).rotate_right((b as u64 & 63) as u32) as i64)?,

        // f32 numeric
        Instruction::F32Abs => un_f32(vm, float::f32_abs)?,
        Instruction::F32Neg => un_f32(vm, float::f32_neg)?,
        Instruction::F32Ceil => un_f32(vm, float::f32_ceil)?,
        Instruction::F32Floor => un_f32(vm, float::f32_floor)?,
        Instruction::F32Trunc => un_f32(vm, float::f32_trunc)?,
        Instruction::F32Nearest => un_f32(vm, float::f32_nearest)?,
        Instruction::F32Sqrt => un_f32(vm, float::f32_sqrt)?,
        Instruction::F32Add => bin_f32(vm, float::f32_add)?,
        Instruction::F32Sub => bin_f32(vm, float::f32_sub)?,
        Instruction::F32Mul => bin_f32(vm, float::f32_mul)?,
        Instruction::F32Div => bin_f32(vm, float::f32_div)?,
        Instruction::F32Min => bin_f32(vm, float::f32_min)?,
        Instruction::F32Max => bin_f32(vm, float::f32_max)?,
        Instruction::F32Copysign => bin_f32(vm, float::f32_copysign)?,

        // f64 numeric
        Instruction::F64Abs => un_f64(vm, float::f64_abs)?,
        Instruction::F64Neg => un_f64(vm, float::f64_neg)?,
        Instruction::F64Ceil => un_f64(vm, float::f64_ceil)?,
        Instruction::F64Floor => un_f64(vm, float::f64_floor)?,
        Instruction::F64Trunc => un_f64(vm, float::f64_trunc)?,
        Instruction::F64Nearest => un_f64(vm, float::f64_nearest)?,
        Instruction::F64Sqrt => un_f64(vm, float::f64_sqrt)?,
        Instruction::F64Add => bin_f64(vm, float::f64_add)?,
        Instruction::F64Sub => bin_f64(vm, float::f64_sub)?,
        Instruction::F64Mul => bin_f64(vm, float::f64_mul)?,
        Instruction::F64Div => bin_f64(vm, float::f64_div)?,
        Instruction::F64Min => bin_f64(vm, float::f64_min)?,
        Instruction::F64Max => bin_f64(vm, float::f64_max)?,
        Instruction::F64Copysign => bin_f64(vm, float::f64_copysign)?,

        // Conversions & sign-extensions
        Instruction::I32WrapI64 => {
            let v = vm.pop_i64()? as i32;
            vm.push_val(Val::I32(v))?;
        }
        Instruction::I32TruncF32S => {
            let v = float::i32_trunc_f32_s(vm.pop_f32()?)?;
            vm.push_val(Val::I32(v))?;
        }
        Instruction::I32TruncF32U => {
            let v = float::i32_trunc_f32_u(vm.pop_f32()?)?;
            vm.push_val(Val::I32(v))?;
        }
        Instruction::I32TruncF64S => {
            let v = float::i32_trunc_f64_s(vm.pop_f64()?)?;
            vm.push_val(Val::I32(v))?;
        }
        Instruction::I32TruncF64U => {
            let v = float::i32_trunc_f64_u(vm.pop_f64()?)?;
            vm.push_val(Val::I32(v))?;
        }
        Instruction::I64ExtendI32S => {
            let v = i64::from(vm.pop_i32()?);
            vm.push_val(Val::I64(v))?;
        }
        Instruction::I64ExtendI32U => {
            let v = i64::from(vm.pop_i32()? as u32);
            vm.push_val(Val::I64(v))?;
        }
        Instruction::I64TruncF32S => {
            let v = float::i64_trunc_f32_s(vm.pop_f32()?)?;
            vm.push_val(Val::I64(v))?;
        }
        Instruction::I64TruncF32U => {
            let v = float::i64_trunc_f32_u(vm.pop_f32()?)?;
            vm.push_val(Val::I64(v))?;
        }
        Instruction::I64TruncF64S => {
            let v = float::i64_trunc_f64_s(vm.pop_f64()?)?;
            vm.push_val(Val::I64(v))?;
        }
        Instruction::I64TruncF64U => {
            let v = float::i64_trunc_f64_u(vm.pop_f64()?)?;
            vm.push_val(Val::I64(v))?;
        }
        Instruction::F32ConvertI32S => {
            let v = vm.pop_i32()? as f32;
            vm.push_val(Val::F32(v))?;
        }
        Instruction::F32ConvertI32U => {
            let v = (vm.pop_i32()? as u32) as f32;
            vm.push_val(Val::F32(v))?;
        }
        Instruction::F32ConvertI64S => {
            let v = vm.pop_i64()? as f32;
            vm.push_val(Val::F32(v))?;
        }
        Instruction::F32ConvertI64U => {
            let v = (vm.pop_i64()? as u64) as f32;
            vm.push_val(Val::F32(v))?;
        }
        Instruction::F32DemoteF64 => {
            let v = float::f32_demote_f64(vm.pop_f64()?);
            vm.push_val(Val::F32(v))?;
        }
        Instruction::F64ConvertI32S => {
            let v = f64::from(vm.pop_i32()?);
            vm.push_val(Val::F64(v))?;
        }
        Instruction::F64ConvertI32U => {
            let v = f64::from(vm.pop_i32()? as u32);
            vm.push_val(Val::F64(v))?;
        }
        Instruction::F64ConvertI64S => {
            let v = vm.pop_i64()? as f64;
            vm.push_val(Val::F64(v))?;
        }
        Instruction::F64ConvertI64U => {
            let v = (vm.pop_i64()? as u64) as f64;
            vm.push_val(Val::F64(v))?;
        }
        Instruction::F64PromoteF32 => {
            let v = float::f64_promote_f32(vm.pop_f32()?);
            vm.push_val(Val::F64(v))?;
        }
        Instruction::I32ReinterpretF32 => {
            let v = vm.pop_f32()?.to_bits() as i32;
            vm.push_val(Val::I32(v))?;
        }
        Instruction::I64ReinterpretF64 => {
            let v = vm.pop_f64()?.to_bits() as i64;
            vm.push_val(Val::I64(v))?;
        }
        Instruction::F32ReinterpretI32 => {
            let v = f32::from_bits(vm.pop_i32()? as u32);
            vm.push_val(Val::F32(v))?;
        }
        Instruction::F64ReinterpretI64 => {
            let v = f64::from_bits(vm.pop_i64()? as u64);
            vm.push_val(Val::F64(v))?;
        }
        Instruction::I32Extend8S => un_i32(vm, |a| i32::from(a as i8))?,
        Instruction::I32Extend16S => un_i32(vm, |a| i32::from(a as i16))?,
        Instruction::I64Extend8S => un_i64(vm, |a| i64::from(a as i8))?,
        Instruction::I64Extend16S => un_i64(vm, |a| i64::from(a as i16))?,
        Instruction::I64Extend32S => un_i64(vm, |a| i64::from(a as i32))?,

        // Non-trapping saturating float-to-int
        Instruction::I32TruncSatF32S => {
            let v = float::i32_trunc_sat_f32_s(vm.pop_f32()?);
            vm.push_val(Val::I32(v))?;
        }
        Instruction::I32TruncSatF32U => {
            let v = float::i32_trunc_sat_f32_u(vm.pop_f32()?);
            vm.push_val(Val::I32(v))?;
        }
        Instruction::I32TruncSatF64S => {
            let v = float::i32_trunc_sat_f64_s(vm.pop_f64()?);
            vm.push_val(Val::I32(v))?;
        }
        Instruction::I32TruncSatF64U => {
            let v = float::i32_trunc_sat_f64_u(vm.pop_f64()?);
            vm.push_val(Val::I32(v))?;
        }
        Instruction::I64TruncSatF32S => {
            let v = float::i64_trunc_sat_f32_s(vm.pop_f32()?);
            vm.push_val(Val::I64(v))?;
        }
        Instruction::I64TruncSatF32U => {
            let v = float::i64_trunc_sat_f32_u(vm.pop_f32()?);
            vm.push_val(Val::I64(v))?;
        }
        Instruction::I64TruncSatF64S => {
            let v = float::i64_trunc_sat_f64_s(vm.pop_f64()?);
            vm.push_val(Val::I64(v))?;
        }
        Instruction::I64TruncSatF64U => {
            let v = float::i64_trunc_sat_f64_u(vm.pop_f64()?);
            vm.push_val(Val::I64(v))?;
        }
        _ => return Err(Trap::HostError("internal error: unexpected op in exec_numeric_op".to_owned())),
    }
    Ok(())
}

#[inline]
fn un_i32(vm: &mut Instance, f: fn(i32) -> i32) -> Result<(), Trap> {
    let a = vm.pop_i32()?;
    vm.push_val(Val::I32(f(a)))
}

#[inline]
fn bin_i32(vm: &mut Instance, f: fn(i32, i32) -> i32) -> Result<(), Trap> {
    let b = vm.pop_i32()?;
    let a = vm.pop_i32()?;
    vm.push_val(Val::I32(f(a, b)))
}

#[inline]
fn bin_i32_cmp(vm: &mut Instance, f: fn(i32, i32) -> bool) -> Result<(), Trap> {
    let b = vm.pop_i32()?;
    let a = vm.pop_i32()?;
    vm.push_val(Val::I32(i32::from(f(a, b))))
}

#[inline]
fn un_i64(vm: &mut Instance, f: fn(i64) -> i64) -> Result<(), Trap> {
    let a = vm.pop_i64()?;
    vm.push_val(Val::I64(f(a)))
}

#[inline]
fn bin_i64(vm: &mut Instance, f: fn(i64, i64) -> i64) -> Result<(), Trap> {
    let b = vm.pop_i64()?;
    let a = vm.pop_i64()?;
    vm.push_val(Val::I64(f(a, b)))
}

#[inline]
fn bin_i64_cmp(vm: &mut Instance, f: fn(i64, i64) -> bool) -> Result<(), Trap> {
    let b = vm.pop_i64()?;
    let a = vm.pop_i64()?;
    vm.push_val(Val::I32(i32::from(f(a, b))))
}

#[inline]
fn un_f32(vm: &mut Instance, f: fn(f32) -> f32) -> Result<(), Trap> {
    let a = vm.pop_f32()?;
    vm.push_val(Val::F32(f(a)))
}

#[inline]
fn bin_f32(vm: &mut Instance, f: fn(f32, f32) -> f32) -> Result<(), Trap> {
    let b = vm.pop_f32()?;
    let a = vm.pop_f32()?;
    vm.push_val(Val::F32(f(a, b)))
}

#[inline]
fn bin_f32_cmp(vm: &mut Instance, f: fn(f32, f32) -> bool) -> Result<(), Trap> {
    let b = vm.pop_f32()?;
    let a = vm.pop_f32()?;
    vm.push_val(Val::I32(i32::from(f(a, b))))
}

#[inline]
fn un_f64(vm: &mut Instance, f: fn(f64) -> f64) -> Result<(), Trap> {
    let a = vm.pop_f64()?;
    vm.push_val(Val::F64(f(a)))
}

#[inline]
fn bin_f64(vm: &mut Instance, f: fn(f64, f64) -> f64) -> Result<(), Trap> {
    let b = vm.pop_f64()?;
    let a = vm.pop_f64()?;
    vm.push_val(Val::F64(f(a, b)))
}

#[inline]
fn bin_f64_cmp(vm: &mut Instance, f: fn(f64, f64) -> bool) -> Result<(), Trap> {
    let b = vm.pop_f64()?;
    let a = vm.pop_f64()?;
    vm.push_val(Val::I32(i32::from(f(a, b))))
}
