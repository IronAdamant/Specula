//! Comprehensive unit and end-to-end Rust -> `.wasm` tests for `specula-wasm`.

use crate::bridge::{WasmConfig, WasmHandler, WasmModule};
use crate::error::Trap;
use crate::exec::{ExecConfig, HostImports, Instance, NoHost};
use crate::float::{self, CANON_NAN_F32_BITS, CANON_NAN_F64_BITS};
use crate::module::{Module, Val, ValType, MAX_MEMORY_PAGES};
use crate::test_builder::{push_section, push_u32, Code, WasmBuilder};
use specula_sdk::abi::{entry, status};
use specula_sdk::Value as SdkValue;
use std::collections::BTreeMap;
use std::sync::Arc;

fn run_single(params: &[ValType], results: &[ValType], locals: Vec<(u32, ValType)>, body: Vec<u8>, args: &[Val]) -> Result<Vec<Val>, Trap> {
    let mut b = WasmBuilder::new();
    let ty = b.add_type(params, results);
    let f = b.add_func(ty, locals, body);
    b.export_func("f", f);
    let m = Arc::new(Module::from_bytes(&b.finish()).expect("valid test module"));
    let mut inst = Instance::instantiate(m, ExecConfig::default(), &HostImports::default()).expect("instantiate");
    inst.call_export("f", args, 1_000_000, &mut NoHost)
}

// ---------------------------------------------------------------------------
// 1. Decode & Validation Rejections

#[test]
fn rejects_bad_magic_and_version_and_truncation() {
    assert_eq!(Module::from_bytes(b"BAD!\x01\x00\x00\x00").unwrap_err().code, "bad_magic");
    assert_eq!(Module::from_bytes(b"\0asm\x02\x00\x00\x00").unwrap_err().code, "bad_version");
    assert_eq!(Module::from_bytes(b"\0as").unwrap_err().code, "truncated");
    // Truncated LEB128 in section size
    let err = Module::from_bytes(b"\0asm\x01\x00\x00\x00\x01\x80").unwrap_err();
    assert_eq!(err.code, "truncated");
    // Overlong u32 LEB128 (6 continuation bytes)
    let err = Module::from_bytes(b"\0asm\x01\x00\x00\x00\x01\x80\x80\x80\x80\x80\x00").unwrap_err();
    assert_eq!(err.code, "invalid_leb128");
    // Non-zero padding bits in 5th byte of u32 LEB128 (0x10 has bit 4 set)
    let err = Module::from_bytes(b"\0asm\x01\x00\x00\x00\x01\x80\x80\x80\x80\x10").unwrap_err();
    assert_eq!(err.code, "invalid_leb128");
}

#[test]
fn rejects_section_order_and_duplicate_sections() {
    let mut raw = b"\0asm\x01\x00\x00\x00".to_vec();
    push_section(&mut raw, 3, &[0]); // Function before Type
    push_section(&mut raw, 1, &[0]); // Type after Function -> out of order
    assert_eq!(Module::from_bytes(&raw).unwrap_err().code, "bad_section_order");

    let mut dup = b"\0asm\x01\x00\x00\x00".to_vec();
    push_section(&mut dup, 1, &[0]);
    push_section(&mut dup, 1, &[0]);
    assert_eq!(Module::from_bytes(&dup).unwrap_err().code, "bad_section_order");
}

#[test]
fn rejects_bad_utf8_and_resource_caps() {
    let mut bad_utf8 = b"\0asm\x01\x00\x00\x00".to_vec();
    // Custom section with invalid UTF-8 name [0xFF, 0xFE]
    push_section(&mut bad_utf8, 0, &[2, 0xFF, 0xFE]);
    assert_eq!(Module::from_bytes(&bad_utf8).unwrap_err().code, "bad_utf8");

    // Memory exceeding MAX_MEMORY_PAGES rejected BEFORE allocation
    let mut b = WasmBuilder::new();
    b.add_memory(MAX_MEMORY_PAGES + 1, None);
    assert_eq!(Module::from_bytes(&b.finish()).unwrap_err().code, "limit_exceeded");

    // Type section claiming 5000 types (> MAX_TYPES = 4096) rejected BEFORE allocation
    let mut raw = b"\0asm\x01\x00\x00\x00".to_vec();
    let mut payload = Vec::new();
    push_u32(&mut payload, 5000);
    push_section(&mut raw, 1, &payload);
    assert_eq!(Module::from_bytes(&raw).unwrap_err().code, "limit_exceeded");
}

#[test]
fn rejects_type_mismatch_stack_underflow_and_unreachable_mismatch() {
    // Returning i64 from () -> i32
    let mut b = WasmBuilder::new();
    let ty = b.add_type(&[], &[ValType::I32]);
    b.add_func(ty, vec![], Code::new().i64_const(7).finish());
    assert_eq!(Module::from_bytes(&b.finish()).unwrap_err().code, "type_mismatch");

    // Operand stack underflow
    let mut b = WasmBuilder::new();
    let ty = b.add_type(&[], &[ValType::I32]);
    b.add_func(ty, vec![], Code::new().op(0x6A).finish()); // i32.add with empty stack
    assert_eq!(Module::from_bytes(&b.finish()).unwrap_err().code, "type_mismatch");

    // Valid unreachable polymorphism: unreachable; i32.add; end -> valid for () -> i32
    let mut b = WasmBuilder::new();
    let ty = b.add_type(&[], &[ValType::I32]);
    b.add_func(ty, vec![], Code::new().op(0x00).op(0x6A).finish());
    assert!(Module::from_bytes(&b.finish()).is_ok());

    // Invalid concrete type after unreachable: unreachable; i64.const 1; i32.add; end -> MUST fail!
    let mut b = WasmBuilder::new();
    let ty = b.add_type(&[], &[ValType::I32]);
    b.add_func(ty, vec![], Code::new().op(0x00).i64_const(1).op(0x6A).finish());
    assert_eq!(Module::from_bytes(&b.finish()).unwrap_err().code, "type_mismatch");

    // `if` without `else` producing a value MUST fail!
    let mut b = WasmBuilder::new();
    let ty = b.add_type(&[], &[ValType::I32]);
    b.add_func(ty, vec![], Code::new().i32_const(1).op(0x04).op(0x7F).i32_const(9).end().finish());
    assert_eq!(Module::from_bytes(&b.finish()).unwrap_err().code, "type_mismatch");
}

#[test]
fn rejects_immutable_global_set_and_bad_data_count_and_bad_alignment() {
    // global.set on immutable global
    let mut b = WasmBuilder::new();
    b.add_global(ValType::I32, false, Code::new().i32_const(5).finish());
    let ty = b.add_type(&[], &[]);
    b.add_func(ty, vec![], Code::new().i32_const(6).op(0x24).u32(0).finish());
    assert_eq!(Module::from_bytes(&b.finish()).unwrap_err().code, "immutable_global");

    // DataCount mismatch
    let mut b = WasmBuilder::new();
    b.add_memory(1, None);
    b.add_passive_data(vec![1, 2, 3]);
    b.set_data_count(2);
    assert_eq!(Module::from_bytes(&b.finish()).unwrap_err().code, "data_count_mismatch");

    // memory.init without DataCount section
    let mut b = WasmBuilder::new();
    b.add_memory(1, None);
    b.add_passive_data(vec![1, 2, 3]);
    let ty = b.add_type(&[], &[]);
    b.add_func(
        ty,
        vec![],
        Code::new().i32_const(0).i32_const(0).i32_const(1).fc(8).u32(0).op(0x00).finish(),
    );
    assert_eq!(Module::from_bytes(&b.finish()).unwrap_err().code, "missing_data_count");

    // Alignment 2^3 (8) on i32.load (natural 4) rejected
    let mut b = WasmBuilder::new();
    b.add_memory(1, None);
    let ty = b.add_type(&[], &[ValType::I32]);
    b.add_func(ty, vec![], Code::new().i32_const(0).op(0x28).memarg(3, 0).finish());
    assert_eq!(Module::from_bytes(&b.finish()).unwrap_err().code, "invalid_alignment");
}

#[test]
fn wasm_module_rejects_unknown_imports_and_missing_exports() {
    let mut b = WasmBuilder::new();
    let t = b.add_type(&[], &[]);
    b.import_func("env", "steal_secrets", t);
    b.add_memory(1, None);
    b.export_memory("memory", 0);
    assert_eq!(WasmModule::from_bytes(&b.finish()).err().unwrap().code, "forbidden_import");

    // Allowed module name "specula" but unknown function name
    let mut b = WasmBuilder::new();
    let t = b.add_type(&[], &[]);
    b.import_func("specula", "read_disk", t);
    b.add_memory(1, None);
    b.export_memory("memory", 0);
    assert_eq!(WasmModule::from_bytes(&b.finish()).err().unwrap().code, "forbidden_import");

    // Missing required exports
    let mut b = WasmBuilder::new();
    b.add_memory(1, None);
    b.export_memory("memory", 0);
    assert_eq!(WasmModule::from_bytes(&b.finish()).err().unwrap().code, "missing_export");
}

// ---------------------------------------------------------------------------
// 2. Integer, Sign-Extension, Control Flow, Indirect Calls, Memory, Bulk Memory

