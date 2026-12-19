//! Zero-dependency structural SPIR-V 1.6 validator and Intel RaptorLake driver guards.

use crate::diag::{Diagnostic, ErrorCode, ShaderError, Span};
use specula_core::Json;
use std::collections::{BTreeMap, BTreeSet};

const SPIRV_MAGIC: u32 = 0x0723_0203;

const OP_UNDEF: u16 = 1;
const OP_SOURCE_CONTINUED: u16 = 2;
const OP_SOURCE: u16 = 3;
const OP_SOURCE_EXTENSION: u16 = 4;
const OP_NAME: u16 = 5;
const OP_MEMBER_NAME: u16 = 6;
const OP_STRING: u16 = 7;
const OP_LINE: u16 = 8;
const OP_EXTENSION: u16 = 10;
const OP_EXT_INST_IMPORT: u16 = 11;
const OP_MEMORY_MODEL: u16 = 14;
const OP_ENTRY_POINT: u16 = 15;
const OP_EXECUTION_MODE: u16 = 16;
const OP_CAPABILITY: u16 = 17;
const OP_TYPE_VOID: u16 = 19;
const OP_TYPE_VECTOR: u16 = 23;
const OP_TYPE_ARRAY: u16 = 28;
const OP_TYPE_STRUCT: u16 = 30;
const OP_TYPE_POINTER: u16 = 32;
const OP_TYPE_FUNCTION: u16 = 33;
const OP_TYPE_FORWARD_POINTER: u16 = 39;
const OP_TYPE_INT: u16 = 21;
const OP_CONSTANT_TRUE: u16 = 41;
const OP_CONSTANT_COMPOSITE: u16 = 44;
const OP_SPEC_CONSTANT_COMPOSITE: u16 = 51;
const OP_SPEC_CONSTANT_OP: u16 = 52;
const OP_FUNCTION: u16 = 54;
const OP_FUNCTION_PARAMETER: u16 = 55;
const OP_FUNCTION_END: u16 = 56;
const OP_FUNCTION_CALL: u16 = 57;
const OP_VARIABLE: u16 = 59;
const OP_LOAD: u16 = 61;
const OP_STORE: u16 = 62;
const OP_ACCESS_CHAIN: u16 = 65;
const OP_IN_BOUNDS_ACCESS_CHAIN: u16 = 66;
const OP_PTR_ACCESS_CHAIN: u16 = 67;
const OP_IN_BOUNDS_PTR_ACCESS_CHAIN: u16 = 70;
const OP_DECORATE: u16 = 71;
const OP_MEMBER_DECORATE: u16 = 72;
const OP_DECORATION_GROUP: u16 = 73;
const OP_GROUP_DECORATE: u16 = 74;
const OP_GROUP_MEMBER_DECORATE: u16 = 75;
const OP_VECTOR_EXTRACT_DYNAMIC: u16 = 77;
const OP_VECTOR_INSERT_DYNAMIC: u16 = 78;
const OP_VECTOR_SHUFFLE: u16 = 79;
const OP_COMPOSITE_CONSTRUCT: u16 = 80;
const OP_COMPOSITE_EXTRACT: u16 = 81;
const OP_COMPOSITE_INSERT: u16 = 82;
const OP_COPY_OBJECT: u16 = 83;
const OP_TRANSPOSE: u16 = 84;
const OP_EXT_INST: u16 = 12;
const OP_PHI: u16 = 245;
const OP_LOOP_MERGE: u16 = 246;
const OP_SELECTION_MERGE: u16 = 247;
const OP_LABEL: u16 = 248;
const OP_BRANCH: u16 = 249;
const OP_BRANCH_CONDITIONAL: u16 = 250;
const OP_SWITCH: u16 = 251;
const OP_KILL: u16 = 252;
const OP_RETURN: u16 = 253;
const OP_RETURN_VALUE: u16 = 254;
const OP_UNREACHABLE: u16 = 255;
const OP_NO_LINE: u16 = 317;
const OP_TYPE_PIPE_STORAGE: u16 = 322;
const OP_TYPE_NAMED_BARRIER: u16 = 327;
const OP_MODULE_PROCESSED: u16 = 330;
const OP_EXECUTION_MODE_ID: u16 = 331;
const OP_DECORATE_ID: u16 = 332;
const OP_TERMINATE_INVOCATION: u16 = 4416;
const OP_DECORATE_STRING: u16 = 5632;
const OP_MEMBER_DECORATE_STRING: u16 = 5633;

const EXECUTION_MODEL_FRAGMENT: u32 = 4;

const STORAGE_CLASS_INPUT: u32 = 1;
const STORAGE_CLASS_OUTPUT: u32 = 3;
const STORAGE_CLASS_FUNCTION: u32 = 7;
const STORAGE_CLASS_PHYSICAL_STORAGE_BUFFER: u32 = 5349;

const DECORATION_BUILT_IN: u32 = 11;
const DECORATION_FLAT: u32 = 14;
const DECORATION_LOCATION: u32 = 30;
const MEMORY_ACCESS_ALIGNED: u32 = 0x02;
const LOOP_CONTROL_DONT_UNROLL: u32 = 0x02;

const CAP_SHADER_NON_UNIFORM: u32 = 5301;
const CAP_RUNTIME_DESCRIPTOR_ARRAY: u32 = 5302;
const CAP_SAMPLED_IMAGE_ARRAY_NON_UNIFORM_INDEXING: u32 = 5307;
const CAP_PHYSICAL_STORAGE_BUFFER_ADDRESSES: u32 = 5347;

#[derive(Debug, Clone, PartialEq, Eq, Default)]
pub struct SpirvSummary {
    pub version_major: u8,
    pub version_minor: u8,
    pub bound: u32,
    pub instruction_count: usize,
    pub capabilities: Vec<u32>,
    pub has_bda: bool,
    pub has_bindless: bool,
    pub entry_point_count: usize,
    pub execution_models: Vec<u32>,
    pub interface_locations: Vec<u32>,
}

impl SpirvSummary {
    pub fn to_json(&self) -> Json {
        Json::obj([
            ("version", Json::from(format!("{}.{}", self.version_major, self.version_minor))),
            ("bound", Json::from(self.bound)),
            ("instruction_count", Json::from(self.instruction_count as u64)),
            ("capabilities", Json::arr(self.capabilities.iter().copied().map(Json::from))),
            ("has_bda", Json::from(self.has_bda)),
            ("has_bindless", Json::from(self.has_bindless)),
            ("entry_point_count", Json::from(self.entry_point_count as u64)),
            (
                "execution_models",
                Json::arr(self.execution_models.iter().copied().map(Json::from)),
            ),
            (
                "interface_locations",
                Json::arr(self.interface_locations.iter().copied().map(Json::from)),
            ),
        ])
    }
}

fn val_err(msg: impl Into<String>) -> ShaderError {
    ShaderError::single(Diagnostic::new(
        ErrorCode::SpirvValidate,
        Span::synthetic("<spirv>"),
        msg,
    ))
}

fn decode_words(bytes: &[u8]) -> Result<Vec<u32>, ShaderError> {
    if bytes.len() < 20 {
        return Err(val_err(format!("SPIR-V binary too short ({} bytes < 20)", bytes.len())));
    }
    if !bytes.len().is_multiple_of(4) {
        return Err(val_err(format!("SPIR-V byte length {} is not a multiple of 4", bytes.len())));
    }
    let mut words = Vec::with_capacity(bytes.len() / 4);
    for chunk in bytes.as_chunks::<4>().0 {
        words.push(u32::from_le_bytes(*chunk));
    }
    Ok(words)
}

fn read_str(words: &[u32]) -> String {
    let mut bytes = Vec::new();
    for &w in words {
        for b in w.to_le_bytes() {
            if b == 0 {
                return String::from_utf8_lossy(&bytes).into_owned();
            }
            bytes.push(b);
        }
    }
    String::from_utf8_lossy(&bytes).into_owned()
}

fn str_word_len(words: &[u32]) -> Option<usize> {
    for (i, &w) in words.iter().enumerate() {
        if w.to_le_bytes().contains(&0) {
            return Some(i + 1);
        }
    }
    None
}

fn check_id(id: u32, bound: u32, ctx: &str) -> Result<(), ShaderError> {
    if id == 0 || id >= bound {
        return Err(val_err(format!("{ctx}: ID {id} out of bounds [1, {bound})")));
    }
    Ok(())
}

fn is_type_op(op: u16) -> bool {
    (OP_TYPE_VOID..=OP_TYPE_FORWARD_POINTER).contains(&op)
        || op == OP_TYPE_PIPE_STORAGE
        || op == OP_TYPE_NAMED_BARRIER
}

fn is_const_op(op: u16) -> bool {
    (OP_CONSTANT_TRUE..=OP_SPEC_CONSTANT_OP).contains(&op)
}

fn is_terminator(op: u16) -> bool {
    matches!(
        op,
        OP_BRANCH
            | OP_BRANCH_CONDITIONAL
            | OP_SWITCH
            | OP_KILL
            | OP_RETURN
            | OP_RETURN_VALUE
            | OP_UNREACHABLE
            | OP_TERMINATE_INVOCATION
    )
}

fn section_of(op: u16, in_function: bool) -> Result<u8, ShaderError> {
    if in_function {
        return Ok(10);
    }
    Ok(match op {
        OP_CAPABILITY => 1,
        OP_EXTENSION => 2,
        OP_EXT_INST_IMPORT => 3,
        OP_MEMORY_MODEL => 4,
        OP_ENTRY_POINT => 5,
        OP_EXECUTION_MODE | OP_EXECUTION_MODE_ID => 6,
        OP_STRING | OP_SOURCE_EXTENSION | OP_SOURCE | OP_SOURCE_CONTINUED | OP_NAME | OP_MEMBER_NAME
        | OP_MODULE_PROCESSED => 7,
        OP_DECORATE | OP_MEMBER_DECORATE | OP_DECORATION_GROUP | OP_GROUP_DECORATE
        | OP_GROUP_MEMBER_DECORATE | OP_DECORATE_ID | OP_DECORATE_STRING | OP_MEMBER_DECORATE_STRING => 8,
        op if is_type_op(op) || is_const_op(op) || op == OP_UNDEF || op == OP_VARIABLE => 9,
        OP_LINE | OP_NO_LINE => 7,
        OP_FUNCTION => 10,
        _ => return Err(val_err(format!("unexpected opcode {op} outside a function"))),
    })
}

/// Result `<id>` word index (`1` when format is `Op res_id ...`, `2` when `Op res_ty res_id ...`).
fn result_id_word(op: u16) -> Option<usize> {
    match op {
        OP_EXT_INST_IMPORT | OP_STRING | OP_DECORATION_GROUP | OP_LABEL => Some(1),
        op if is_type_op(op) && op != OP_TYPE_FORWARD_POINTER => Some(1),
        op if is_const_op(op) => Some(2),
        OP_UNDEF | OP_FUNCTION | OP_FUNCTION_PARAMETER | OP_FUNCTION_CALL | OP_VARIABLE | OP_LOAD
        | OP_ACCESS_CHAIN | OP_IN_BOUNDS_ACCESS_CHAIN | OP_PTR_ACCESS_CHAIN
        | OP_IN_BOUNDS_PTR_ACCESS_CHAIN => Some(2),
        12 | 77..=98 | 100..=127 | 128..=217 | 222..=223 | 226..=227 | 229..=245 => Some(2),
        _ => None,
    }
}

fn has_result_type(op: u16) -> bool {
    result_id_word(op) == Some(2)
}

#[derive(Default)]
struct ParsedModule {
    capabilities: Vec<u32>,
    entry_points: Vec<(u32, u32, Vec<u32>)>,
    fn_names: BTreeMap<u32, String>,
    locations: BTreeMap<u32, u32>,
    flat_ids: BTreeSet<u32>,
    builtin_ids: BTreeSet<u32>,
    int_types: BTreeSet<u32>,
    vec_elem_types: BTreeMap<u32, u32>,
    array_elem_types: BTreeMap<u32, u32>,
    struct_fields: BTreeMap<u32, Vec<u32>>,
    var_storage: BTreeMap<u32, u32>,
    var_types: BTreeMap<u32, u32>,
    ptr_types: BTreeMap<u32, (u32, u32)>,
    result_types: BTreeMap<u32, u32>,
    labels_in_fn: BTreeMap<u32, u32>,
    functions: Vec<ParsedFunction>,
}

fn check_defined_id(id: u32, bound: u32, defined: &BTreeSet<u32>, ctx: &str) -> Result<(), ShaderError> {
    check_id(id, bound, ctx)?;
    if !defined.contains(&id) {
        return Err(val_err(format!("{ctx}: ID {id} is not defined")));
    }
    Ok(())
}

fn contains_int_type(ty_id: u32, parsed: &ParsedModule, visited: &mut BTreeSet<u32>) -> bool {
    let mut stack = vec![ty_id];
    while let Some(id) = stack.pop() {
        if !visited.insert(id) {
            continue;
        }
        if parsed.int_types.contains(&id) {
            return true;
        }
        if let Some(&elem) = parsed.vec_elem_types.get(&id) {
            stack.push(elem);
        }
        if let Some(&elem) = parsed.array_elem_types.get(&id) {
            stack.push(elem);
        }
        if let Some(fields) = parsed.struct_fields.get(&id) {
            for &f in fields {
                stack.push(f);
            }
        }
    }
    false
}

struct ParsedFunction {
    id: u32,
    insts: Vec<(u16, Vec<u32>)>,
}

/// Validates a SPIR-V 1.6 binary structurally and returns a summary.
pub fn spirv_validate(bytes: &[u8]) -> Result<SpirvSummary, ShaderError> {
    let (summary, _) = validate_and_parse(bytes)?;
    Ok(summary)
}