#[test]
fn integer_ops_and_traps() {
    // i32.div_s(MIN, -1) -> IntegerOverflow
    let res = run_single(&[ValType::I32, ValType::I32], &[ValType::I32], vec![], Code::new().op(0x20).u32(0).op(0x20).u32(1).op(0x6D).finish(), &[Val::I32(i32::MIN), Val::I32(-1)]);
    assert_eq!(res.unwrap_err(), Trap::IntegerOverflow);

    // i32.div_s(10, 0) -> IntegerDivideByZero
    let res = run_single(&[ValType::I32, ValType::I32], &[ValType::I32], vec![], Code::new().op(0x20).u32(0).op(0x20).u32(1).op(0x6D).finish(), &[Val::I32(10), Val::I32(0)]);
    assert_eq!(res.unwrap_err(), Trap::IntegerDivideByZero);

    // i32.rem_s(MIN, -1) -> 0 (NOT a trap!)
    let res = run_single(&[ValType::I32, ValType::I32], &[ValType::I32], vec![], Code::new().op(0x20).u32(0).op(0x20).u32(1).op(0x6F).finish(), &[Val::I32(i32::MIN), Val::I32(-1)]).unwrap();
    assert_eq!(res[0].as_i32(), Some(0));

    // i64.div_s(MIN, -1) -> IntegerOverflow; i64.rem_s(MIN, -1) -> 0
    let res = run_single(&[ValType::I64, ValType::I64], &[ValType::I64], vec![], Code::new().op(0x20).u32(0).op(0x20).u32(1).op(0x7F).finish(), &[Val::I64(i64::MIN), Val::I64(-1)]);
    assert_eq!(res.unwrap_err(), Trap::IntegerOverflow);
    let res = run_single(&[ValType::I64, ValType::I64], &[ValType::I64], vec![], Code::new().op(0x20).u32(0).op(0x20).u32(1).op(0x81).finish(), &[Val::I64(i64::MIN), Val::I64(-1)]).unwrap();
    assert_eq!(res[0].as_i64(), Some(0));

    // Sign-extension ops (0xC0..0xC4)
    let r = run_single(&[ValType::I32], &[ValType::I32], vec![], Code::new().op(0x20).u32(0).op(0xC0).finish(), &[Val::I32(0x80)]).unwrap();
    assert_eq!(r[0].as_i32(), Some(-128));
    let r = run_single(&[ValType::I32], &[ValType::I32], vec![], Code::new().op(0x20).u32(0).op(0xC1).finish(), &[Val::I32(0x8000)]).unwrap();
    assert_eq!(r[0].as_i32(), Some(-32768));
    let r = run_single(&[ValType::I64], &[ValType::I64], vec![], Code::new().op(0x20).u32(0).op(0xC2).finish(), &[Val::I64(0xFF)]).unwrap();
    assert_eq!(r[0].as_i64(), Some(-1));
    let r = run_single(&[ValType::I64], &[ValType::I64], vec![], Code::new().op(0x20).u32(0).op(0xC3).finish(), &[Val::I64(0x8001)]).unwrap();
    assert_eq!(r[0].as_i64(), Some(-32767));
    let r = run_single(&[ValType::I64], &[ValType::I64], vec![], Code::new().op(0x20).u32(0).op(0xC4).finish(), &[Val::I64(0x8000_0000)]).unwrap();
    assert_eq!(r[0].as_i64(), Some(i64::from(i32::MIN)));

    // Bit ops: clz, ctz, popcnt, rotl, rotr
    let r = run_single(&[ValType::I32], &[ValType::I32], vec![], Code::new().op(0x20).u32(0).op(0x67).finish(), &[Val::I32(1)]).unwrap();
    assert_eq!(r[0].as_i32(), Some(31));
    let r = run_single(&[ValType::I32], &[ValType::I32], vec![], Code::new().op(0x20).u32(0).op(0x68).finish(), &[Val::I32(16)]).unwrap();
    assert_eq!(r[0].as_i32(), Some(4));
    let r = run_single(&[ValType::I32], &[ValType::I32], vec![], Code::new().op(0x20).u32(0).op(0x69).finish(), &[Val::I32(0b101101)]).unwrap();
    assert_eq!(r[0].as_i32(), Some(4));
    let r = run_single(&[ValType::I32, ValType::I32], &[ValType::I32], vec![], Code::new().op(0x20).u32(0).op(0x20).u32(1).op(0x77).finish(), &[Val::I32(0x1234_5678u32 as i32), Val::I32(4)]).unwrap();
    assert_eq!(r[0].as_i32(), Some(0x2345_6781u32 as i32));
}

#[test]
fn control_flow_loops_br_table_multivalue_and_indirect_calls() {
    // Loop computing sum 1..=n
    let body = Code::new()
        .op(0x02).op(0x40) // block
          .op(0x03).op(0x40) // loop
            .op(0x20).u32(0).op(0x45).op(0x0D).u32(1) // if n == 0: br 1
            .op(0x20).u32(1).op(0x20).u32(0).op(0x6A).op(0x21).u32(1) // acc += n
            .op(0x20).u32(0).i32_const(1).op(0x6B).op(0x21).u32(0) // n -= 1
            .op(0x0C).u32(0) // br 0
          .end()
        .end()
        .op(0x20).u32(1)
        .finish();
    let res = run_single(&[ValType::I32], &[ValType::I32], vec![(1, ValType::I32)], body, &[Val::I32(100)]).unwrap();
    assert_eq!(res[0].as_i32(), Some(5050));

    // br_table dispatch
    let body = Code::new()
        .op(0x02).op(0x7F) // outer (result i32)
          .op(0x02).op(0x40) // case 1
            .op(0x02).op(0x40) // case 0
              .op(0x20).u32(0)
              .op(0x0E).u32(2).u32(0).u32(1).u32(2) // targets [0, 1], default 2 (wait: default 2 expects i32!)
            .end()
            .i32_const(100).op(0x0C).u32(1)
          .end()
          .i32_const(200).op(0x0C).u32(0)
        .end()
        .finish();
    // Wait: in the br_table above, target 2 (outer) has result i32 while targets 0 and 1 are empty -> should fail validation!
    let mut bad = WasmBuilder::new();
    let ty = bad.add_type(&[ValType::I32], &[ValType::I32]);
    bad.add_func(ty, vec![], body);
    assert_eq!(Module::from_bytes(&bad.finish()).unwrap_err().code, "type_mismatch");

    // Valid br_table with uniform empty targets
    let body = Code::new()
        .op(0x02).op(0x40) // default
          .op(0x02).op(0x40) // case 1
            .op(0x02).op(0x40) // case 0
              .op(0x20).u32(0)
              .op(0x0E).u32(2).u32(0).u32(1).u32(2)
            .end()
            .i32_const(100).op(0x0F) // return 100
          .end()
          .i32_const(200).op(0x0F) // return 200
        .end()
        .i32_const(300)
        .finish();
    assert_eq!(run_single(&[ValType::I32], &[ValType::I32], vec![], body.clone(), &[Val::I32(0)]).unwrap()[0].as_i32(), Some(100));
    assert_eq!(run_single(&[ValType::I32], &[ValType::I32], vec![], body.clone(), &[Val::I32(1)]).unwrap()[0].as_i32(), Some(200));
    assert_eq!(run_single(&[ValType::I32], &[ValType::I32], vec![], body, &[Val::I32(99)]).unwrap()[0].as_i32(), Some(300));

    // Multi-value function (i32, i32) -> (i32, i32) swap
    let r = run_single(
        &[ValType::I32, ValType::I32],
        &[ValType::I32, ValType::I32],
        vec![],
        Code::new().op(0x20).u32(1).op(0x20).u32(0).finish(),
        &[Val::I32(11), Val::I32(22)],
    ).unwrap();
    assert_eq!((r[0].as_i32(), r[1].as_i32()), (Some(22), Some(11)));

    // call_indirect: valid, uninitialized, out of bounds, type mismatch
    let mut b = WasmBuilder::new();
    let t_i32 = b.add_type(&[ValType::I32], &[ValType::I32]);
    let t_i64 = b.add_type(&[ValType::I64], &[ValType::I64]);
    let t_disp = b.add_type(&[ValType::I32, ValType::I32], &[ValType::I32]);
    let f_double = b.add_func(t_i32, vec![], Code::new().op(0x20).u32(0).i32_const(2).op(0x6C).finish());
    let f_other = b.add_func(t_i64, vec![], Code::new().op(0x20).u32(0).finish());
    let f_disp = b.add_func(
        t_disp,
        vec![],
        Code::new().op(0x20).u32(0).op(0x20).u32(1).op(0x11).u32(t_i32).u32(0).finish(),
    );
    b.add_table(4, Some(4));
    b.add_active_elem(0, vec![f_double, f_other]); // slot 2 & 3 left uninitialized
    b.export_func("disp", f_disp);
    let m = Arc::new(Module::from_bytes(&b.finish()).unwrap());
    let mut inst = Instance::instantiate(m, ExecConfig::default(), &HostImports::default()).unwrap();
    assert_eq!(inst.call_export("disp", &[Val::I32(21), Val::I32(0)], 10_000, &mut NoHost).unwrap()[0].as_i32(), Some(42));
    assert_eq!(inst.call_export("disp", &[Val::I32(21), Val::I32(1)], 10_000, &mut NoHost).unwrap_err(), Trap::IndirectCallTypeMismatch);
    assert_eq!(inst.call_export("disp", &[Val::I32(21), Val::I32(2)], 10_000, &mut NoHost).unwrap_err(), Trap::UninitializedElement);
    assert_eq!(inst.call_export("disp", &[Val::I32(21), Val::I32(9)], 10_000, &mut NoHost).unwrap_err(), Trap::UndefinedElement);
}

#[test]
fn memory_ops_wraparound_oob_grow_cap_and_bulk_memory() {
    let mut b = WasmBuilder::new();
    b.add_memory(1, Some(3));
    b.add_active_data(16, vec![0x80, 0xFF, 0x34, 0x12]);
    b.add_passive_data(b"SPECULA!".to_vec());
    b.enable_data_count();

    let t_load = b.add_type(&[ValType::I32], &[ValType::I32]);
    let t_grow = b.add_type(&[ValType::I32], &[ValType::I32]);
    let t_void = b.add_type(&[], &[]);

    // Load at base + offset 1 (for wraparound test: base = u32::MAX, offset = 1)
    let f_wrap = b.add_func(t_load, vec![], Code::new().op(0x20).u32(0).op(0x28).memarg(2, 1).finish());
    // Subword signed/unsigned loads at active data offset 16
    let f_load8s = b.add_func(t_load, vec![], Code::new().op(0x20).u32(0).op(0x2C).memarg(0, 0).finish());
    let f_load8u = b.add_func(t_load, vec![], Code::new().op(0x20).u32(0).op(0x2D).memarg(0, 0).finish());
    let f_grow = b.add_func(t_grow, vec![], Code::new().op(0x20).u32(0).op(0x40).op(0x00).finish());
    // Bulk ops: memory.init passive seg 1 -> dst 100; memory.copy overlapping 100..108 -> 102; memory.fill 200..204 with 0xAB; data.drop 1
    let f_bulk = b.add_func(
        t_void,
        vec![],
        Code::new()
            .i32_const(100).i32_const(0).i32_const(8).fc(8).u32(1).op(0x00) // memory.init seg 1
            .i32_const(102).i32_const(100).i32_const(8).fc(10).op(0x00).op(0x00) // memory.copy overlap
            .i32_const(200).i32_const(0xAB).i32_const(4).fc(11).op(0x00) // memory.fill
            .fc(9).u32(1) // data.drop 1
            .finish(),
    );
    let f_init_after_drop = b.add_func(
        t_void,
        vec![],
        Code::new().i32_const(0).i32_const(0).i32_const(1).fc(8).u32(1).op(0x00).finish(),
    );

    b.export_func("wrap", f_wrap);
    b.export_func("load8s", f_load8s);
    b.export_func("load8u", f_load8u);
    b.export_func("grow", f_grow);
    b.export_func("bulk", f_bulk);
    b.export_func("init_after_drop", f_init_after_drop);

    let m = Arc::new(Module::from_bytes(&b.finish()).unwrap());
    let cfg = ExecConfig { max_memory_pages: 2, ..ExecConfig::default() };
    let mut inst = Instance::instantiate(m, cfg, &HostImports::default()).unwrap();

    // u32::MAX + 1 MUST trap MemoryOutOfBounds (never wrap to 0!)
    assert_eq!(inst.call_export("wrap", &[Val::I32(-1)], 10_000, &mut NoHost).unwrap_err(), Trap::MemoryOutOfBounds);

    // Subword loads from active data
    assert_eq!(inst.call_export("load8s", &[Val::I32(16)], 10_000, &mut NoHost).unwrap()[0].as_i32(), Some(-128));
    assert_eq!(inst.call_export("load8u", &[Val::I32(16)], 10_000, &mut NoHost).unwrap()[0].as_i32(), Some(0x80));

    // memory.grow: 1 -> 2 succeeds (returns old = 1), 2 -> 3 refused by config cap 2 (returns -1)
    assert_eq!(inst.call_export("grow", &[Val::I32(1)], 10_000, &mut NoHost).unwrap()[0].as_i32(), Some(1));
    assert_eq!(inst.memory_pages(), 2);
    assert_eq!(inst.call_export("grow", &[Val::I32(1)], 10_000, &mut NoHost).unwrap()[0].as_i32(), Some(-1));

    // Bulk memory ops
    inst.call_export("bulk", &[], 100_000, &mut NoHost).unwrap();
    assert_eq!(&inst.memory()[100..110], b"SPSPECULA!");
    assert_eq!(&inst.memory()[200..204], &[0xAB, 0xAB, 0xAB, 0xAB]);
    // Segment 1 was dropped, so memory.init with len 1 traps OOB
    assert_eq!(inst.call_export("init_after_drop", &[], 10_000, &mut NoHost).unwrap_err(), Trap::MemoryOutOfBounds);
}

// ---------------------------------------------------------------------------
// 3. Deterministic IEEE-754 Floats, Canonical NaNs, Rounding, Sqrt, Trunc-Sat

#[test]
fn deterministic_float_rounding_sqrt_minmax_and_canonical_nans() {
    // Canonical NaN on non-canonical NaN inputs and indeterminate ops
    let dirty_f32 = f32::from_bits(0x7fc1_2345);
    let dirty_f64 = f64::from_bits(0xfff8_0000_0000_9999);
    assert_eq!(float::f32_add(dirty_f32, 1.0).to_bits(), CANON_NAN_F32_BITS);
    assert_eq!(float::f32_div(0.0, 0.0).to_bits(), CANON_NAN_F32_BITS);
    assert_eq!(float::f32_sub(f32::INFINITY, f32::INFINITY).to_bits(), CANON_NAN_F32_BITS);
    assert_eq!(float::f32_sqrt(-1.0).to_bits(), CANON_NAN_F32_BITS);
    assert_eq!(float::f32_min(dirty_f32, 1.0).to_bits(), CANON_NAN_F32_BITS);
    assert_eq!(float::f32_max(1.0, dirty_f32).to_bits(), CANON_NAN_F32_BITS);
    assert_eq!(float::f32_demote_f64(dirty_f64).to_bits(), CANON_NAN_F32_BITS);

    assert_eq!(float::f64_add(dirty_f64, 1.0).to_bits(), CANON_NAN_F64_BITS);
    assert_eq!(float::f64_div(0.0, 0.0).to_bits(), CANON_NAN_F64_BITS);
    assert_eq!(float::f64_sqrt(-4.0).to_bits(), CANON_NAN_F64_BITS);
    assert_eq!(float::f64_min(1.0, dirty_f64).to_bits(), CANON_NAN_F64_BITS);
    assert_eq!(float::f64_max(dirty_f64, 1.0).to_bits(), CANON_NAN_F64_BITS);
    assert_eq!(float::f64_promote_f32(dirty_f32).to_bits(), CANON_NAN_F64_BITS);

    // Exact -0.0 vs +0.0 for min/max
    assert_eq!(float::f32_min(-0.0, 0.0).to_bits(), (-0.0f32).to_bits());
    assert_eq!(float::f32_min(0.0, -0.0).to_bits(), (-0.0f32).to_bits());
    assert_eq!(float::f32_max(-0.0, 0.0).to_bits(), 0.0f32.to_bits());
    assert_eq!(float::f32_max(0.0, -0.0).to_bits(), 0.0f32.to_bits());
    assert_eq!(float::f64_min(0.0, -0.0).to_bits(), (-0.0f64).to_bits());
    assert_eq!(float::f64_max(-0.0, 0.0).to_bits(), 0.0f64.to_bits());

    // Pure bit-exact rounding: floor, ceil, trunc, nearest (ties-to-even)
    assert_eq!(float::f32_floor(1.7), 1.0);
    assert_eq!(float::f32_floor(-1.2), -2.0);
    assert_eq!(float::f32_floor(-0.1), -1.0);
    assert_eq!(float::f32_ceil(0.1), 1.0);
    assert_eq!(float::f32_ceil(-0.5).to_bits(), (-0.0f32).to_bits());
    assert_eq!(float::f32_trunc(-1.9), -1.0);
    assert_eq!(float::f32_trunc(-0.5).to_bits(), (-0.0f32).to_bits());
    assert_eq!(float::f32_nearest(0.5).to_bits(), 0.0f32.to_bits());
    assert_eq!(float::f32_nearest(-0.5).to_bits(), (-0.0f32).to_bits());
    assert_eq!(float::f32_nearest(1.5), 2.0);
    assert_eq!(float::f32_nearest(2.5), 2.0);
    assert_eq!(float::f32_nearest(3.5), 4.0);
    assert_eq!(float::f32_nearest(-2.5), -2.0);
    assert_eq!(float::f32_nearest(-3.5), -4.0);

    assert_eq!(float::f64_floor(-1.25), -2.0);
    assert_eq!(float::f64_ceil(-0.25).to_bits(), (-0.0f64).to_bits());
    assert_eq!(float::f64_nearest(0.5).to_bits(), 0.0f64.to_bits());
    assert_eq!(float::f64_nearest(-0.5).to_bits(), (-0.0f64).to_bits());
    assert_eq!(float::f64_nearest(1.5), 2.0);
    assert_eq!(float::f64_nearest(2.5), 2.0);
    assert_eq!(float::f64_nearest(3.5), 4.0);

    // Pure bit-exact sqrt golden vectors
    assert_eq!(float::f32_sqrt(0.0).to_bits(), 0.0f32.to_bits());
    assert_eq!(float::f32_sqrt(-0.0).to_bits(), (-0.0f32).to_bits());
    assert_eq!(float::f32_sqrt(4.0).to_bits(), 2.0f32.to_bits());
    assert_eq!(float::f32_sqrt(2.0).to_bits(), 0x3fb5_04f3);
    assert_eq!(float::f32_sqrt(f32::INFINITY), f32::INFINITY);
    // Smallest positive subnormal f32 (2^-149) -> sqrt = sqrt(2) * 2^-75
    let sub32 = float::f32_sqrt(f32::from_bits(1));
    assert_eq!(sub32.to_bits(), 0x1a35_04f3);

    assert_eq!(float::f64_sqrt(0.0).to_bits(), 0.0f64.to_bits());
    assert_eq!(float::f64_sqrt(-0.0).to_bits(), (-0.0f64).to_bits());
    assert_eq!(float::f64_sqrt(9.0).to_bits(), 3.0f64.to_bits());
    assert_eq!(float::f64_sqrt(2.0).to_bits(), 0x3ff6_a09e_667f_3bcd);
    // Smallest positive subnormal f64 is 2^-1074 (even exp) -> exact 2^-537; 2^-1073 (odd exp) -> sqrt(2) * 2^-537
    assert_eq!(float::f64_sqrt(f64::from_bits(1)).to_bits(), 0x1e60_0000_0000_0000);
    assert_eq!(float::f64_sqrt(f64::from_bits(2)).to_bits(), 0x1e66_a09e_667f_3bcd);

    // Verify canonical NaN bit equality inside VM execution (non-canonical NaN literal -> arithmetic -> canonical NaN)
    let r = run_single(
        &[],
        &[ValType::F32],
        vec![],
        Code::new().f32_bits(0x7fc0_1234).f32_const(1.0).op(0x92).finish(),
        &[],
    )
    .unwrap();
    assert_eq!(r[0].as_f32().unwrap().to_bits(), CANON_NAN_F32_BITS);

    let r = run_single(
        &[],
        &[ValType::F64],
        vec![],
        Code::new().f64_bits(0xfff8_0000_0000_1234).f64_const(2.0).op(0xA0).finish(),
        &[],
    )
    .unwrap();
    assert_eq!(r[0].as_f64().unwrap().to_bits(), CANON_NAN_F64_BITS);

    // Trapping vs saturating float-to-int conversions via VM
    let r = run_single(&[ValType::F32], &[ValType::I32], vec![], Code::new().op(0x20).u32(0).op(0xA8).finish(), &[Val::F32(f32::NAN)]);
    assert_eq!(r.unwrap_err(), Trap::InvalidConversionToInteger);
    let r = run_single(&[ValType::F32], &[ValType::I32], vec![], Code::new().op(0x20).u32(0).op(0xA8).finish(), &[Val::F32(2147483648.0)]);
    assert_eq!(r.unwrap_err(), Trap::IntegerOverflow);
    // Saturating 0xFC 0x00..0x07
    let sat_body = Code::new().op(0x20).u32(0).fc(0).finish();
    assert_eq!(run_single(&[ValType::F32], &[ValType::I32], vec![], sat_body.clone(), &[Val::F32(f32::NAN)]).unwrap()[0].as_i32(), Some(0));
    assert_eq!(run_single(&[ValType::F32], &[ValType::I32], vec![], sat_body.clone(), &[Val::F32(f32::INFINITY)]).unwrap()[0].as_i32(), Some(i32::MAX));
    assert_eq!(run_single(&[ValType::F32], &[ValType::I32], vec![], sat_body, &[Val::F32(f32::NEG_INFINITY)]).unwrap()[0].as_i32(), Some(i32::MIN));
    // i64.trunc_sat_f64_u (0xFC 0x07)
    let sat64u = Code::new().op(0x20).u32(0).fc(7).finish();
    assert_eq!(run_single(&[ValType::F64], &[ValType::I64], vec![], sat64u.clone(), &[Val::F64(f64::INFINITY)]).unwrap()[0].as_i64(), Some(u64::MAX as i64));
    assert_eq!(run_single(&[ValType::F64], &[ValType::I64], vec![], sat64u, &[Val::F64(-5.0)]).unwrap()[0].as_i64(), Some(0));
}