fn validate_and_parse(bytes: &[u8]) -> Result<(SpirvSummary, ParsedModule), ShaderError> {
    let words = decode_words(bytes)?;
    if words[0] != SPIRV_MAGIC {
        return Err(val_err(format!("invalid SPIR-V magic 0x{:08x}", words[0])));
    }
    let ver = words[1];
    if (ver >> 24) != 0 || (ver & 0xff) != 0 {
        return Err(val_err(format!("malformed SPIR-V version word 0x{ver:08x}")));
    }
    let version_major = ((ver >> 16) & 0xff) as u8;
    let version_minor = ((ver >> 8) & 0xff) as u8;
    if version_major != 1 || version_minor > 6 {
        return Err(val_err(format!(
            "unsupported SPIR-V version {version_major}.{version_minor} (expected <= 1.6)"
        )));
    }
    let bound = words[3];
    if bound == 0 {
        return Err(val_err("SPIR-V bound must be > 0"));
    }
    if words[4] != 0 {
        return Err(val_err(format!("non-zero SPIR-V schema word {}", words[4])));
    }

    let mut parsed = ParsedModule::default();
    let mut defined_ids = BTreeSet::new();
    let mut defined_fns = BTreeSet::new();
    let mut forward_ptr_ids = BTreeSet::new();
    let mut cur_section = 0u8;
    let mut memory_model_count = 0usize;
    let mut instruction_count = 0usize;
    let mut in_function = false;
    let mut cur_fn_id = 0u32;
    let mut cur_fn_insts: Vec<(u16, Vec<u32>)> = Vec::new();
    let mut fn_has_blocks = false;
    let mut in_entry_block = false;
    let mut entry_vars_closed = false;
    let mut block_open = false;
    let mut pending_merge: Option<(u16, u32, Option<u32>)> = None;
    let mut merge_checks: Vec<(u32, u32)> = Vec::new();
    let mut deferred_ids: Vec<(u32, &'static str)> = Vec::new();

    let mut pos = 5usize;
    while pos < words.len() {
        let word0 = words[pos];
        let wc = (word0 >> 16) as usize;
        let op = (word0 & 0xffff) as u16;
        if wc == 0 || pos + wc > words.len() {
            return Err(val_err(format!(
                "invalid instruction word count {wc} at word offset {pos} (len {})",
                words.len()
            )));
        }
        let inst = &words[pos..pos + wc];
        pos += wc;
        instruction_count += 1;

        let sec = section_of(op, in_function)?;
        if !(op == OP_LINE || op == OP_NO_LINE) {
            if sec < cur_section {
                return Err(val_err(format!(
                    "SPIR-V section order violation: opcode {op} (section {sec}) after section {cur_section}"
                )));
            }
            cur_section = sec;
        }

        if let Some(res_idx) = result_id_word(op) {
            if wc <= res_idx {
                return Err(val_err(format!("opcode {op} missing result ID")));
            }
            let res_id = inst[res_idx];
            check_id(res_id, bound, "result ID")?;
            if !defined_ids.insert(res_id) {
                return Err(val_err(format!("duplicate definition of ID {res_id}")));
            }
            if has_result_type(op) {
                let res_ty = inst[1];
                check_defined_id(res_ty, bound, &defined_ids, "result type")?;
                parsed.result_types.insert(res_id, res_ty);
            }
        }

        match op {
            OP_CAPABILITY => {
                if wc < 2 {
                    return Err(val_err("OpCapability missing capability operand"));
                }
                parsed.capabilities.push(inst[1]);
            }
            OP_MEMORY_MODEL => {
                if wc < 3 {
                    return Err(val_err("OpMemoryModel requires addressing and memory model"));
                }
                memory_model_count += 1;
            }
            OP_ENTRY_POINT => {
                if wc < 4 {
                    return Err(val_err("OpEntryPoint missing operands"));
                }
                let exec_model = inst[1];
                let fn_id = inst[2];
                check_id(fn_id, bound, "OpEntryPoint function")?;
                deferred_ids.push((fn_id, "OpEntryPoint function"));
                let slen = str_word_len(&inst[3..])
                    .ok_or_else(|| val_err("OpEntryPoint unterminated name string"))?;
                let iface_start = 3 + slen;
                if iface_start > wc {
                    return Err(val_err("OpEntryPoint unterminated name string"));
                }
                let mut iface = Vec::with_capacity(wc - iface_start);
                for &id in &inst[iface_start..] {
                    check_id(id, bound, "OpEntryPoint interface")?;
                    deferred_ids.push((id, "OpEntryPoint interface"));
                    iface.push(id);
                }
                parsed.entry_points.push((exec_model, fn_id, iface));
            }
            OP_EXECUTION_MODE | OP_EXECUTION_MODE_ID => {
                if wc >= 2 {
                    check_id(inst[1], bound, "OpExecutionMode target")?;
                    deferred_ids.push((inst[1], "OpExecutionMode target"));
                }
            }
            OP_NAME | OP_MEMBER_NAME => {
                if wc >= 3 {
                    let target = inst[1];
                    check_id(target, bound, "OpName target")?;
                    deferred_ids.push((target, "OpName target"));
                    if op == OP_NAME {
                        parsed.fn_names.insert(target, read_str(&inst[2..]));
                    }
                }
            }
            OP_DECORATE | OP_MEMBER_DECORATE => {
                if wc < 3 {
                    return Err(val_err("OpDecorate missing operands"));
                }
                let target = inst[1];
                check_id(target, bound, "OpDecorate target")?;
                deferred_ids.push((target, "OpDecorate target"));
                if op == OP_DECORATE {
                    let dec = if wc >= 3 { inst[2] } else { 0 };
                    if dec == DECORATION_LOCATION && wc >= 4 {
                        parsed.locations.insert(target, inst[3]);
                    } else if dec == DECORATION_FLAT {
                        parsed.flat_ids.insert(target);
                    } else if dec == DECORATION_BUILT_IN {
                        parsed.builtin_ids.insert(target);
                    }
                }
            }
            OP_TYPE_INT => {
                parsed.int_types.insert(inst[1]);
            }
            OP_TYPE_VECTOR => {
                if wc >= 4 {
                    check_defined_id(inst[2], bound, &defined_ids, "OpTypeVector element type")?;
                    parsed.vec_elem_types.insert(inst[1], inst[2]);
                }
            }
            OP_TYPE_ARRAY => {
                if wc >= 4 {
                    check_defined_id(inst[2], bound, &defined_ids, "OpTypeArray element type")?;
                    check_defined_id(inst[3], bound, &defined_ids, "OpTypeArray length")?;
                    parsed.array_elem_types.insert(inst[1], inst[2]);
                }
            }
            OP_TYPE_FORWARD_POINTER => {
                if wc < 3 {
                    return Err(val_err("OpTypeForwardPointer missing operands"));
                }
                check_id(inst[1], bound, "OpTypeForwardPointer target")?;
                forward_ptr_ids.insert(inst[1]);
                deferred_ids.push((inst[1], "OpTypeForwardPointer target"));
            }
            OP_TYPE_STRUCT => {
                for &fid in &inst[2..] {
                    if forward_ptr_ids.contains(&fid) {
                        check_id(fid, bound, "OpTypeStruct forward pointer member")?;
                        deferred_ids.push((fid, "OpTypeStruct forward pointer member"));
                    } else {
                        check_defined_id(fid, bound, &defined_ids, "OpTypeStruct member type")?;
                    }
                }
                parsed.struct_fields.insert(inst[1], inst[2..].to_vec());
            }
            OP_TYPE_FUNCTION => {
                for &tid in &inst[2..] {
                    check_defined_id(tid, bound, &defined_ids, "OpTypeFunction parameter/return type")?;
                }
            }
            OP_TYPE_POINTER => {
                if wc < 4 {
                    return Err(val_err("OpTypePointer missing operands"));
                }
                check_id(inst[3], bound, "OpTypePointer pointee")?;
                deferred_ids.push((inst[3], "OpTypePointer pointee"));
                parsed.ptr_types.insert(inst[1], (inst[2], inst[3]));
            }
            OP_CONSTANT_COMPOSITE | OP_SPEC_CONSTANT_COMPOSITE => {
                for &cid in &inst[3..] {
                    check_defined_id(cid, bound, &defined_ids, "composite constant constituent")?;
                }
            }
            OP_SPEC_CONSTANT_OP => {
                for &oid in inst.get(4..).unwrap_or(&[]) {
                    check_defined_id(oid, bound, &defined_ids, "OpSpecConstantOp operand")?;
                }
            }
            OP_VARIABLE => {
                if wc < 4 {
                    return Err(val_err("OpVariable missing operands"));
                }
                let var_id = inst[2];
                let sc = inst[3];
                parsed.var_storage.insert(var_id, sc);
                parsed.var_types.insert(var_id, inst[1]);
                if wc >= 5 {
                    check_defined_id(inst[4], bound, &defined_ids, "OpVariable initializer")?;
                }
                if in_function {
                    if sc != STORAGE_CLASS_FUNCTION {
                        return Err(val_err(format!(
                            "OpVariable inside function must use Function storage class (got {sc})"
                        )));
                    }
                    if !block_open || !in_entry_block || entry_vars_closed {
                        return Err(val_err(
                            "Function OpVariable must appear at the start of the function entry block",
                        ));
                    }
                } else if sc == STORAGE_CLASS_FUNCTION {
                    return Err(val_err("Function OpVariable cannot appear at module scope"));
                }
            }
            OP_FUNCTION => {
                if in_function {
                    return Err(val_err("nested OpFunction"));
                }
                if wc < 5 {
                    return Err(val_err("OpFunction missing operands"));
                }
                check_id(inst[4], bound, "OpFunction type")?;
                in_function = true;
                cur_fn_id = inst[2];
                defined_fns.insert(cur_fn_id);
                cur_fn_insts.clear();
                fn_has_blocks = false;
                in_entry_block = false;
                entry_vars_closed = false;
                block_open = false;
                pending_merge = None;
            }
            OP_FUNCTION_PARAMETER => {
                if !in_function || fn_has_blocks {
                    return Err(val_err(
                        "OpFunctionParameter must appear inside a function before the first OpLabel",
                    ));
                }
            }
            OP_FUNCTION_END => {
                if !in_function {
                    return Err(val_err("OpFunctionEnd outside a function"));
                }
                if block_open {
                    return Err(val_err("unterminated basic block before OpFunctionEnd"));
                }
                if pending_merge.is_some() {
                    return Err(val_err("dangling OpSelectionMerge/OpLoopMerge at OpFunctionEnd"));
                }
                parsed.functions.push(ParsedFunction {
                    id: cur_fn_id,
                    insts: std::mem::take(&mut cur_fn_insts),
                });
                in_function = false;
            }
            OP_LABEL => {
                if !in_function {
                    return Err(val_err("OpLabel outside a function"));
                }
                if block_open {
                    return Err(val_err("OpLabel started before previous block terminated"));
                }
                let lbl = inst[1];
                parsed.labels_in_fn.insert(lbl, cur_fn_id);
                in_entry_block = !fn_has_blocks;
                fn_has_blocks = true;
                entry_vars_closed = false;
                block_open = true;
            }
            _ => {}
        }

        if in_function && !matches!(op, OP_FUNCTION | OP_FUNCTION_PARAMETER | OP_FUNCTION_END) {
            if op != OP_LABEL && !block_open {
                return Err(val_err(format!("instruction {op} outside any basic block")));
            }
            if !matches!(op, OP_LABEL | OP_VARIABLE | OP_LINE | OP_NO_LINE) && in_entry_block {
                entry_vars_closed = true;
            }
            cur_fn_insts.push((op, inst.to_vec()));

            if let Some((merge_op, merge_lbl, cont_lbl)) = pending_merge.take() {
                let ok_follow = match merge_op {
                    OP_SELECTION_MERGE => matches!(op, OP_BRANCH_CONDITIONAL | OP_SWITCH),
                    OP_LOOP_MERGE => matches!(op, OP_BRANCH | OP_BRANCH_CONDITIONAL),
                    _ => false,
                };
                if !ok_follow {
                    return Err(val_err(format!(
                        "merge instruction {merge_op} must immediately precede a matching branch (got {op})"
                    )));
                }
                merge_checks.push((cur_fn_id, merge_lbl));
                if let Some(c) = cont_lbl {
                    merge_checks.push((cur_fn_id, c));
                }
            }

            match op {
                OP_SELECTION_MERGE => {
                    if wc < 3 {
                        return Err(val_err("OpSelectionMerge missing operands"));
                    }
                    check_id(inst[1], bound, "OpSelectionMerge target")?;
                    pending_merge = Some((OP_SELECTION_MERGE, inst[1], None));
                }
                OP_LOOP_MERGE => {
                    if wc < 4 {
                        return Err(val_err("OpLoopMerge missing operands"));
                    }
                    check_id(inst[1], bound, "OpLoopMerge merge block")?;
                    check_id(inst[2], bound, "OpLoopMerge continue block")?;
                    pending_merge = Some((OP_LOOP_MERGE, inst[1], Some(inst[2])));
                }
                OP_LOAD => {
                    if wc < 4 {
                        return Err(val_err("OpLoad missing operands"));
                    }
                    let ptr_id = inst[3];
                    check_defined_id(ptr_id, bound, &defined_ids, "OpLoad pointer")?;
                    if is_physical_storage_ptr(&parsed, ptr_id) {
                        let has_aligned = wc >= 6 && (inst[4] & MEMORY_ACCESS_ALIGNED) != 0 && inst[5].is_power_of_two();
                        if !has_aligned {
                            return Err(val_err(
                                "OpLoad on PhysicalStorageBuffer must carry valid `Aligned <pow2>` memory access",
                            ));
                        }
                    }
                }
                OP_STORE => {
                    if wc < 3 {
                        return Err(val_err("OpStore missing operands"));
                    }
                    let ptr_id = inst[1];
                    check_defined_id(ptr_id, bound, &defined_ids, "OpStore pointer")?;
                    check_defined_id(inst[2], bound, &defined_ids, "OpStore object")?;
                    if is_physical_storage_ptr(&parsed, ptr_id) {
                        let has_aligned = wc >= 5 && (inst[3] & MEMORY_ACCESS_ALIGNED) != 0 && inst[4].is_power_of_two();
                        if !has_aligned {
                            return Err(val_err(
                                "OpStore on PhysicalStorageBuffer must carry valid `Aligned <pow2>` memory access",
                            ));
                        }
                    }
                }
                OP_ACCESS_CHAIN | OP_IN_BOUNDS_ACCESS_CHAIN | OP_PTR_ACCESS_CHAIN | OP_IN_BOUNDS_PTR_ACCESS_CHAIN => {
                    for &oid in inst.get(3..).unwrap_or(&[]) {
                        check_defined_id(oid, bound, &defined_ids, "OpAccessChain operand")?;
                    }
                }
                OP_FUNCTION_CALL => {
                    if wc >= 4 {
                        check_id(inst[3], bound, "OpFunctionCall callee")?;
                        deferred_ids.push((inst[3], "OpFunctionCall callee"));
                        for &arg in &inst[4..] {
                            check_defined_id(arg, bound, &defined_ids, "OpFunctionCall argument")?;
                        }
                    }
                }
                OP_EXT_INST => {
                    if wc >= 5 {
                        check_defined_id(inst[3], bound, &defined_ids, "OpExtInst set")?;
                        for &arg in &inst[5..] {
                            check_defined_id(arg, bound, &defined_ids, "OpExtInst operand")?;
                        }
                    }
                }
                OP_VECTOR_SHUFFLE => {
                    if wc >= 5 {
                        check_defined_id(inst[3], bound, &defined_ids, "OpVectorShuffle vec1")?;
                        check_defined_id(inst[4], bound, &defined_ids, "OpVectorShuffle vec2")?;
                    }
                }
                OP_COMPOSITE_EXTRACT => {
                    if wc >= 4 {
                        check_defined_id(inst[3], bound, &defined_ids, "OpCompositeExtract composite")?;
                    }
                }
                OP_COMPOSITE_INSERT => {
                    if wc >= 5 {
                        check_defined_id(inst[3], bound, &defined_ids, "OpCompositeInsert object")?;
                        check_defined_id(inst[4], bound, &defined_ids, "OpCompositeInsert composite")?;
                    }
                }
                OP_VECTOR_EXTRACT_DYNAMIC | OP_VECTOR_INSERT_DYNAMIC | OP_COMPOSITE_CONSTRUCT
                | OP_COPY_OBJECT | OP_TRANSPOSE => {
                    for &oid in inst.get(3..).unwrap_or(&[]) {
                        check_defined_id(oid, bound, &defined_ids, "composite/vector operand")?;
                    }
                }
                OP_PHI => {
                    for &oid in inst.get(3..).unwrap_or(&[]) {
                        check_id(oid, bound, "OpPhi operand")?;
                        deferred_ids.push((oid, "OpPhi operand"));
                    }
                }
                109..=215 | 227 | 229..=242 => {
                    for &oid in inst.get(3..).unwrap_or(&[]) {
                        check_defined_id(oid, bound, &defined_ids, "instruction operand")?;
                    }
                }
                op if is_terminator(op) => {
                    if op == OP_BRANCH && wc >= 2 {
                        check_id(inst[1], bound, "OpBranch target")?;
                        deferred_ids.push((inst[1], "OpBranch target"));
                    } else if op == OP_BRANCH_CONDITIONAL && wc >= 4 {
                        check_defined_id(inst[1], bound, &defined_ids, "OpBranchConditional cond")?;
                        check_id(inst[2], bound, "OpBranchConditional true target")?;
                        check_id(inst[3], bound, "OpBranchConditional false target")?;
                        deferred_ids.push((inst[2], "OpBranchConditional true target"));
                        deferred_ids.push((inst[3], "OpBranchConditional false target"));
                    } else if op == OP_RETURN_VALUE && wc >= 2 {
                        check_defined_id(inst[1], bound, &defined_ids, "OpReturnValue value")?;
                    } else if op == OP_SWITCH && wc >= 3 {
                        check_defined_id(inst[1], bound, &defined_ids, "OpSwitch selector")?;
                        check_id(inst[2], bound, "OpSwitch default")?;
                        deferred_ids.push((inst[2], "OpSwitch default"));
                        for pair in inst[3..].as_chunks::<2>().0 {
                            check_id(pair[1], bound, "OpSwitch target")?;
                            deferred_ids.push((pair[1], "OpSwitch target"));
                        }
                    }
                    block_open = false;
                }
                _ => {}
            }
        }
    }

    if in_function {
        return Err(val_err("unclosed OpFunction at end of SPIR-V stream"));
    }
    if memory_model_count != 1 {
        return Err(val_err(format!("expected 1 OpMemoryModel, found {memory_model_count}")));
    }
    if parsed.entry_points.is_empty() {
        return Err(val_err("SPIR-V module has no OpEntryPoint"));
    }

    for (id, ctx) in deferred_ids {
        check_defined_id(id, bound, &defined_ids, ctx)?;
    }

    for (fn_id, target_lbl) in merge_checks {
        if parsed.labels_in_fn.get(&target_lbl) != Some(&fn_id) {
            return Err(val_err(format!(
                "merge target label {target_lbl} is not a label in function {fn_id}"
            )));
        }
    }

    let mut iface_locs = BTreeSet::new();
    let mut execution_models = Vec::with_capacity(parsed.entry_points.len());
    for &(exec_model, fn_id, ref iface) in &parsed.entry_points {
        execution_models.push(exec_model);
        if !defined_fns.contains(&fn_id) {
            return Err(val_err(format!("OpEntryPoint references undefined function {fn_id}")));
        }
        for &vid in iface {
            let Some(&sc) = parsed.var_storage.get(&vid) else {
                return Err(val_err(format!("OpEntryPoint interface {vid} is not an OpVariable")));
            };
            if sc == STORAGE_CLASS_INPUT || sc == STORAGE_CLASS_OUTPUT {
                if let Some(&loc) = parsed.locations.get(&vid) {
                    iface_locs.insert(loc);
                }
            }
            if exec_model == EXECUTION_MODEL_FRAGMENT
                && sc == STORAGE_CLASS_INPUT
                && !parsed.builtin_ids.contains(&vid)
                && !parsed.flat_ids.contains(&vid)
            {
                if let Some(&ptr_ty) = parsed.var_types.get(&vid) {
                    if let Some(&(_, pointee)) = parsed.ptr_types.get(&ptr_ty) {
                        if contains_int_type(pointee, &parsed, &mut BTreeSet::new()) {
                            return Err(val_err(format!(
                                "Fragment integer input variable {vid} must be decorated Flat (VUID-StandaloneSpirv-Flat-04744)"
                            )));
                        }
                    }
                }
            }
        }
    }

    let has_bda = parsed.capabilities.contains(&CAP_PHYSICAL_STORAGE_BUFFER_ADDRESSES);
    let has_bindless = parsed.capabilities.iter().any(|c| {
        matches!(
            *c,
            CAP_SHADER_NON_UNIFORM
                | CAP_RUNTIME_DESCRIPTOR_ARRAY
                | CAP_SAMPLED_IMAGE_ARRAY_NON_UNIFORM_INDEXING
        )
    });

    Ok((
        SpirvSummary {
            version_major,
            version_minor,
            bound,
            instruction_count,
            capabilities: parsed.capabilities.clone(),
            has_bda,
            has_bindless,
            entry_point_count: parsed.entry_points.len(),
            execution_models,
            interface_locations: iface_locs.into_iter().collect(),
        },
        parsed,
    ))
}

fn is_physical_storage_ptr(parsed: &ParsedModule, ptr_id: u32) -> bool {
    let Some(&ptr_ty) = parsed.result_types.get(&ptr_id) else {
        return false;
    };
    matches!(parsed.ptr_types.get(&ptr_ty), Some(&(STORAGE_CLASS_PHYSICAL_STORAGE_BUFFER, _)))
}

fn clean_fn_name(raw: &str) -> &str {
    raw.split('(').next().unwrap_or(raw)
}

fn stage_stem(name: &str) -> &str {
    let base = name.rsplit(['/', '\\']).next().unwrap_or(name);
    let base = base.strip_suffix(".spv").unwrap_or(base);
    base.strip_suffix(".spesh").unwrap_or(base)
}

fn check_forbid_loc4(parsed: &ParsedModule, label: &str) -> Result<(), ShaderError> {
    for (&var_id, &loc) in &parsed.locations {
        if loc == 4 && parsed.var_storage.get(&var_id) == Some(&STORAGE_CLASS_INPUT) {
            return Err(val_err(format!(
                "Intel RaptorLake guard ({label}): Location 4 (v_tint) must not be declared"
            )));
        }
    }
    for (_, _, iface) in &parsed.entry_points {
        for &vid in iface {
            if parsed.var_storage.get(&vid) == Some(&STORAGE_CLASS_INPUT)
                && parsed.locations.get(&vid) == Some(&4)
            {
                return Err(val_err(format!(
                    "Intel RaptorLake guard ({label}): Location 4 (v_tint) must not appear in OpEntryPoint"
                )));
            }
        }
    }
    Ok(())
}

/// Unconditionally enforces custom surface Intel RaptorLake guard (`Location 4` / `v_tint` absent).
pub fn check_custom_surface_guards(bytes: &[u8]) -> Result<(), ShaderError> {
    let (_, parsed) = validate_and_parse(bytes)?;
    check_forbid_loc4(&parsed, "custom_surface")
}

/// Enforces Intel RaptorLake iGPU driver workarounds at the SPIR-V binary level.
pub fn check_raptorlake_guards(name: &str, bytes: &[u8]) -> Result<(), ShaderError> {
    let (_, parsed) = validate_and_parse(bytes)?;
    let stem = stage_stem(name);

    // 1. Textured mesh / hair / custom surface shaders must NEVER declare or reference Location 4 (v_tint).
    let forbid_loc4 = matches!(stem, "mesh_tex.frag" | "mesh_tex_form.frag" | "hair_tex.frag")
        || stem == "surface"
        || stem.contains("custom_surface");
    if forbid_loc4 {
        check_forbid_loc4(&parsed, stem)?;
    }

    // 2. mesh.frag: Location 4 (v_tint) must NEVER be reachable from shade_glass, shade_blob_shadow,
    //    or shade_lava_lamp (nor loaded directly outside tint/shade_lit).
    if stem == "mesh.frag" {
        let loc4_inputs: BTreeSet<u32> = parsed
            .locations
            .iter()
            .filter_map(|(&vid, &loc)| {
                (loc == 4 && parsed.var_storage.get(&vid) == Some(&STORAGE_CLASS_INPUT)).then_some(vid)
            })
            .collect();

        if !loc4_inputs.is_empty() {
            let mut fn_loads_loc4: BTreeMap<u32, bool> = BTreeMap::new();
            let mut call_graph: BTreeMap<u32, Vec<u32>> = BTreeMap::new();
            for func in &parsed.functions {
                let mut derived = loc4_inputs.clone();
                let mut direct_load = false;
                for (op, inst) in &func.insts {
                    match *op {
                        OP_ACCESS_CHAIN
                        | OP_IN_BOUNDS_ACCESS_CHAIN
                        | OP_PTR_ACCESS_CHAIN
                        | OP_IN_BOUNDS_PTR_ACCESS_CHAIN
                        | OP_COPY_OBJECT
                            if inst.len() >= 4 && derived.contains(&inst[3]) =>
                        {
                            derived.insert(inst[2]);
                        }
                        OP_LOAD if inst.len() >= 4 && derived.contains(&inst[3]) => {
                            direct_load = true;
                        }
                        OP_FUNCTION_CALL if inst.len() >= 4 => {
                            call_graph.entry(func.id).or_default().push(inst[3]);
                        }
                        _ => {}
                    }
                }
                fn_loads_loc4.insert(func.id, direct_load);
            }

            for func in &parsed.functions {
                let fname = parsed.fn_names.get(&func.id).map(|s| clean_fn_name(s.as_str())).unwrap_or("");
                if matches!(fname, "shade_glass" | "shade_blob_shadow" | "shade_lava_lamp")
                    && can_reach_loc4(func.id, &fn_loads_loc4, &call_graph)
                {
                    return Err(val_err(format!(
                        "Intel RaptorLake guard (mesh.frag): `{fname}` must never load Location 4 (v_tint)"
                    )));
                }
                if fn_loads_loc4.get(&func.id).copied().unwrap_or(false)
                    && !fname.is_empty()
                    && !matches!(fname, "tint" | "shade_lit")
                {
                    return Err(val_err(format!(
                        "Intel RaptorLake guard (mesh.frag): Location 4 (v_tint) loaded inside `{fname}` (only `tint`/`shade_lit` allowed)"
                    )));
                }
            }
        }
    }

    // 3. GI volume/corner loops must preserve DontUnroll (0x2) in OpLoopMerge.
    let explicit_gi = stem.contains("gi_ambient") || stem.contains("gi_volume") || stem.contains("gi_hidden_mean");
    let mut saw_explicit_gi_loop = false;
    for func in &parsed.functions {
        let fname = parsed.fn_names.get(&func.id).map(|s| clean_fn_name(s.as_str())).unwrap_or("");
        let is_gi_fn = matches!(fname, "gi_volume" | "gi_hidden_mean" | "gi_ambient");
        if is_gi_fn || explicit_gi {
            for (op, inst) in &func.insts {
                if *op == OP_LOOP_MERGE {
                    saw_explicit_gi_loop = true;
                    let loop_ctrl = inst.get(3).copied().unwrap_or(0);
                    if (loop_ctrl & LOOP_CONTROL_DONT_UNROLL) == 0 {
                        let label = if fname.is_empty() { stem } else { fname };
                        return Err(val_err(format!(
                            "Intel RaptorLake guard ({label}): GI OpLoopMerge must set DontUnroll (0x2)"
                        )));
                    }
                }
            }
        }
    }
    if explicit_gi && !saw_explicit_gi_loop {
        return Err(val_err(format!(
            "Intel RaptorLake guard ({stem}): expected GI loop with OpLoopMerge DontUnroll (0x2)"
        )));
    }

    Ok(())
}

fn can_reach_loc4(
    start: u32,
    direct: &BTreeMap<u32, bool>,
    call_graph: &BTreeMap<u32, Vec<u32>>,
) -> bool {
    let mut visited = BTreeSet::new();
    let mut stack = vec![start];
    while let Some(fid) = stack.pop() {
        if !visited.insert(fid) {
            continue;
        }
        if direct.get(&fid).copied().unwrap_or(false) {
            return true;
        }
        if let Some(callees) = call_graph.get(&fid) {
            stack.extend_from_slice(callees);
        }
    }
    false
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::compile_source;
    use crate::resolve::EmptyLoader;
    use crate::CompileOptions;

    fn words_to_bytes(words: &[u32]) -> Vec<u8> {
        let mut b = Vec::with_capacity(words.len() * 4);
        for w in words {
            b.extend_from_slice(&w.to_le_bytes());
        }
        b
    }

    #[test]
    fn validates_and_rejects_malformed_spirv() {
        let src = r#"
            #[out(0)] out_color: vec4;
            #[stage(fragment)]
            fn main() { out_color = vec4(1.0); }
        "#;
        let compiled = compile_source("ok.frag.spesh", src, &CompileOptions::default(), &EmptyLoader).unwrap();
        let summary = spirv_validate(&compiled.spirv).unwrap();
        assert_eq!((summary.version_major, summary.version_minor), (1, 6));
        assert_eq!(summary.entry_point_count, 1);
        assert_eq!(summary.interface_locations, vec![0]);

        // Bad magic
        let mut bad_magic = compiled.spirv.clone();
        bad_magic[0] ^= 0xff;
        assert_eq!(spirv_validate(&bad_magic).unwrap_err().diagnostics[0].code, ErrorCode::SpirvValidate);

        // Unaligned byte length
        let mut unaligned = compiled.spirv.clone();
        unaligned.push(0);
        assert_eq!(spirv_validate(&unaligned).unwrap_err().diagnostics[0].code, ErrorCode::SpirvValidate);

        // Missing Aligned on PhysicalStorageBuffer OpLoad
        let bad_bda = words_to_bytes(&[
            0x0723_0203, 0x0001_0600, 0, 12, 0,
            (2 << 16) | 17, 1, // OpCapability Shader
            (2 << 16) | 17, 5347, // OpCapability PhysicalStorageBufferAddresses
            (3 << 16) | 14, 5348, 1, // OpMemoryModel PhysicalStorageBuffer64 GLSL450
            (4 << 16) | 15, 4, 9, 0x006e_696d, // OpEntryPoint Fragment %9 "min"
            (3 << 16) | 16, 9, 7, // OpExecutionMode %9 OriginUpperLeft
            (2 << 16) | 19, 1, // %1 = OpTypeVoid
            (3 << 16) | 21, 2, 32, 0, // %2 = u32 (note: word count 4!)
        ]);
        assert!(spirv_validate(&bad_bda).is_err());

        // Construct valid header + missing Aligned on PhysicalStorageBuffer OpLoad
        let no_align_bda = words_to_bytes(&[
            0x0723_0203, 0x0001_0600, 0, 14, 0,
            (2 << 16) | 17, 1,
            (2 << 16) | 17, 5347,
            (3 << 16) | 14, 5348, 1,
            (4 << 16) | 15, 4, 10, 0x0000_006d,
            (3 << 16) | 16, 10, 7,
            (2 << 16) | 19, 1,
            (4 << 16) | 21, 2, 32, 0,
            (4 << 16) | 32, 3, 5349, 2, // %3 = ptr PhysicalStorageBuffer u32
            (3 << 16) | 33, 4, 1, // %4 = fn () -> void
            (4 << 16) | 33, 5, 1, 3, // %5 = fn (ptr) -> void
            (5 << 16) | 54, 1, 10, 0, 5, // %10 = OpFunction(ptr)
            (3 << 16) | 55, 3, 11, // %11 = OpFunctionParameter
            (2 << 16) | 248, 12, // %12 = OpLabel
            (4 << 16) | 61, 2, 13, 11, // %13 = OpLoad %2 %11 (NO Aligned!)
            (1 << 16) | 253, // OpReturn
            (1 << 16) | 56, // OpFunctionEnd
        ]);
        let err = spirv_validate(&no_align_bda).unwrap_err();
        assert!(err.diagnostics[0].message.contains("Aligned"));
    }

    #[test]
    fn raptorlake_guards_enforce_v_tint_and_gi_dont_unroll() {
        // 1. mesh_tex.frag: dead v_tint is eliminated -> passes; live v_tint -> fails.
        let tex_ok = r#"
            #[in(0)] v_world: vec3;
            #[in(4)] v_tint: vec4;
            #[in(5)] v_uv: vec2;
            #[out(0)] out_color: vec4;
            #[stage(fragment)]
            fn main() { out_color = vec4(v_world, v_uv.x); }
        "#;
        let ok_bin = compile_source("mesh_tex.frag.spesh", tex_ok, &CompileOptions::default(), &EmptyLoader).unwrap();
        check_raptorlake_guards("mesh_tex.frag", &ok_bin.spirv).unwrap();
        assert!(!ok_bin.spirv_summary.interface_locations.contains(&4));

        let tex_bad = r#"
            #[in(4)] v_tint: vec4;
            #[out(0)] out_color: vec4;
            #[stage(fragment)]
            fn main() { out_color = v_tint; }
        "#;
        let bad_bin = compile_source("mesh_tex.frag.spesh", tex_bad, &CompileOptions::default(), &EmptyLoader).unwrap();
        assert!(check_raptorlake_guards("mesh_tex.frag", &bad_bin.spirv).is_err());
        assert!(check_raptorlake_guards("hair_tex.frag", &bad_bin.spirv).is_err());
        check_raptorlake_guards("hair_tex.frag", &ok_bin.spirv).unwrap();

        // 2. mesh.frag: v_tint allowed in tint()/shade_lit(), forbidden in shade_glass().
        let mesh_ok = r#"
            #[in(4)] v_tint: vec4;
            #[push] struct Push { mat: u32 }
            #[out(0)] out_color: vec4;
            fn tint() -> vec4 { return v_tint; }
            fn shade_lit() -> vec4 { return tint(); }
            fn shade_glass() -> vec4 { return vec4(0.5); }
            #[stage(fragment)]
            fn main() {
                if pc.mat == 0u { out_color = shade_lit(); }
                else { out_color = shade_glass(); }
            }
        "#;
        let mok = compile_source("mesh.frag.spesh", mesh_ok, &CompileOptions::default(), &EmptyLoader).unwrap();
        check_raptorlake_guards("mesh.frag", &mok.spirv).unwrap();

        let mesh_bad = r#"
            #[in(4)] v_tint: vec4;
            #[out(0)] out_color: vec4;
            fn tint() -> vec4 { return v_tint; }
            fn shade_glass() -> vec4 { return tint(); }
            #[stage(fragment)]
            fn main() { out_color = shade_glass(); }
        "#;
        let mbad = compile_source("mesh.frag.spesh", mesh_bad, &CompileOptions::default(), &EmptyLoader).unwrap();
        assert!(check_raptorlake_guards("mesh.frag", &mbad.spirv).is_err());

        // 3. GI loops must keep DontUnroll (0x2), while gi_ambient_lean may use Unroll.
        let gi_ok = r#"
            #[out(0)] out_color: vec4;
            fn gi_volume() -> i32 {
                let mut best: i32 = -1;
                #[dont_unroll]
                for i in 0..4 {
                    best = i;
                }
                return best;
            }
            fn gi_ambient_lean() -> f32 {
                let mut acc: f32 = 0.0;
                #[unroll]
                for c in 0..8 {
                    acc += f32(c);
                }
                return acc;
            }
            #[stage(fragment)]
            fn main() { out_color = vec4(f32(gi_volume()), gi_ambient_lean(), 0.0, 1.0); }
        "#;
        let gok = compile_source("mesh.frag.spesh", gi_ok, &CompileOptions::default(), &EmptyLoader).unwrap();
        check_raptorlake_guards("mesh.frag", &gok.spirv).unwrap();

        let gi_bad = gi_ok.replace("#[dont_unroll]", "#[unroll]");
        let gbad = compile_source("mesh.frag.spesh", &gi_bad, &CompileOptions::default(), &EmptyLoader).unwrap();
        assert!(check_raptorlake_guards("mesh.frag", &gbad.spirv).is_err());

        // 4. check_custom_surface_guards + execution_models + Flat integer fragment input + undefined ID checks
        assert_eq!(ok_bin.spirv_summary.execution_models, vec![4]);
        check_custom_surface_guards(&ok_bin.spirv).unwrap();
        assert!(check_custom_surface_guards(&bad_bin.spirv).is_err());

        // Unterminated OpEntryPoint name string
        let unterminated = words_to_bytes(&[
            0x0723_0203, 0x0001_0600, 0, 5, 0,
            (2 << 16) | 17, 1,
            (3 << 16) | 14, 0, 1,
            (4 << 16) | 15, 4, 2, 0x6162_6364,
        ]);
        assert!(spirv_validate(&unterminated).is_err());

        // Undefined ID operand in OpReturnValue
        let undef_id = words_to_bytes(&[
            0x0723_0203, 0x0001_0600, 0, 10, 0,
            (2 << 16) | 17, 1,
            (3 << 16) | 14, 0, 1,
            (4 << 16) | 15, 4, 4, 0x0000_006d,
            (3 << 16) | 16, 4, 7,
            (2 << 16) | 19, 1,
            (3 << 16) | 33, 2, 1,
            (5 << 16) | 54, 1, 4, 0, 2,
            (2 << 16) | 248, 3,
            (2 << 16) | 254, 9, // OpReturnValue %9 (never defined!)
            (1 << 16) | 56,
        ]);
        assert!(spirv_validate(&undef_id).is_err());

        // Missing Flat on integer fragment input (VUID-StandaloneSpirv-Flat-04744)
        let missing_flat = words_to_bytes(&[
            0x0723_0203, 0x0001_0600, 0, 10, 0,
            (2 << 16) | 17, 1,
            (3 << 16) | 14, 0, 1,
            (5 << 16) | 15, 4, 6, 0x0000_006d, 5,
            (3 << 16) | 16, 6, 7,
            (4 << 16) | 71, 5, 30, 0, // Location 0 (no Flat!)
            (2 << 16) | 19, 1,
            (4 << 16) | 21, 2, 32, 0, // %2 = u32
            (4 << 16) | 32, 3, 1, 2, // %3 = ptr Input u32
            (3 << 16) | 33, 4, 1,
            (4 << 16) | 59, 3, 5, 1, // %5 = Input u32
            (5 << 16) | 54, 1, 6, 0, 4,
            (2 << 16) | 248, 7,
            (1 << 16) | 253,
            (1 << 16) | 56,
        ]);
        let flat_err = spirv_validate(&missing_flat).unwrap_err();
        assert!(flat_err.diagnostics[0].message.contains("Flat"));

        // Self-referential / forward-pointer OpTypeStruct with OpTypeForwardPointer passes spirv_validate
        let fwd_ptr_spv = words_to_bytes(&[
            0x0723_0203, 0x0001_0600, 0, 12, 0,
            (2 << 16) | 17, 1, // OpCapability Shader
            (2 << 16) | 17, 5347, // OpCapability PhysicalStorageBufferAddresses
            (3 << 16) | 14, 5348, 1, // OpMemoryModel PhysicalStorageBuffer64 GLSL450
            (4 << 16) | 15, 4, 10, 0x0000_006d, // OpEntryPoint Fragment %10 "m"
            (3 << 16) | 16, 10, 7, // OpExecutionMode %10 OriginUpperLeft
            (3 << 16) | 71, 6, 2, // OpDecorate %6 Block
            (5 << 16) | 72, 6, 0, 35, 0, // OpMemberDecorate %6 0 Offset 0
            (2 << 16) | 19, 1, // %1 = void
            (3 << 16) | 39, 5, 5349, // OpTypeForwardPointer %5 PhysicalStorageBuffer
            (3 << 16) | 30, 6, 5, // %6 = OpTypeStruct %5 (uses forward pointer %5!)
            (4 << 16) | 32, 5, 5349, 6, // %5 = OpTypePointer PhysicalStorageBuffer %6
            (3 << 16) | 33, 7, 1, // %7 = fn () -> void
            (5 << 16) | 54, 1, 10, 0, 7, // %10 = OpFunction
            (2 << 16) | 248, 11, // %11 = OpLabel
            (1 << 16) | 253, // OpReturn
            (1 << 16) | 56, // OpFunctionEnd
        ]);
        let fwd_summary = spirv_validate(&fwd_ptr_spv).unwrap();
        assert!(fwd_summary.has_bda);
    }
}