#[test]
fn start_function_globals_select_and_recursion() {
    let mut b = WasmBuilder::new();
    b.import_global("env", "seed", ValType::I32, false);
    // Defined mutable global initialized from imported immutable global 0
    b.add_global(ValType::I32, true, Code::new().op(0x23).u32(0).finish());
    let t_void = b.add_type(&[], &[]);
    let t_i32 = b.add_type(&[ValType::I32], &[ValType::I32]);
    let t_get = b.add_type(&[], &[ValType::I32]);
    // start adds 10 to global 1
    let f_start = b.add_func(
        t_void,
        vec![],
        Code::new().op(0x23).u32(1).i32_const(10).op(0x6A).op(0x24).u32(1).finish(),
    );
    let f_get = b.add_func(t_get, vec![], Code::new().op(0x23).u32(1).finish());
    // Recursive Fibonacci using typed select (0x1C) and if/else
    let f_fib = b.add_func(
        t_i32,
        vec![],
        Code::new()
            .op(0x20).u32(0).i32_const(1).op(0x4C) // n <= 1
            .op(0x04).op(0x7F)
              .op(0x20).u32(0)
            .op(0x05)
              .op(0x20).u32(0).i32_const(1).op(0x6B).op(0x10).u32(2) // fib(n - 1)
              .op(0x20).u32(0).i32_const(2).op(0x6B).op(0x10).u32(2) // fib(n - 2)
              .op(0x6A)
            .end()
            .finish(),
    );
    let f_sel = b.add_func(
        t_i32,
        vec![],
        Code::new()
            .i32_const(77)
            .i32_const(88)
            .op(0x20).u32(0)
            .op(0x1C).u32(1).op(0x7F) // typed select i32
            .finish(),
    );
    b.set_start(f_start);
    b.export_func("get", f_get);
    b.export_func("fib", f_fib);
    b.export_func("sel", f_sel);

    let m = Arc::new(Module::from_bytes(&b.finish()).unwrap());
    let imports = HostImports::default().with_global("env", "seed", Val::I32(32));
    let mut inst = Instance::instantiate(m, ExecConfig::default(), &imports).unwrap();
    assert_eq!(inst.call_export("get", &[], 10_000, &mut NoHost).unwrap()[0].as_i32(), Some(42));
    assert_eq!(inst.call_export("fib", &[Val::I32(10)], 100_000, &mut NoHost).unwrap()[0].as_i32(), Some(55));
    assert_eq!(inst.call_export("sel", &[Val::I32(1)], 10_000, &mut NoHost).unwrap()[0].as_i32(), Some(77));
    assert_eq!(inst.call_export("sel", &[Val::I32(0)], 10_000, &mut NoHost).unwrap()[0].as_i32(), Some(88));
}

#[test]
fn wasm_module_abi_mismatch_and_out_of_fuel_recovery() {
    // Module reporting wrong ABI version 99 -> rejected at load time
    let mut b = WasmBuilder::new();
    let t_ver = b.add_type(&[], &[ValType::I32]);
    let t_alloc = b.add_type(&[ValType::I32], &[ValType::I32]);
    let t_dealloc = b.add_type(&[ValType::I32, ValType::I32], &[]);
    let t_call = b.add_type(&[ValType::I32, ValType::I32, ValType::I32], &[ValType::I32]);
    b.add_memory(1, None);
    let f_ver = b.add_func(t_ver, vec![], Code::new().i32_const(99).finish());
    let f_alloc = b.add_func(t_alloc, vec![], Code::new().i32_const(64).finish());
    let f_dealloc = b.add_func(t_dealloc, vec![], Code::new().finish());
    let f_call = b.add_func(t_call, vec![], Code::new().i32_const(0).finish());
    b.export_memory("memory", 0);
    b.export_func("specula_wasm_abi_version", f_ver);
    b.export_func("specula_wasm_alloc", f_alloc);
    b.export_func("specula_wasm_dealloc", f_dealloc);
    b.export_func("specula_wasm_call", f_call);
    assert_eq!(WasmModule::from_bytes(&b.finish()).err().unwrap().code, "abi_mismatch");

    // Module that spins forever when entry == 99, returns OK otherwise
    let mut b = WasmBuilder::new();
    let t_ver = b.add_type(&[], &[ValType::I32]);
    let t_alloc = b.add_type(&[ValType::I32], &[ValType::I32]);
    let t_dealloc = b.add_type(&[ValType::I32, ValType::I32], &[]);
    let t_call = b.add_type(&[ValType::I32, ValType::I32, ValType::I32], &[ValType::I32]);
    b.add_memory(1, None);
    let f_ver = b.add_func(t_ver, vec![], Code::new().i32_const(specula_sdk::abi::ABI_VERSION as i32).finish());
    let f_alloc = b.add_func(t_alloc, vec![], Code::new().i32_const(64).finish());
    let f_dealloc = b.add_func(t_dealloc, vec![], Code::new().finish());
    let f_call = b.add_func(
        t_call,
        vec![],
        Code::new()
            .op(0x20).u32(0).i32_const(99).op(0x46) // entry == 99
            .op(0x04).op(0x40)
              .op(0x03).op(0x40).op(0x0C).u32(0).end() // infinite loop
            .end()
            .i32_const(0)
            .finish(),
    );
    b.export_memory("memory", 0);
    b.export_func("specula_wasm_abi_version", f_ver);
    b.export_func("specula_wasm_alloc", f_alloc);
    b.export_func("specula_wasm_dealloc", f_dealloc);
    b.export_func("specula_wasm_call", f_call);
    let mut wm = WasmModule::from_bytes(&b.finish()).unwrap();
    let mut engine = MockEngine::new();
    let spin = wm.call(99, &SdkValue::Null, &mut engine, Some(200));
    assert_eq!(spin.status, status::ERROR);
    assert_eq!(spin.reply.get("code").and_then(SdkValue::as_str), Some("out_of_fuel"));
    assert_eq!(spin.fuel_used, 200);
    // Clean recovery on next call!
    let ok = wm.call(1, &SdkValue::Null, &mut engine, Some(200));
    assert!(ok.ok());
    wm.reset().unwrap();
}

#[test]
fn fuel_metering_and_call_stack_and_value_stack_caps() {
    // Infinite loop traps OutOfFuel deterministically
    let mut b = WasmBuilder::new();
    let ty = b.add_type(&[], &[]);
    let f = b.add_func(ty, vec![], Code::new().op(0x03).op(0x40).op(0x0C).u32(0).end().finish());
    b.export_func("spin", f);
    let m = Arc::new(Module::from_bytes(&b.finish()).unwrap());
    let mut inst = Instance::instantiate(m, ExecConfig::default(), &HostImports::default()).unwrap();
    assert_eq!(inst.call_export("spin", &[], 500, &mut NoHost).unwrap_err(), Trap::OutOfFuel);
    assert_eq!(inst.fuel_used(), 500);

    // Infinite recursion traps CallStackOverflow
    let mut b = WasmBuilder::new();
    let ty = b.add_type(&[], &[]);
    let f = b.add_func(ty, vec![], Code::new().op(0x10).u32(0).finish());
    b.export_func("rec", f);
    let m = Arc::new(Module::from_bytes(&b.finish()).unwrap());
    let cfg = ExecConfig { max_call_depth: 32, ..ExecConfig::default() };
    let mut inst = Instance::instantiate(m, cfg, &HostImports::default()).unwrap();
    assert_eq!(inst.call_export("rec", &[], 1_000_000, &mut NoHost).unwrap_err(), Trap::CallStackOverflow);

    // Value stack overflow cap
    let mut b = WasmBuilder::new();
    let ty = b.add_type(&[], &[]);
    let mut c = Code::new();
    for _ in 0..20 {
        c = c.i32_const(1);
    }
    for _ in 0..20 {
        c = c.op(0x1A);
    }
    let f = b.add_func(ty, vec![], c.finish());
    b.export_func("push", f);
    let m = Arc::new(Module::from_bytes(&b.finish()).unwrap());
    let cfg = ExecConfig { max_value_stack: 10, ..ExecConfig::default() };
    let mut inst = Instance::instantiate(m, cfg, &HostImports::default()).unwrap();
    assert_eq!(inst.call_export("push", &[], 10_000, &mut NoHost).unwrap_err(), Trap::ValueStackOverflow);
}

// ---------------------------------------------------------------------------
// 4. End-to-End Real Rust -> `wasm32-unknown-unknown` Module Test

struct MockEngine {
    state: BTreeMap<String, SdkValue>,
    spawned: Vec<SdkValue>,
    sets: Vec<(u64, SdkValue)>,
    rng_step: u32,
}

impl MockEngine {
    fn new() -> Self {
        Self { state: BTreeMap::new(), spawned: Vec::new(), sets: Vec::new(), rng_step: 1 }
    }
}

impl WasmHandler for MockEngine {
    fn request(&mut self, req: &SdkValue) -> Result<SdkValue, SdkValue> {
        match req.get("op").and_then(SdkValue::as_str).unwrap_or("") {
            "state_get" => {
                let k = req.get("key").and_then(SdkValue::as_str).unwrap_or("");
                Ok(self.state.get(k).cloned().unwrap_or(SdkValue::Null))
            }
            "state_set" => {
                let k = req.get("key").and_then(SdkValue::as_str).unwrap_or("").to_owned();
                let v = req.get("value").cloned().unwrap_or(SdkValue::Null);
                if v.is_null() {
                    self.state.remove(&k);
                } else {
                    self.state.insert(k, v);
                }
                Ok(SdkValue::Null)
            }
            "spawn" => {
                let spec = req.get("spec").cloned().unwrap_or(SdkValue::Null);
                self.spawned.push(spec);
                Ok(SdkValue::Int(self.spawned.len() as i64))
            }
            "find" => {
                let path = req.get("path").and_then(SdkValue::as_str).unwrap_or("");
                if path == "/hero" && !self.spawned.is_empty() {
                    Ok(SdkValue::Int(1))
                } else {
                    Ok(SdkValue::Null)
                }
            }
            "set" => {
                let id = req.get("id").and_then(SdkValue::as_u64).unwrap_or(0);
                let patch = req.get("patch").cloned().unwrap_or(SdkValue::Null);
                self.sets.push((id, patch));
                Ok(SdkValue::Int(self.sets.len() as i64))
            }
            "rng" => {
                let out = self.rng_step.wrapping_mul(2654435761);
                self.rng_step += 1;
                Ok(SdkValue::Int(i64::from(out)))
            }
            other => Err(SdkValue::map().with("code", "unknown_op").with("message", format!("unknown op {other}"))),
        }
    }
}

fn wasm32_target_installed() -> bool {
    let Ok(out) = std::process::Command::new("rustup")
        .args(["target", "list", "--installed"])
        .output()
    else {
        return false;
    };
    out.status.success()
        && String::from_utf8_lossy(&out.stdout)
            .lines()
            .any(|l| l.trim() == "wasm32-unknown-unknown")
}

#[test]
fn real_rustc_wasm_module_end_to_end() {
    if !wasm32_target_installed() {
        // Skip cleanly on machines without the wasm32-unknown-unknown target installed.
        return;
    }

    let sdk_path = std::path::Path::new(env!("CARGO_MANIFEST_DIR"))
        .join("../specula-sdk")
        .canonicalize()
        .expect("canonical sdk path");
    // Strip Windows extended verbatim prefix \\?\ so Cargo parses path cleanly on all hosts.
    let sdk_str = sdk_path.to_string_lossy();
    let sdk_clean = sdk_str.strip_prefix(r"\\?\").unwrap_or(&sdk_str).replace('\\', "/");

    let work = std::env::temp_dir().join(format!("specula-wasm-e2e-{}", std::process::id()));
    let _ = std::fs::remove_dir_all(&work);
    let src_dir = work.join("src");
    let target_dir = work.join("target");
    std::fs::create_dir_all(&src_dir).expect("create temp crate dir");

    let cargo_toml = format!(
        r#"[package]
name = "wasm_probe"
version = "0.1.0"
edition = "2021"

[lib]
crate-type = ["cdylib"]

[dependencies]
specula-sdk = {{ path = "{sdk_clean}" }}
"#
    );
    let lib_rs = r#"#![deny(unsafe_code)]

use specula_sdk::{dmath, Cx, HookDef, Module, ModuleInfo, Patch, SdkError, Spawn, Value, Vec3};

#[derive(Default)]
pub struct WasmProbe;

impl Module for WasmProbe {
    fn describe(&self) -> ModuleInfo {
        ModuleInfo {
            name: "wasm_probe",
            version: env!("CARGO_PKG_VERSION"),
            description: "End-to-end Rust wasm32 probe module",
            order: 10,
            actions: "",
            hooks: vec![
                HookDef { name: "echo", doc: "Echo args", args: "" },
                HookDef { name: "boom", doc: "Intentional panic", args: "" },
            ],
        }
    }

    fn start(&self, cx: &mut Cx) -> Result<(), SdkError> {
        let id = cx.spawn(Spawn::new("cube").name("hero").position(Vec3::new(0.0, 1.0, 0.0)))?;
        cx.set_state("hero_id", id.0)?;
        cx.set_state("ticks", 0i64)?;
        Ok(())
    }

    fn tick(&self, cx: &mut Cx) -> Result<(), SdkError> {
        let prev = cx.state("ticks")?.as_i64().unwrap_or(0);
        let next = prev + 1;
        cx.set_state("ticks", next)?;
        let roll = cx.random_u32("rolls")?;
        cx.set_state("last_roll", i64::from(roll))?;
        if let Some(id) = cx.find("/hero")? {
            let x = dmath::sin((cx.tick() as f32) * 0.25);
            cx.set(id, Patch::new().position(Vec3::new(x, 1.0, next as f32)))?;
        }
        Ok(())
    }

    fn hook(&self, _cx: &mut Cx, name: &str, args: &Value) -> Result<Value, SdkError> {
        match name {
            "echo" => Ok(Value::map().with("echoed", args.clone())),
            "boom" => panic!("deliberate wasm guest panic"),
            _ => Err(SdkError::new("unknown_hook", format!("no hook {name}"))),
        }
    }
}

specula_sdk::export_module!(WasmProbe);
"#;

    std::fs::write(work.join("Cargo.toml"), cargo_toml).expect("write Cargo.toml");
    std::fs::write(src_dir.join("lib.rs"), lib_rs).expect("write lib.rs");

    let build = std::process::Command::new("cargo")
        .args([
            "build",
            "--manifest-path",
            work.join("Cargo.toml").to_str().unwrap(),
            "--target",
            "wasm32-unknown-unknown",
            "--release",
            "--target-dir",
            target_dir.to_str().unwrap(),
        ])
        .env_remove("RUSTFLAGS")
        .output()
        .expect("invoke cargo build for wasm32");

    assert!(
        build.status.success(),
        "wasm32 cargo build failed:\nstdout:\n{}\nstderr:\n{}",
        String::from_utf8_lossy(&build.stdout),
        String::from_utf8_lossy(&build.stderr),
    );

    let wasm_path = target_dir.join("wasm32-unknown-unknown/release/wasm_probe.wasm");
    let wasm_bytes = std::fs::read(&wasm_path).expect("read compiled wasm_probe.wasm");
    let _ = std::fs::remove_dir_all(&work);

    let mut module = WasmModule::load(&wasm_bytes, WasmConfig::default()).expect("load compiled wasm module");
    let mut engine = MockEngine::new();

    // 1. DESCRIBE
    let desc = module.call(entry::DESCRIBE, &SdkValue::Null, &mut engine, None);
    assert!(desc.ok(), "describe failed: {desc:?}");
    assert_eq!(desc.reply.get("name").and_then(SdkValue::as_str), Some("wasm_probe"));
    assert_eq!(desc.reply.get("order").and_then(SdkValue::as_i64), Some(10));
    assert!(desc.fuel_used > 0);

    // 2. START
    let start_in = SdkValue::map().with("tick", 0i64).with("tick_hz", 60i64).with("reloaded", false).with("generation", 1i64);
    let start = module.call(entry::START, &start_in, &mut engine, None);
    assert!(start.ok(), "start failed: {start:?}");
    assert_eq!(start.requests, 3); // spawn + 2 set_state
    assert_eq!(engine.spawned.len(), 1);
    assert_eq!(engine.state.get("hero_id").and_then(SdkValue::as_i64), Some(1));

    // 3. TICK (twice)
    for t in 1..=2i64 {
        let tick_in = SdkValue::map().with("tick", t).with("tick_hz", 60i64);
        let tick = module.call(entry::TICK, &tick_in, &mut engine, None);
        assert!(tick.ok(), "tick {t} failed: {tick:?}");
        assert_eq!(tick.requests, 6); // state_get, state_set, rng, state_set, find, set
        assert_eq!(engine.state.get("ticks").and_then(SdkValue::as_i64), Some(t));
    }
    assert_eq!(engine.sets.len(), 2);

    // 4. HOOK("echo")
    let hook_in = SdkValue::map()
        .with("tick", 2i64)
        .with("tick_hz", 60i64)
        .with("hook", "echo")
        .with("args", SdkValue::map().with("hello", "wasm"));
    let echo = module.call(entry::HOOK, &hook_in, &mut engine, None);
    assert!(echo.ok(), "echo hook failed: {echo:?}");
    assert_eq!(
        echo.reply.get("echoed").and_then(|v| v.get("hello")).and_then(SdkValue::as_str),
        Some("wasm")
    );

    // 5. HOOK("boom") -> deliberate panic in guest traps cleanly as status::PANIC, host survives!
    let boom_in = SdkValue::map().with("tick", 2i64).with("tick_hz", 60i64).with("hook", "boom");
    let boom = module.call(entry::HOOK, &boom_in, &mut engine, None);
    assert_eq!(boom.status, status::PANIC, "expected panic trap outcome, got {boom:?}");
    assert_eq!(boom.reply.get("code").and_then(SdkValue::as_str), Some("panic"));

    // 6. Recovery: subsequent TICK after trapped panic runs cleanly on freshly re-instantiated VM!
    let tick3_in = SdkValue::map().with("tick", 3i64).with("tick_hz", 60i64);
    let tick3 = module.call(entry::TICK, &tick3_in, &mut engine, None);
    assert!(tick3.ok(), "tick after panic recovery failed: {tick3:?}");
    assert_eq!(engine.state.get("ticks").and_then(SdkValue::as_i64), Some(3));

    // 7. Determinism: fresh module instance produces bit-identical outcome & exact fuel_used!
    let mut module_b = WasmModule::load(&wasm_bytes, WasmConfig::default()).expect("second load");
    let mut engine_b = MockEngine::new();
    let desc_b = module_b.call(entry::DESCRIBE, &SdkValue::Null, &mut engine_b, None);
    assert_eq!(desc, desc_b);
    assert_eq!(module.build_hash(), module_b.build_hash());
}

// ---------------------------------------------------------------------------
// 5. Adversarial Hardening Regression Tests (C5, H1, H7, H8, L1)

#[test]
fn rem_s_min_minus_one_returns_zero_without_trapping() {
    let i32_rem = run_single(
        &[ValType::I32, ValType::I32],
        &[ValType::I32],
        vec![],
        Code::new().op(0x20).u32(0).op(0x20).u32(1).op(0x6F).finish(),
        &[Val::I32(i32::MIN), Val::I32(-1)],
    )
    .expect("i32.rem_s(MIN, -1) must not trap");
    assert_eq!(i32_rem[0].as_i32(), Some(0));

    let i64_rem = run_single(
        &[ValType::I64, ValType::I64],
        &[ValType::I64],
        vec![],
        Code::new().op(0x20).u32(0).op(0x20).u32(1).op(0x81).finish(),
        &[Val::I64(i64::MIN), Val::I64(-1)],
    )
    .expect("i64.rem_s(MIN, -1) must not trap");
    assert_eq!(i64_rem[0].as_i64(), Some(0));
}

#[test]
fn declarative_elem_flag_3_traps_undefined_element_and_local_groups_capped() {
    use crate::module::{ElemMode, MAX_LOCALS};

    // Craft a module with an element segment carrying flag 3 (declarative) and two functions:
    // - init1: table.init elem=0 table=0 dst=0 src=0 len=1 -> MUST trap UndefinedElement!
    // - init0: table.init elem=0 table=0 dst=0 src=0 len=0 -> valid no-op per Bulk Memory spec!
    let mut raw = b"\0asm\x01\x00\x00\x00".to_vec();
    // Type section (id 1): 1 type () -> ()
    push_section(&mut raw, 1, &[1, 0x60, 0, 0]);
    // Function section (id 3): 2 funcs of type 0
    push_section(&mut raw, 3, &[2, 0, 0]);
    // Table section (id 4): 1 funcref table min=4 max=4
    push_section(&mut raw, 4, &[1, 0x70, 0x01, 4, 4]);
    // Export section (id 7)
    let mut exps = Vec::new();
    push_u32(&mut exps, 2);
    push_u32(&mut exps, 5);
    exps.extend_from_slice(b"init1");
    exps.extend_from_slice(&[0x00, 0]);
    push_u32(&mut exps, 5);
    exps.extend_from_slice(b"init0");
    exps.extend_from_slice(&[0x00, 1]);
    push_section(&mut raw, 7, &exps);
    // Element section (id 9): 1 declarative segment (flags = 3, elemkind = 0x00, funcs = [0])
    push_section(&mut raw, 9, &[1, 3, 0x00, 1, 0]);
    // Code section (id 10)
    let body_init1 = Code::new()
        .i32_const(0)
        .i32_const(0)
        .i32_const(1)
        .fc(12)
        .u32(0)
        .u32(0)
        .finish();
    let body_init0 = Code::new()
        .i32_const(0)
        .i32_const(0)
        .i32_const(0)
        .fc(12)
        .u32(0)
        .u32(0)
        .finish();
    let mut code = Vec::new();
    push_u32(&mut code, 2);
    for b in [&body_init1, &body_init0] {
        let mut fb = vec![0x00]; // 0 local groups
        fb.extend_from_slice(b);
        push_u32(&mut code, fb.len() as u32);
        code.extend_from_slice(&fb);
    }
    push_section(&mut raw, 10, &code);

    let module = Arc::new(Module::from_bytes(&raw).expect("valid declarative elem module"));
    assert_eq!(module.elems.len(), 1);
    assert_eq!(module.elems[0].mode, ElemMode::Declarative);

    let mut inst = Instance::instantiate(module, ExecConfig::default(), &HostImports::default())
        .expect("instantiate declarative elem module");
    assert_eq!(
        inst.call_export("init1", &[], 10_000, &mut NoHost).unwrap_err(),
        Trap::UndefinedElement
    );
    inst.call_export("init0", &[], 10_000, &mut NoHost)
        .expect("zero-length table.init on dropped declarative segment is a valid no-op");

    // Crafted module claiming MAX_LOCALS + 1 zero-length local groups must be rejected immediately.
    let mut bomb = b"\0asm\x01\x00\x00\x00".to_vec();
    push_section(&mut bomb, 1, &[1, 0x60, 0, 0]);
    push_section(&mut bomb, 3, &[1, 0]);
    let mut fb = Vec::new();
    push_u32(&mut fb, (MAX_LOCALS + 1) as u32);
    fb.push(0x0B);
    let mut csec = Vec::new();
    push_u32(&mut csec, 1);
    push_u32(&mut csec, fb.len() as u32);
    csec.extend_from_slice(&fb);
    push_section(&mut bomb, 10, &csec);
    assert_eq!(Module::from_bytes(&bomb).unwrap_err().code, "limit_exceeded");
}

fn build_bridge_test_module(alloc_body: Vec<u8>, call_body: Vec<u8>, start_body: Option<Vec<u8>>) -> Vec<u8> {
    let mut b = WasmBuilder::new();
    let t_req = b.add_type(&[ValType::I32, ValType::I32, ValType::I32, ValType::I32], &[ValType::I32]);
    let t_reply = b.add_type(&[ValType::I32, ValType::I32], &[]);
    let t_ver = b.add_type(&[], &[ValType::I32]);
    let t_alloc = b.add_type(&[ValType::I32], &[ValType::I32]);
    let t_call = b.add_type(&[ValType::I32, ValType::I32, ValType::I32], &[ValType::I32]);
    let t_void = b.add_type(&[], &[]);

    let _f_req = b.import_func("specula", "host_request", t_req); // func 0
    let _f_reply = b.import_func("specula", "host_reply", t_reply); // func 1
    b.add_memory(1, Some(2));
    let f_ver = b.add_func(t_ver, vec![], Code::new().i32_const(specula_sdk::abi::ABI_VERSION as i32).finish()); // func 2
    let f_alloc = b.add_func(t_alloc, vec![], alloc_body); // func 3
    let f_dealloc = b.add_func(t_reply, vec![], Code::new().finish()); // func 4
    let f_call = b.add_func(t_call, vec![], call_body); // func 5
    if let Some(sb) = start_body {
        let f_start = b.add_func(t_void, vec![], sb);
        b.set_start(f_start);
    }
    b.export_memory("memory", 0);
    b.export_func("specula_wasm_abi_version", f_ver);
    b.export_func("specula_wasm_alloc", f_alloc);
    b.export_func("specula_wasm_dealloc", f_dealloc);
    b.export_func("specula_wasm_call", f_call);
    b.finish()
}

#[test]
fn reentrant_alloc_calling_host_request_traps_cleanly() {
    // Malicious `specula_wasm_alloc` invokes `specula::host_request` (func 0) re-entrantly!
    let evil_alloc = Code::new()
        .i32_const(0)
        .i32_const(0)
        .i32_const(512)
        .i32_const(516)
        .op(0x10)
        .u32(0) // call host_request
        .op(0x1A) // drop
        .i32_const(1024)
        .finish();
    // `specula_wasm_call` triggers one host_request whose non-empty error/answer invokes `alloc_fn`.
    let call_body = Code::new()
        .i32_const(0)
        .i32_const(0)
        .i32_const(512)
        .i32_const(516)
        .op(0x10)
        .u32(0)
        .op(0x1A)
        .i32_const(0)
        .finish();
    let bytes = build_bridge_test_module(evil_alloc, call_body, None);
    let mut wm = WasmModule::from_bytes(&bytes).expect("load reentrant alloc probe");
    let mut engine = MockEngine::new();
    let out = wm.call(entry::TICK, &SdkValue::Null, &mut engine, None);
    assert_eq!(out.status, status::ERROR);
    assert_eq!(out.requests, 1, "must trap on first re-entrant call without recursing");
    assert!(
        matches!(&out.trap, Some(Trap::HostError(m)) if m.contains("unexpected host import call")),
        "expected NoHost trap from re-entrant alloc, got {out:?}"
    );
}

#[test]
fn oversized_host_request_max_requests_and_start_fuel_cap_are_enforced() {
    let bump_alloc = Code::new().i32_const(1024).finish();

    // 1. Oversized host_request (`req_len = 512 > max_reply_bytes = 256`) traps before copying.
    let big_req_call = Code::new()
        .i32_const(0)
        .i32_const(512)
        .i32_const(128)
        .i32_const(132)
        .op(0x10)
        .u32(0)
        .op(0x1A)
        .i32_const(0)
        .finish();
    let cfg_small_reply = WasmConfig { max_reply_bytes: 256, ..WasmConfig::default() };
    let mut wm_big = WasmModule::load(
        &build_bridge_test_module(bump_alloc.clone(), big_req_call, None),
        cfg_small_reply,
    )
    .expect("load big_req module");
    let mut engine = MockEngine::new();
    let big_out = wm_big.call(entry::TICK, &SdkValue::Null, &mut engine, None);
    assert_eq!(big_out.status, status::ERROR);
    assert_eq!(big_out.reply.get("code").and_then(SdkValue::as_str), Some("request_too_large"));
    assert_eq!(big_out.trap, Some(Trap::HostError("request_too_large".to_owned())));

    // 2. Guest ignoring host_request errors in an infinite loop traps cleanly at max_requests.
    let spam_call = Code::new()
        .op(0x03)
        .op(0x40)
        .i32_const(0)
        .i32_const(0)
        .i32_const(128)
        .i32_const(132)
        .op(0x10)
        .u32(0)
        .op(0x1A)
        .op(0x0C)
        .u32(0)
        .end()
        .i32_const(0)
        .finish();
    let cfg_small_reqs = WasmConfig { max_requests: 5, ..WasmConfig::default() };
    let mut wm_spam = WasmModule::load(
        &build_bridge_test_module(bump_alloc.clone(), spam_call, None),
        cfg_small_reqs,
    )
    .expect("load spam module");
    let spam_out = wm_spam.call(entry::TICK, &SdkValue::Null, &mut engine, None);
    assert_eq!(spam_out.status, status::ERROR);
    assert_eq!(spam_out.requests, 6);
    assert_eq!(spam_out.reply.get("code").and_then(SdkValue::as_str), Some("too_many_requests"));
    assert_eq!(spam_out.trap, Some(Trap::HostError("too_many_requests".to_owned())));

    // 3. Heavy start function cannot bypass a caller's tighter `default_fuel` budget.
    let spin_start = Code::new().op(0x03).op(0x40).op(0x0C).u32(0).end().finish();
    let ok_call = Code::new().i32_const(0).finish();
    let start_bytes = build_bridge_test_module(bump_alloc, ok_call, Some(spin_start));
    let tight_cfg = WasmConfig { default_fuel: 50, ..WasmConfig::default() };
    let start_err = WasmModule::load(&start_bytes, tight_cfg).err().expect("start must trap OOF");
    assert_eq!(start_err.code, "start_trapped");
    assert!(start_err.message.contains("out of fuel"), "unexpected message: {start_err}");
}

#[test]
fn br_table_targets_charge_instruction_cap_and_reject_mismatched_types() {
    use crate::module::{MAX_BR_TABLE_TARGETS, MAX_INSTRUCTIONS};

    // 1. Smuggling > MAX_INSTRUCTIONS targets across multiple `br_table` instructions must fail
    //    decoding with `limit_exceeded` instead of slipping past as ~62 instructions.
    let mut b = WasmBuilder::new();
    let ty = b.add_type(&[], &[]);
    let tables_needed = (MAX_INSTRUCTIONS / MAX_BR_TABLE_TARGETS) + 2;
    let mut c = Code::new();
    for _ in 0..tables_needed {
        c = c.op(0x02).op(0x40); // block ()
        c = c.i32_const(0).op(0x0E).u32(MAX_BR_TABLE_TARGETS as u32);
        for _ in 0..MAX_BR_TABLE_TARGETS {
            c = c.u32(0);
        }
        c = c.u32(0); // default
        c = c.end();
    }
    let f = b.add_func(ty, vec![], c.finish());
    b.export_func("bomb", f);
    let err = Module::from_bytes(&b.finish()).unwrap_err();
    assert_eq!(err.code, "limit_exceeded", "expected br_table target cap limit_exceeded, got {err}");

    // 2. Mismatched target label types in `br_table` (same arity 1, different types i32 vs i64)
    //    must be rejected cleanly by slice equality check.
    let mut b2 = WasmBuilder::new();
    let t_i32 = b2.add_type(&[], &[ValType::I32]);
    let c2 = Code::new()
        .op(0x02)
        .op(0x7E) // outer block -> i64 (depth 1)
        .op(0x02)
        .op(0x7F) // inner block -> i32 (depth 0)
        .i32_const(0)
        .i32_const(0)
        .op(0x0E)
        .u32(1)
        .u32(1) // target 0 -> outer (i64)
        .u32(0) // default -> inner (i32)
        .end()
        .op(0x1A) // drop i32
        .i64_const(0)
        .end()
        .op(0x1A) // drop i64
        .i32_const(0)
        .finish();
    b2.add_func(t_i32, vec![], c2);
    let err2 = Module::from_bytes(&b2.finish()).unwrap_err();
    assert_eq!(err2.code, "type_mismatch", "expected type_mismatch for i32 vs i64 br_table targets, got {err2}");
}

#[test]
fn dispatch_call_locals_and_multivalue_branch_charge_proportional_fuel() {
    use crate::module::MAX_LOCALS;

    // 1. Calling a function with 4,096 locals must charge >= 256 fuel per call.
    let mut b = WasmBuilder::new();
    let ty = b.add_type(&[], &[]);
    let f_heavy = b.add_func(ty, vec![(MAX_LOCALS as u32, ValType::I32)], Code::new().finish());
    b.export_func("heavy", f_heavy);
    let m = Arc::new(Module::from_bytes(&b.finish()).expect("valid 4096-local module"));
    let mut inst = Instance::instantiate(m, ExecConfig::default(), &HostImports::default()).unwrap();

    inst.call_export("heavy", &[], 10_000, &mut NoHost).expect("heavy call succeeds with ample fuel");
    let expected_local_cost = (MAX_LOCALS.div_ceil(16)) as u64;
    assert!(
        inst.fuel_used() >= expected_local_cost,
        "4096-local call must charge >= {expected_local_cost} fuel, used {}",
        inst.fuel_used()
    );
    assert_eq!(
        inst.call_export("heavy", &[], expected_local_cost - 1, &mut NoHost).unwrap_err(),
        Trap::OutOfFuel,
        "4096-local call must trap OutOfFuel when budget < {expected_local_cost}"
    );

    // 2. Multi-value branch (`arity = 64`) charges `64.div_ceil(16) == 4` extra fuel in do_branch.
    let mut b2 = WasmBuilder::new();
    let results_64 = vec![ValType::I32; 64];
    let t_block64 = b2.add_type(&[], &results_64);
    let t_void = b2.add_type(&[], &[]);
    let mut c = Code::new().op(0x02).u32(t_block64);
    for _ in 0..64 {
        c = c.i32_const(1);
    }
    c = c.op(0x0C).u32(0).end(); // br 0 carrying 64 values
    for _ in 0..64 {
        c = c.op(0x1A); // drop
    }
    let f_br = b2.add_func(t_void, vec![], c.finish());
    b2.export_func("mv_br", f_br);
    let m2 = Arc::new(Module::from_bytes(&b2.finish()).expect("valid 64-result block"));
    let mut inst2 = Instance::instantiate(m2, ExecConfig::default(), &HostImports::default()).unwrap();
    inst2.call_export("mv_br", &[], 10_000, &mut NoHost).expect("mv_br");
    // Instructions: block(1) + 64*i32.const(64) + br(1) + 64*drop(64) + end(1) = 131, plus 4 for 64-arity branch = 135.
    assert!(
        inst2.fuel_used() >= 135,
        "64-arity do_branch must charge arity.div_ceil(16) = 4 fuel, used {}",
        inst2.fuel_used()
    );
}

#[test]
fn wasm_module_call_accounts_for_dealloc_fuel() {
    // Build two identical modules differing only in `specula_wasm_dealloc` work (0 nops vs 25 nops).
    let make_mod = |dealloc_nops: usize| -> Vec<u8> {
        let mut b = WasmBuilder::new();
        let t_req = b.add_type(&[ValType::I32, ValType::I32, ValType::I32, ValType::I32], &[ValType::I32]);
        let t_reply = b.add_type(&[ValType::I32, ValType::I32], &[]);
        let t_ver = b.add_type(&[], &[ValType::I32]);
        let t_alloc = b.add_type(&[ValType::I32], &[ValType::I32]);
        let t_call = b.add_type(&[ValType::I32, ValType::I32, ValType::I32], &[ValType::I32]);
        let _ = b.import_func("specula", "host_request", t_req);
        let _ = b.import_func("specula", "host_reply", t_reply);
        b.add_memory(1, Some(2));
        let f_ver = b.add_func(t_ver, vec![], Code::new().i32_const(specula_sdk::abi::ABI_VERSION as i32).finish());
        let f_alloc = b.add_func(t_alloc, vec![], Code::new().i32_const(1024).finish());
        let mut dc = Code::new();
        for _ in 0..dealloc_nops {
            dc = dc.op(0x01); // nop
        }
        let f_dealloc = b.add_func(t_reply, vec![], dc.finish());
        let f_call = b.add_func(t_call, vec![], Code::new().i32_const(0).finish());
        b.export_memory("memory", 0);
        b.export_func("specula_wasm_abi_version", f_ver);
        b.export_func("specula_wasm_alloc", f_alloc);
        b.export_func("specula_wasm_dealloc", f_dealloc);
        b.export_func("specula_wasm_call", f_call);
        b.finish()
    };

    let mut m_lean = WasmModule::from_bytes(&make_mod(0)).unwrap();
    let mut m_busy = WasmModule::from_bytes(&make_mod(25)).unwrap();
    let mut engine = MockEngine::new();
    let input = SdkValue::map().with("k", 1i64);
    let out_lean = m_lean.call(entry::TICK, &input, &mut engine, None);
    let out_busy = m_busy.call(entry::TICK, &input, &mut engine, None);
    assert!(out_lean.ok() && out_busy.ok());
    assert_eq!(
        out_busy.fuel_used - out_lean.fuel_used,
        25,
        "dealloc fuel must be accounted in WasmCallOutcome::fuel_used"
    );
}

#[test]
fn validate_caps_operand_stack_depth() {
    let mut b = WasmBuilder::new();
    let t = b.add_type(&[], &[]);
    let mut c = Code::new();
    for _ in 0..70_000 {
        c = c.i32_const(0);
    }
    for _ in 0..70_000 {
        c = c.op(0x1A); // drop
    }
    b.add_func(t, vec![], c.finish());
    let err = Module::from_bytes(&b.finish()).unwrap_err();
    assert_eq!(err.code, "limit_exceeded", "{err}");
    assert!(err.message.contains("operand stack"), "{err}");
}

#[test]
fn validate_caps_cumulative_work_budget() {
    // 500-result block repeated with br_if exercises O(br_if * arity) work budget.
    let mut b = WasmBuilder::new();
    let t_void = b.add_type(&[], &[]);
    let wide = vec![ValType::I32; 500];
    let t_wide = b.add_type(&[], &wide);
    let mut c = Code::new().op(0x02).u32(t_wide); // block (type t_wide)
    for _ in 0..500 {
        c = c.i32_const(0);
    }
    for _ in 0..5_000 {
        c = c.i32_const(0).op(0x0D).u32(0); // br_if 0 (pops+pushes 500 values each = 1000 steps)
    }
    c = c.end();
    for _ in 0..500 {
        c = c.op(0x1A); // drop
    }
    b.add_func(t_void, vec![], c.finish());
    let err = Module::from_bytes(&b.finish()).unwrap_err();
    assert_eq!(err.code, "limit_exceeded", "{err}");
    assert!(err.message.contains("work budget"), "{err}");
}

#[test]
fn validate_br_table_dedup_handles_large_table_fast_and_checks_mismatches() {
    let mut b = WasmBuilder::new();
    let t_void = b.add_type(&[], &[]);
    let wide = vec![ValType::I32; 500];
    let t_wide = b.add_type(&[], &wide);
    let mut c = Code::new().op(0x02).u32(t_wide);
    for _ in 0..500 {
        c = c.i32_const(1);
    }
    c = c.i32_const(0).op(0x0E).u32(8_000); // br_table with 8000 identical targets to depth 0
    for _ in 0..8_000 {
        c = c.u32(0);
    }
    c = c.u32(0).end();
    for _ in 0..500 {
        c = c.op(0x1A);
    }
    b.add_func(t_void, vec![], c.finish());
    Module::from_bytes(&b.finish()).expect("deduplicated br_table must validate quickly within work budget");

    // Mismatched target depth must still be rejected.
    let mut bad = WasmBuilder::new();
    let t_v = bad.add_type(&[], &[]);
    let c2 = Code::new()
        .op(0x02)
        .op(0x7F) // block (result i32)
        .i32_const(1)
        .i32_const(0)
        .op(0x0E)
        .u32(1)
        .u32(1) // outer function label () != (i32)
        .u32(0)
        .end()
        .op(0x1A);
    bad.add_func(t_v, vec![], c2.finish());
    let err = Module::from_bytes(&bad.finish()).unwrap_err();
    assert_eq!(err.code, "type_mismatch", "{err}");
}

#[test]
fn decode_enforces_module_wide_locals_cap() {
    let mut b = WasmBuilder::new();
    let t = b.add_type(&[], &[]);
    // 257 functions * 4096 locals = 1,052,672 > MAX_MODULE_LOCALS (1,048,576).
    for _ in 0..257 {
        b.add_func(t, vec![(4096, ValType::I32)], Code::new().finish());
    }
    let err = Module::from_bytes(&b.finish()).unwrap_err();
    assert_eq!(err.code, "limit_exceeded", "{err}");
    assert!(err.message.contains("module locals"), "{err}");
}

#[test]
fn memory_grow_charges_proportional_fuel() {
    let mut b = WasmBuilder::new();
    let t = b.add_type(&[ValType::I32], &[ValType::I32]);
    b.add_memory(1, Some(16));
    let f = b.add_func(t, vec![], Code::new().op(0x20).u32(0).op(0x40).op(0x00).finish());
    b.export_func("grow", f);
    let m = Arc::new(Module::from_bytes(&b.finish()).unwrap());
    let mut inst = Instance::instantiate(m, ExecConfig::default(), &HostImports::default()).unwrap();

    // Growing by 2 pages must charge 2 * (65536 / 64) = 2048 fuel; 1000 fuel must trap OutOfFuel.
    let err = inst.call_export("grow", &[Val::I32(2)], 1000, &mut NoHost).unwrap_err();
    assert_eq!(err, Trap::OutOfFuel);

    // With sufficient fuel, growth succeeds and fuel_used >= 2048.
    let res = inst.call_export("grow", &[Val::I32(2)], 5000, &mut NoHost).unwrap();
    assert_eq!(res[0].as_i32(), Some(1));
    assert!(inst.fuel_used() >= 2 * (crate::PAGE_SIZE / 64) as u64, "used {}", inst.fuel_used());
}

#[test]
fn bridge_dealloc_fuel_capped_by_caller_budget() {
    let mut b = WasmBuilder::new();
    let t_req = b.add_type(&[ValType::I32, ValType::I32, ValType::I32, ValType::I32], &[ValType::I32]);
    let t_reply = b.add_type(&[ValType::I32, ValType::I32], &[]);
    let t_ver = b.add_type(&[], &[ValType::I32]);
    let t_alloc = b.add_type(&[ValType::I32], &[ValType::I32]);
    let t_call = b.add_type(&[ValType::I32, ValType::I32, ValType::I32], &[ValType::I32]);
    let _ = b.import_func("specula", "host_request", t_req);
    let _ = b.import_func("specula", "host_reply", t_reply);
    b.add_memory(1, Some(2));
    let f_ver = b.add_func(t_ver, vec![], Code::new().i32_const(specula_sdk::abi::ABI_VERSION as i32).finish());
    let f_alloc = b.add_func(t_alloc, vec![], Code::new().i32_const(1024).finish());
    // Hostile dealloc: infinite loop.
    let f_dealloc = b.add_func(t_reply, vec![], Code::new().op(0x03).op(0x40).op(0x0C).u32(0).end().finish());
    let f_call = b.add_func(t_call, vec![], Code::new().i32_const(0).finish());
    b.export_memory("memory", 0);
    b.export_func("specula_wasm_abi_version", f_ver);
    b.export_func("specula_wasm_alloc", f_alloc);
    b.export_func("specula_wasm_dealloc", f_dealloc);
    b.export_func("specula_wasm_call", f_call);

    let mut wm = WasmModule::from_bytes(&b.finish()).unwrap();
    let mut engine = MockEngine::new();
    let input = SdkValue::map().with("k", 1i64);
    let out = wm.call(entry::TICK, &input, &mut engine, Some(50));
    assert_eq!(out.trap, Some(Trap::OutOfFuel));
    assert!(out.fuel_used <= 50, "dealloc exceeded caller fuel budget: {}", out.fuel_used);
}

#[test]
fn bridge_host_request_validates_out_ptrs_before_handler() {
    let mut b = WasmBuilder::new();
    let t_req = b.add_type(&[ValType::I32, ValType::I32, ValType::I32, ValType::I32], &[ValType::I32]);
    let t_reply = b.add_type(&[ValType::I32, ValType::I32], &[]);
    let t_ver = b.add_type(&[], &[ValType::I32]);
    let t_alloc = b.add_type(&[ValType::I32], &[ValType::I32]);
    let t_call = b.add_type(&[ValType::I32, ValType::I32, ValType::I32], &[ValType::I32]);
    let imp_req = b.import_func("specula", "host_request", t_req);
    let _ = b.import_func("specula", "host_reply", t_reply);
    b.add_memory(1, Some(1));
    let f_ver = b.add_func(t_ver, vec![], Code::new().i32_const(specula_sdk::abi::ABI_VERSION as i32).finish());
    let f_alloc = b.add_func(t_alloc, vec![], Code::new().i32_const(1024).finish());
    let f_dealloc = b.add_func(t_reply, vec![], Code::new().finish());
    // Call host_request(0, 0, out_ptr=0xFFFF_FFFE, out_len=64) -> OOB out_ptr!
    let f_call = b.add_func(
        t_call,
        vec![],
        Code::new()
            .i32_const(0)
            .i32_const(0)
            .i32_const(-2)
            .i32_const(64)
            .op(0x10)
            .u32(imp_req)
            .finish(),
    );
    b.export_memory("memory", 0);
    b.export_func("specula_wasm_abi_version", f_ver);
    b.export_func("specula_wasm_alloc", f_alloc);
    b.export_func("specula_wasm_dealloc", f_dealloc);
    b.export_func("specula_wasm_call", f_call);

    struct CountingHandler(usize);
    impl WasmHandler for CountingHandler {
        fn request(&mut self, _req: &SdkValue) -> Result<SdkValue, SdkValue> {
            self.0 += 1;
            Ok(SdkValue::Null)
        }
    }
    let mut wm = WasmModule::from_bytes(&b.finish()).unwrap();
    let mut handler = CountingHandler(0);
    let out = wm.call(entry::TICK, &SdkValue::Null, &mut handler, None);
    assert_eq!(out.trap, Some(Trap::MemoryOutOfBounds));
    assert_eq!(handler.0, 0, "handler must NOT be invoked when out_ptr/out_len is OOB");
}

#[test]
fn bridge_reset_matches_load_abi_version_semantics() {
    // Module whose specula_wasm_abi_version stores a sentinel 0xCAFE_BABE at memory[0]
    // and specula_wasm_call returns 0 (OK) only if memory[0] == 0xCAFE_BABE.
    let mut b = WasmBuilder::new();
    let t_req = b.add_type(&[ValType::I32, ValType::I32, ValType::I32, ValType::I32], &[ValType::I32]);
    let t_reply = b.add_type(&[ValType::I32, ValType::I32], &[]);
    let t_ver = b.add_type(&[], &[ValType::I32]);
    let t_alloc = b.add_type(&[ValType::I32], &[ValType::I32]);
    let t_call = b.add_type(&[ValType::I32, ValType::I32, ValType::I32], &[ValType::I32]);
    let _ = b.import_func("specula", "host_request", t_req);
    let _ = b.import_func("specula", "host_reply", t_reply);
    b.add_memory(1, Some(1));
    let f_ver = b.add_func(
        t_ver,
        vec![],
        Code::new()
            .i32_const(0)
            .i32_const(0x1234_5678)
            .op(0x36)
            .memarg(2, 0) // i32.store
            .i32_const(specula_sdk::abi::ABI_VERSION as i32)
            .finish(),
    );
    let f_alloc = b.add_func(t_alloc, vec![], Code::new().i32_const(1024).finish());
    let f_dealloc = b.add_func(t_reply, vec![], Code::new().finish());
    // Returns 0 if mem[0] == 0x1234_5678 else 1.
    let f_call = b.add_func(
        t_call,
        vec![],
        Code::new()
            .i32_const(0)
            .op(0x28)
            .memarg(2, 0) // i32.load
            .i32_const(0x1234_5678)
            .op(0x47) // i32.ne
            .finish(),
    );
    b.export_memory("memory", 0);
    b.export_func("specula_wasm_abi_version", f_ver);
    b.export_func("specula_wasm_alloc", f_alloc);
    b.export_func("specula_wasm_dealloc", f_dealloc);
    b.export_func("specula_wasm_call", f_call);

    let mut wm = WasmModule::from_bytes(&b.finish()).unwrap();
    let mut engine = MockEngine::new();
    assert!(wm.call(entry::TICK, &SdkValue::Null, &mut engine, None).ok());
    wm.reset().unwrap();
    assert!(
        wm.call(entry::TICK, &SdkValue::Null, &mut engine, None).ok(),
        "reset() must run abi_version just like load()"
    );
}
