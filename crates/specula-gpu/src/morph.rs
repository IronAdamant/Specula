//! Zero-dependency GPU Blendshape evaluator: CSR per-vertex delta packing, deterministic CPU
//! reference evaluation, and pure-Rust SPIR-V 1.6 compute shader assembly (`morph_eval.spesh`).
//!
//! Layout contract (matches `shaders/morph_eval.spesh`):
//! - Each vertex `v` owns its own slice `ranges[v] = (start, count)` in `deltas`.
//! - Each compute thread `v = gl_GlobalInvocationID.x` reads `deltas[start..start+count]` in
//!   strict ascending order, accumulates `pos += w * dpos` and `nrm += w * dnrm`, re-normalizes
//!   `nrm`, copies `color` verbatim, and writes directly to the target `MeshId` vertex buffer.
//! - Zero atomics, 100% deterministic float accumulation order across GPUs and CPU.

use crate::batch::Bounds;
use crate::{ErrorReason, GpuError, Vertex};
use std::mem::size_of;

/// Per-vertex sparse blendshape delta input tuple: `(shape_id, dpos, dnrm)`.
pub type MorphDeltaInput = (u32, [f32; 3], [f32; 3]);

/// Handle to an uploaded immutable morph source (base vertices + streams + CSR delta table).
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub struct MorphSourceId(pub u32);

/// Maximum number of blendshape / corrective combo weights supported in one dispatch.
pub const MAX_MORPH_SHAPES: usize = 256;

/// Compute shader workgroup size along X (`LocalSize 64 1 1`).
pub const MORPH_WORKGROUP_SIZE: u32 = 64;

/// Per-vertex CSR range entry (`std430`, 8 bytes).
#[repr(C)]
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct MorphRangeGpu {
    pub start: u32,
    pub count: u32,
}

/// One sparse blendshape delta (`std430`, 32 bytes = 8 × 32-bit words).
#[repr(C)]
#[derive(Clone, Copy, Debug, Default, PartialEq)]
pub struct MorphDeltaGpu {
    pub dpos: [f32; 3],
    pub shape: u32,
    pub dnrm: [f32; 3],
    pub _pad: u32,
}

/// Push constant block for `morph_eval` compute dispatch (48 bytes <= 128).
#[repr(C)]
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct MorphPush {
    pub base_verts: u64,
    pub dst_verts: u64,
    pub ranges: u64,
    pub deltas: u64,
    pub weights: u64,
    pub vert_count: u32,
    pub weight_count: u32,
}

const _: () = assert!(size_of::<Vertex>() == 28);
const _: () = assert!(size_of::<MorphRangeGpu>() == 8);
const _: () = assert!(size_of::<MorphDeltaGpu>() == 32);
const _: () = assert!(size_of::<MorphPush>() == 48);

/// Validated, GPU-ready CSR morph delta buffers and conservative displacement bound.
pub struct PackedMorphCsr {
    pub ranges: Vec<MorphRangeGpu>,
    pub deltas: Vec<MorphDeltaGpu>,
    /// Conservative upper bound on any vertex's position displacement magnitude at unit weights.
    pub max_displacement: f32,
}

/// Validate and pack per-vertex `(shape_id, dpos, dnrm)` slices into a CSR buffer pair.
pub fn pack_morph_csr(vert_count: usize, deltas_per_vert: &[&[MorphDeltaInput]]) -> Result<PackedMorphCsr, GpuError> {
    if deltas_per_vert.len() != vert_count {
        return Err(GpuError::rejected(
            ErrorReason::DataLength { given: deltas_per_vert.len() as u64, expected: vert_count as u64 },
            format!(
                "upload_morph_source: {} per-vertex delta slices for {vert_count} vertices",
                deltas_per_vert.len()
            ),
        ));
    }
    let total_deltas: usize = deltas_per_vert.iter().map(|s| s.len()).sum();
    if total_deltas > u32::MAX as usize {
        return Err(GpuError::new(format!("upload_morph_source: {total_deltas} deltas exceed u32 indexing")));
    }
    let mut ranges = Vec::with_capacity(vert_count);
    let mut deltas = Vec::with_capacity(total_deltas);
    let mut max_displacement = 0.0f32;
    for (v, slice) in deltas_per_vert.iter().enumerate() {
        let start = deltas.len() as u32;
        let mut vert_disp = 0.0f32;
        for &(shape, dpos, dnrm) in *slice {
            if shape as usize >= MAX_MORPH_SHAPES {
                return Err(GpuError::new(format!(
                    "upload_morph_source: vertex {v} names shape {shape} (max {})",
                    MAX_MORPH_SHAPES - 1
                )));
            }
            if !dpos.iter().chain(&dnrm).all(|x| x.is_finite()) {
                return Err(GpuError::new(format!(
                    "upload_morph_source: vertex {v} shape {shape} has non-finite delta"
                )));
            }
            let mag = (dpos[0] * dpos[0] + dpos[1] * dpos[1] + dpos[2] * dpos[2]).sqrt();
            vert_disp += mag;
            deltas.push(MorphDeltaGpu { dpos, shape, dnrm, _pad: 0 });
        }
        max_displacement = max_displacement.max(vert_disp);
        ranges.push(MorphRangeGpu { start, count: slice.len() as u32 });
    }
    Ok(PackedMorphCsr { ranges, deltas, max_displacement })
}

/// Expand mesh culling bounds conservatively by `pad` so morphed vertices are never falsely culled.
pub fn expand_bounds(mut b: Bounds, pad: f32) -> Bounds {
    if pad > 0.0 && pad.is_finite() {
        b.radius += pad;
        b.half = [b.half[0] + pad, b.half[1] + pad, b.half[2] + pad];
    }
    b
}

/// Validate a dispatch weight slice.
pub fn check_morph_weights(weights: &[f32]) -> Result<(), GpuError> {
    if weights.len() > MAX_MORPH_SHAPES {
        return Err(GpuError::new(format!(
            "dispatch_morph: {} weights exceed MAX_MORPH_SHAPES ({MAX_MORPH_SHAPES})",
            weights.len()
        )));
    }
    if let Some((i, &w)) = weights.iter().enumerate().find(|(_, w)| !w.is_finite()) {
        return Err(GpuError::new(format!("dispatch_morph: weight[{i}] is non-finite ({w})")));
    }
    Ok(())
}

/// Exact deterministic CPU reference evaluator matching `morph_eval_spirv()` step-for-step.
pub fn eval_morph_cpu(
    base: &[Vertex],
    ranges: &[MorphRangeGpu],
    deltas: &[MorphDeltaGpu],
    weights: &[f32],
) -> Vec<Vertex> {
    let mut out = Vec::with_capacity(base.len());
    for (v, &bv) in base.iter().enumerate() {
        let mut p = bv.position;
        let mut n = bv.normal;
        if let Some(r) = ranges.get(v) {
            let start = r.start as usize;
            let end = start.saturating_add(r.count as usize).min(deltas.len());
            for d in &deltas[start..end] {
                if let Some(&w) = weights.get(d.shape as usize) {
                    if w != 0.0 {
                        p[0] += w * d.dpos[0];
                        p[1] += w * d.dpos[1];
                        p[2] += w * d.dpos[2];
                        n[0] += w * d.dnrm[0];
                        n[1] += w * d.dnrm[1];
                        n[2] += w * d.dnrm[2];
                    }
                }
            }
        }
        let len2 = n[0] * n[0] + n[1] * n[1] + n[2] * n[2];
        if len2 > 1e-20 {
            let inv = 1.0 / len2.sqrt();
            n[0] *= inv;
            n[1] *= inv;
            n[2] *= inv;
        }
        out.push(Vertex { position: p, normal: n, color: bv.color });
    }
    out
}

// ---------------------------------------------------------------------------------------------
// Pure-Rust SPIR-V 1.6 compute shader assembler (`shaders/morph_eval.spesh`)
// ---------------------------------------------------------------------------------------------

struct SpvAsm {
    next_id: u32,
    header: Vec<u32>,
    decorations: Vec<u32>,
    types_globals: Vec<u32>,
    body: Vec<u32>,
}

impl SpvAsm {
    fn new() -> Self {
        SpvAsm { next_id: 1, header: Vec::new(), decorations: Vec::new(), types_globals: Vec::new(), body: Vec::new() }
    }

    fn id(&mut self) -> u32 {
        let i = self.next_id;
        self.next_id += 1;
        i
    }

    fn emit(dst: &mut Vec<u32>, op: u16, operands: &[u32]) {
        let wc = (operands.len() + 1) as u32;
        dst.push((wc << 16) | u32::from(op));
        dst.extend_from_slice(operands);
    }

    fn emit_str(dst: &mut Vec<u32>, op: u16, prefix: &[u32], s: &str, suffix: &[u32]) {
        let bytes = s.as_bytes();
        let word_count = (bytes.len() + 1).div_ceil(4);
        let mut ops = Vec::with_capacity(prefix.len() + word_count + suffix.len());
        ops.extend_from_slice(prefix);
        for chunk_i in 0..word_count {
            let mut w = 0u32;
            for b in 0..4 {
                let idx = chunk_i * 4 + b;
                let byte = if idx < bytes.len() { bytes[idx] } else { 0 };
                w |= u32::from(byte) << (b * 8);
            }
            ops.push(w);
        }
        ops.extend_from_slice(suffix);
        Self::emit(dst, op, &ops);
    }

    fn finish(self) -> Vec<u8> {
        let total_words = 5 + self.header.len() + self.decorations.len() + self.types_globals.len() + self.body.len();
        let mut words = Vec::with_capacity(total_words);
        words.push(0x0723_0203); // SPIR-V magic
        words.push(0x0001_0600); // SPIR-V 1.6 (Vulkan 1.3)
        words.push(0);           // generator
        words.push(self.next_id);
        words.push(0);           // schema
        words.extend_from_slice(&self.header);
        words.extend_from_slice(&self.decorations);
        words.extend_from_slice(&self.types_globals);
        words.extend_from_slice(&self.body);
        let mut bytes = Vec::with_capacity(words.len() * 4);
        for w in words {
            bytes.extend_from_slice(&w.to_le_bytes());
        }
        bytes
    }
}

/// Assemble the validated SPIR-V 1.6 compute binary implementing `shaders/morph_eval.spesh`.
///
/// Uses `PhysicalStorageBuffer64` + `GLCompute` with `LocalSize(64, 1, 1)` and 48-byte
/// `MorphPush` push constants (zero descriptor sets, zero atomics).
pub fn morph_eval_spirv() -> Vec<u8> {
    // SPIR-V opcodes & constants (SPIR-V 1.6 Unified Spec).
    const OP_EXTENSION: u16 = 10;
    const OP_EXT_INST_IMPORT: u16 = 11;
    const OP_EXT_INST: u16 = 12;
    const OP_MEMORY_MODEL: u16 = 14;
    const OP_ENTRY_POINT: u16 = 15;
    const OP_EXECUTION_MODE: u16 = 16;
    const OP_CAPABILITY: u16 = 17;
    const OP_TYPE_VOID: u16 = 19;
    const OP_TYPE_BOOL: u16 = 20;
    const OP_TYPE_INT: u16 = 21;
    const OP_TYPE_FLOAT: u16 = 22;
    const OP_TYPE_VECTOR: u16 = 23;
    const OP_TYPE_RUNTIME_ARRAY: u16 = 29;
    const OP_TYPE_STRUCT: u16 = 30;
    const OP_TYPE_POINTER: u16 = 32;
    const OP_TYPE_FUNCTION: u16 = 33;
    const OP_CONSTANT: u16 = 43;
    const OP_FUNCTION: u16 = 54;
    const OP_FUNCTION_END: u16 = 56;
    const OP_VARIABLE: u16 = 59;
    const OP_LOAD: u16 = 61;
    const OP_STORE: u16 = 62;
    const OP_ACCESS_CHAIN: u16 = 65;
    const OP_DECORATE: u16 = 71;
    const OP_MEMBER_DECORATE: u16 = 72;
    const OP_BITCAST: u16 = 124;
    const OP_IADD: u16 = 128;
    const OP_FADD: u16 = 129;
    const OP_IMUL: u16 = 132;
    const OP_FMUL: u16 = 133;
    const OP_FDIV: u16 = 136;
    const OP_ULESS_THAN: u16 = 176;
    const OP_FORD_NOT_EQUAL: u16 = 182;
    const OP_FORD_GREATER_THAN: u16 = 186;
    const OP_LOOP_MERGE: u16 = 246;
    const OP_SELECTION_MERGE: u16 = 247;
    const OP_LABEL: u16 = 248;
    const OP_BRANCH: u16 = 249;
    const OP_BRANCH_CONDITIONAL: u16 = 250;
    const OP_RETURN: u16 = 253;

    const CAP_SHADER: u32 = 1;
    const CAP_PSB: u32 = 5347;
    const ADDR_PSB64: u32 = 5348;
    const MEM_GLSL450: u32 = 1;
    const EXEC_GL_COMPUTE: u32 = 5;
    const MODE_LOCAL_SIZE: u32 = 17;
    const SC_INPUT: u32 = 1;
    const SC_FUNCTION: u32 = 7;
    const SC_PUSH: u32 = 9;
    const SC_PSB: u32 = 5349;
    const DEC_BLOCK: u32 = 2;
    const DEC_ARRAY_STRIDE: u32 = 6;
    const DEC_BUILTIN: u32 = 11;
    const DEC_OFFSET: u32 = 35;
    const BUILTIN_GLOBAL_INVOCATION_ID: u32 = 28;
    const MEM_ALIGNED: u32 = 2;
    const GLSL_SQRT: u32 = 31;

    let mut a = SpvAsm::new();

    // Reserve IDs for header declarations.
    let glsl = a.id();
    let main_fn = a.id();
    let var_gid = a.id();
    let var_pc = a.id();

    // Header: Capabilities, Extension, ExtInstImport, MemoryModel, EntryPoint, ExecutionMode.
    SpvAsm::emit(&mut a.header, OP_CAPABILITY, &[CAP_SHADER]);
    SpvAsm::emit(&mut a.header, OP_CAPABILITY, &[CAP_PSB]);
    SpvAsm::emit_str(&mut a.header, OP_EXTENSION, &[], "SPV_KHR_physical_storage_buffer", &[]);
    SpvAsm::emit_str(&mut a.header, OP_EXT_INST_IMPORT, &[glsl], "GLSL.std.450", &[]);
    SpvAsm::emit(&mut a.header, OP_MEMORY_MODEL, &[ADDR_PSB64, MEM_GLSL450]);
    SpvAsm::emit_str(&mut a.header, OP_ENTRY_POINT, &[EXEC_GL_COMPUTE, main_fn], "main", &[var_gid, var_pc]);
    SpvAsm::emit(&mut a.header, OP_EXECUTION_MODE, &[main_fn, MODE_LOCAL_SIZE, MORPH_WORKGROUP_SIZE, 1, 1]);

    // Types.
    let t_void = a.id();
    let t_fn = a.id();
    let t_bool = a.id();
    let t_u32 = a.id();
    let t_f32 = a.id();
    let t_v3u32 = a.id();
    let t_ptr_in_v3u32 = a.id();
    let t_ptr_in_u32 = a.id();
    let t_ptr_fn_f32 = a.id();
    let t_ptr_fn_u32 = a.id();
    let t_u32_rta = a.id();
    let t_u32_buf = a.id();
    let t_ptr_psb_buf = a.id();
    let t_ptr_psb_u32 = a.id();
    let t_push_block = a.id();
    let t_ptr_push_block = a.id();
    let t_ptr_push_psb_buf = a.id();
    let t_ptr_push_u32 = a.id();

    // Decorations.
    SpvAsm::emit(&mut a.decorations, OP_DECORATE, &[var_gid, DEC_BUILTIN, BUILTIN_GLOBAL_INVOCATION_ID]);
    SpvAsm::emit(&mut a.decorations, OP_DECORATE, &[t_u32_rta, DEC_ARRAY_STRIDE, 4]);
    SpvAsm::emit(&mut a.decorations, OP_DECORATE, &[t_u32_buf, DEC_BLOCK]);
    SpvAsm::emit(&mut a.decorations, OP_MEMBER_DECORATE, &[t_u32_buf, 0, DEC_OFFSET, 0]);
    SpvAsm::emit(&mut a.decorations, OP_DECORATE, &[t_push_block, DEC_BLOCK]);
    for (member, offset) in [(0u32, 0u32), (1, 8), (2, 16), (3, 24), (4, 32), (5, 40), (6, 44)] {
        SpvAsm::emit(&mut a.decorations, OP_MEMBER_DECORATE, &[t_push_block, member, DEC_OFFSET, offset]);
    }

    // Type definitions.
    let tg = &mut a.types_globals;
    SpvAsm::emit(tg, OP_TYPE_VOID, &[t_void]);
    SpvAsm::emit(tg, OP_TYPE_FUNCTION, &[t_fn, t_void]);
    SpvAsm::emit(tg, OP_TYPE_BOOL, &[t_bool]);
    SpvAsm::emit(tg, OP_TYPE_INT, &[t_u32, 32, 0]);
    SpvAsm::emit(tg, OP_TYPE_FLOAT, &[t_f32, 32]);
    SpvAsm::emit(tg, OP_TYPE_VECTOR, &[t_v3u32, t_u32, 3]);
    SpvAsm::emit(tg, OP_TYPE_POINTER, &[t_ptr_in_v3u32, SC_INPUT, t_v3u32]);
    SpvAsm::emit(tg, OP_TYPE_POINTER, &[t_ptr_in_u32, SC_INPUT, t_u32]);
    SpvAsm::emit(tg, OP_TYPE_POINTER, &[t_ptr_fn_f32, SC_FUNCTION, t_f32]);
    SpvAsm::emit(tg, OP_TYPE_POINTER, &[t_ptr_fn_u32, SC_FUNCTION, t_u32]);
    SpvAsm::emit(tg, OP_TYPE_RUNTIME_ARRAY, &[t_u32_rta, t_u32]);
    SpvAsm::emit(tg, OP_TYPE_STRUCT, &[t_u32_buf, t_u32_rta]);
    SpvAsm::emit(tg, OP_TYPE_POINTER, &[t_ptr_psb_buf, SC_PSB, t_u32_buf]);
    SpvAsm::emit(tg, OP_TYPE_POINTER, &[t_ptr_psb_u32, SC_PSB, t_u32]);
    SpvAsm::emit(
        tg,
        OP_TYPE_STRUCT,
        &[t_push_block, t_ptr_psb_buf, t_ptr_psb_buf, t_ptr_psb_buf, t_ptr_psb_buf, t_ptr_psb_buf, t_u32, t_u32],
    );
    SpvAsm::emit(tg, OP_TYPE_POINTER, &[t_ptr_push_block, SC_PUSH, t_push_block]);
    SpvAsm::emit(tg, OP_TYPE_POINTER, &[t_ptr_push_psb_buf, SC_PUSH, t_ptr_psb_buf]);
    SpvAsm::emit(tg, OP_TYPE_POINTER, &[t_ptr_push_u32, SC_PUSH, t_u32]);

    // Constants (u32: 0..=8; f32: 0.0, 1.0, 1e-20).
    let mut cu = [0u32; 9];
    for (val, slot) in cu.iter_mut().enumerate() {
        *slot = a.id();
        SpvAsm::emit(&mut a.types_globals, OP_CONSTANT, &[t_u32, *slot, val as u32]);
    }
    let c_f0 = a.id();
    let c_f1 = a.id();
    let c_feps = a.id();
    SpvAsm::emit(&mut a.types_globals, OP_CONSTANT, &[t_f32, c_f0, 0.0f32.to_bits()]);
    SpvAsm::emit(&mut a.types_globals, OP_CONSTANT, &[t_f32, c_f1, 1.0f32.to_bits()]);
    SpvAsm::emit(&mut a.types_globals, OP_CONSTANT, &[t_f32, c_feps, 1e-20f32.to_bits()]);

    // Global variables.
    SpvAsm::emit(&mut a.types_globals, OP_VARIABLE, &[t_ptr_in_v3u32, var_gid, SC_INPUT]);
    SpvAsm::emit(&mut a.types_globals, OP_VARIABLE, &[t_ptr_push_block, var_pc, SC_PUSH]);

    // Helper closures for clean emission into `a.body`.
    let load_buf_u32 = |a: &mut SpvAsm, buf_ptr: u32, idx: u32| -> u32 {
        let p = a.id();
        let v = a.id();
        SpvAsm::emit(&mut a.body, OP_ACCESS_CHAIN, &[t_ptr_psb_u32, p, buf_ptr, cu[0], idx]);
        SpvAsm::emit(&mut a.body, OP_LOAD, &[t_u32, v, p, MEM_ALIGNED, 4]);
        v
    };
    let load_buf_f32 = |a: &mut SpvAsm, buf_ptr: u32, idx: u32| -> u32 {
        let raw = load_buf_u32(a, buf_ptr, idx);
        let f = a.id();
        SpvAsm::emit(&mut a.body, OP_BITCAST, &[t_f32, f, raw]);
        f
    };
    let store_buf_u32 = |a: &mut SpvAsm, buf_ptr: u32, idx: u32, val: u32| {
        let p = a.id();
        SpvAsm::emit(&mut a.body, OP_ACCESS_CHAIN, &[t_ptr_psb_u32, p, buf_ptr, cu[0], idx]);
        SpvAsm::emit(&mut a.body, OP_STORE, &[p, val, MEM_ALIGNED, 4]);
    };
    let store_buf_f32 = |a: &mut SpvAsm, buf_ptr: u32, idx: u32, val_f: u32| {
        let raw = a.id();
        SpvAsm::emit(&mut a.body, OP_BITCAST, &[t_u32, raw, val_f]);
        store_buf_u32(a, buf_ptr, idx, raw);
    };
    let load_push_ptr = |a: &mut SpvAsm, field: usize| -> u32 {
        let p = a.id();
        let v = a.id();
        SpvAsm::emit(&mut a.body, OP_ACCESS_CHAIN, &[t_ptr_push_psb_buf, p, var_pc, cu[field]]);
        SpvAsm::emit(&mut a.body, OP_LOAD, &[t_ptr_psb_buf, v, p]);
        v
    };
    let load_push_u32 = |a: &mut SpvAsm, field: usize| -> u32 {
        let p = a.id();
        let v = a.id();
        SpvAsm::emit(&mut a.body, OP_ACCESS_CHAIN, &[t_ptr_push_u32, p, var_pc, cu[field]]);
        SpvAsm::emit(&mut a.body, OP_LOAD, &[t_u32, v, p]);
        v
    };
    let uadd = |a: &mut SpvAsm, x: u32, y: u32| -> u32 {
        let r = a.id();
        SpvAsm::emit(&mut a.body, OP_IADD, &[t_u32, r, x, y]);
        r
    };
    let umul = |a: &mut SpvAsm, x: u32, y: u32| -> u32 {
        let r = a.id();
        SpvAsm::emit(&mut a.body, OP_IMUL, &[t_u32, r, x, y]);
        r
    };

    // Labels.
    let lbl_entry = a.id();
    let lbl_body = a.id();
    let lbl_loop_hdr = a.id();
    let lbl_loop_body = a.id();
    let lbl_apply_chk = a.id();
    let lbl_apply = a.id();
    let lbl_apply_done = a.id();
    let lbl_shape_done = a.id();
    let lbl_loop_cont = a.id();
    let lbl_loop_after = a.id();
    let lbl_do_norm = a.id();
    let lbl_norm_done = a.id();
    let lbl_exit = a.id();

    // Function main()
    SpvAsm::emit(&mut a.body, OP_FUNCTION, &[t_void, main_fn, 0, t_fn]);
    SpvAsm::emit(&mut a.body, OP_LABEL, &[lbl_entry]);

    // Function-scope OpVariables (must lead entry block).
    let mut v_acc = [0u32; 6]; // px, py, pz, nx, ny, nz
    for slot in &mut v_acc {
        *slot = a.id();
        SpvAsm::emit(&mut a.body, OP_VARIABLE, &[t_ptr_fn_f32, *slot, SC_FUNCTION]);
    }
    let v_i = a.id();
    SpvAsm::emit(&mut a.body, OP_VARIABLE, &[t_ptr_fn_u32, v_i, SC_FUNCTION]);

    // gid_x = gl_GlobalInvocationID.x
    let p_gid_x = a.id();
    let gid_x = a.id();
    SpvAsm::emit(&mut a.body, OP_ACCESS_CHAIN, &[t_ptr_in_u32, p_gid_x, var_gid, cu[0]]);
    SpvAsm::emit(&mut a.body, OP_LOAD, &[t_u32, gid_x, p_gid_x]);
    let vert_count = load_push_u32(&mut a, 5);
    let in_bounds = a.id();
    SpvAsm::emit(&mut a.body, OP_ULESS_THAN, &[t_bool, in_bounds, gid_x, vert_count]);
    SpvAsm::emit(&mut a.body, OP_SELECTION_MERGE, &[lbl_exit, 0]);
    SpvAsm::emit(&mut a.body, OP_BRANCH_CONDITIONAL, &[in_bounds, lbl_body, lbl_exit]);

    // Body: load base vertex + CSR range.
    SpvAsm::emit(&mut a.body, OP_LABEL, &[lbl_body]);
    let base_ptr = load_push_ptr(&mut a, 0);
    let dst_ptr = load_push_ptr(&mut a, 1);
    let ranges_ptr = load_push_ptr(&mut a, 2);
    let deltas_ptr = load_push_ptr(&mut a, 3);
    let weights_ptr = load_push_ptr(&mut a, 4);
    let weight_count = load_push_u32(&mut a, 6);

    let base_idx = umul(&mut a, gid_x, cu[7]);
    for k in 0..6 {
        let idx = if k == 0 { base_idx } else { uadd(&mut a, base_idx, cu[k]) };
        let val = load_buf_f32(&mut a, base_ptr, idx);
        SpvAsm::emit(&mut a.body, OP_STORE, &[v_acc[k], val]);
    }
    let col_idx = uadd(&mut a, base_idx, cu[6]);
    let col_val = load_buf_u32(&mut a, base_ptr, col_idx);

    let r_idx = umul(&mut a, gid_x, cu[2]);
    let r_start = load_buf_u32(&mut a, ranges_ptr, r_idx);
    let r_cnt_idx = uadd(&mut a, r_idx, cu[1]);
    let r_count = load_buf_u32(&mut a, ranges_ptr, r_cnt_idx);
    let r_end = uadd(&mut a, r_start, r_count);
    SpvAsm::emit(&mut a.body, OP_STORE, &[v_i, r_start]);
    SpvAsm::emit(&mut a.body, OP_BRANCH, &[lbl_loop_hdr]);

    // Loop header: while i < end
    SpvAsm::emit(&mut a.body, OP_LABEL, &[lbl_loop_hdr]);
    let cur_i = a.id();
    SpvAsm::emit(&mut a.body, OP_LOAD, &[t_u32, cur_i, v_i]);
    let loop_cond = a.id();
    SpvAsm::emit(&mut a.body, OP_ULESS_THAN, &[t_bool, loop_cond, cur_i, r_end]);
    SpvAsm::emit(&mut a.body, OP_LOOP_MERGE, &[lbl_loop_after, lbl_loop_cont, 0]);
    SpvAsm::emit(&mut a.body, OP_BRANCH_CONDITIONAL, &[loop_cond, lbl_loop_body, lbl_loop_after]);

    // Loop body: read delta shape and check weight_count
    SpvAsm::emit(&mut a.body, OP_LABEL, &[lbl_loop_body]);
    let d_idx = umul(&mut a, cur_i, cu[8]);
    let shape_idx = uadd(&mut a, d_idx, cu[3]);
    let shape = load_buf_u32(&mut a, deltas_ptr, shape_idx);
    let shape_ok = a.id();
    SpvAsm::emit(&mut a.body, OP_ULESS_THAN, &[t_bool, shape_ok, shape, weight_count]);
    SpvAsm::emit(&mut a.body, OP_SELECTION_MERGE, &[lbl_shape_done, 0]);
    SpvAsm::emit(&mut a.body, OP_BRANCH_CONDITIONAL, &[shape_ok, lbl_apply_chk, lbl_shape_done]);

    // Check w != 0.0
    SpvAsm::emit(&mut a.body, OP_LABEL, &[lbl_apply_chk]);
    let w = load_buf_f32(&mut a, weights_ptr, shape);
    let w_nz = a.id();
    SpvAsm::emit(&mut a.body, OP_FORD_NOT_EQUAL, &[t_bool, w_nz, w, c_f0]);
    SpvAsm::emit(&mut a.body, OP_SELECTION_MERGE, &[lbl_apply_done, 0]);
    SpvAsm::emit(&mut a.body, OP_BRANCH_CONDITIONAL, &[w_nz, lbl_apply, lbl_apply_done]);

    // Accumulate dpos (words 0,1,2) and dnrm (words 4,5,6)
    SpvAsm::emit(&mut a.body, OP_LABEL, &[lbl_apply]);
    for (acc_i, word_off) in [0usize, 1, 2, 4, 5, 6].into_iter().enumerate() {
        let idx = if word_off == 0 { d_idx } else { uadd(&mut a, d_idx, cu[word_off]) };
        let dv = load_buf_f32(&mut a, deltas_ptr, idx);
        let cur = a.id();
        let prod = a.id();
        let sum = a.id();
        SpvAsm::emit(&mut a.body, OP_LOAD, &[t_f32, cur, v_acc[acc_i]]);
        SpvAsm::emit(&mut a.body, OP_FMUL, &[t_f32, prod, w, dv]);
        SpvAsm::emit(&mut a.body, OP_FADD, &[t_f32, sum, cur, prod]);
        SpvAsm::emit(&mut a.body, OP_STORE, &[v_acc[acc_i], sum]);
    }
    SpvAsm::emit(&mut a.body, OP_BRANCH, &[lbl_apply_done]);

    SpvAsm::emit(&mut a.body, OP_LABEL, &[lbl_apply_done]);
    SpvAsm::emit(&mut a.body, OP_BRANCH, &[lbl_shape_done]);

    SpvAsm::emit(&mut a.body, OP_LABEL, &[lbl_shape_done]);
    SpvAsm::emit(&mut a.body, OP_BRANCH, &[lbl_loop_cont]);

    // Continue block: i += 1
    SpvAsm::emit(&mut a.body, OP_LABEL, &[lbl_loop_cont]);
    let next_i = uadd(&mut a, cur_i, cu[1]);
    SpvAsm::emit(&mut a.body, OP_STORE, &[v_i, next_i]);
    SpvAsm::emit(&mut a.body, OP_BRANCH, &[lbl_loop_hdr]);

    // After loop: re-normalize normal if len2 > 1e-20
    SpvAsm::emit(&mut a.body, OP_LABEL, &[lbl_loop_after]);
    let mut n = [0u32; 3];
    for k in 0..3 {
        n[k] = a.id();
        SpvAsm::emit(&mut a.body, OP_LOAD, &[t_f32, n[k], v_acc[3 + k]]);
    }
    let nx2 = a.id();
    let ny2 = a.id();
    let nz2 = a.id();
    let s0 = a.id();
    let len2 = a.id();
    SpvAsm::emit(&mut a.body, OP_FMUL, &[t_f32, nx2, n[0], n[0]]);
    SpvAsm::emit(&mut a.body, OP_FMUL, &[t_f32, ny2, n[1], n[1]]);
    SpvAsm::emit(&mut a.body, OP_FMUL, &[t_f32, nz2, n[2], n[2]]);
    SpvAsm::emit(&mut a.body, OP_FADD, &[t_f32, s0, nx2, ny2]);
    SpvAsm::emit(&mut a.body, OP_FADD, &[t_f32, len2, s0, nz2]);
    let has_len = a.id();
    SpvAsm::emit(&mut a.body, OP_FORD_GREATER_THAN, &[t_bool, has_len, len2, c_feps]);
    SpvAsm::emit(&mut a.body, OP_SELECTION_MERGE, &[lbl_norm_done, 0]);
    SpvAsm::emit(&mut a.body, OP_BRANCH_CONDITIONAL, &[has_len, lbl_do_norm, lbl_norm_done]);

    SpvAsm::emit(&mut a.body, OP_LABEL, &[lbl_do_norm]);
    let len = a.id();
    let inv = a.id();
    SpvAsm::emit(&mut a.body, OP_EXT_INST, &[t_f32, len, glsl, GLSL_SQRT, len2]);
    SpvAsm::emit(&mut a.body, OP_FDIV, &[t_f32, inv, c_f1, len]);
    for k in 0..3 {
        let scaled = a.id();
        SpvAsm::emit(&mut a.body, OP_FMUL, &[t_f32, scaled, n[k], inv]);
        SpvAsm::emit(&mut a.body, OP_STORE, &[v_acc[3 + k], scaled]);
    }
    SpvAsm::emit(&mut a.body, OP_BRANCH, &[lbl_norm_done]);

    // Store morphed vertex to dst_verts.
    SpvAsm::emit(&mut a.body, OP_LABEL, &[lbl_norm_done]);
    for k in 0..6 {
        let idx = if k == 0 { base_idx } else { uadd(&mut a, base_idx, cu[k]) };
        let val = a.id();
        SpvAsm::emit(&mut a.body, OP_LOAD, &[t_f32, val, v_acc[k]]);
        store_buf_f32(&mut a, dst_ptr, idx, val);
    }
    store_buf_u32(&mut a, dst_ptr, col_idx, col_val);
    SpvAsm::emit(&mut a.body, OP_BRANCH, &[lbl_exit]);

    SpvAsm::emit(&mut a.body, OP_LABEL, &[lbl_exit]);
    SpvAsm::emit(&mut a.body, OP_RETURN, &[]);
    SpvAsm::emit(&mut a.body, OP_FUNCTION_END, &[]);

    a.finish()
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn morph_eval_spirv_passes_structural_validation() {
        let spv = morph_eval_spirv();
        let summary = specula_shader::spirv_validate(&spv).expect("morph_eval SPIR-V must be structurally valid");
        assert!(summary.execution_models.contains(&5), "expected GLCompute (5), got {:?}", summary.execution_models);
    }

    #[test]
    fn csr_pack_and_cpu_eval_match_math() {
        let base = [
            Vertex::with_color([0.0, 0.0, 0.0], [0.0, 1.0, 0.0], [10, 20, 30, 255]),
            Vertex::with_color([1.0, 0.0, 0.0], [0.0, 1.0, 0.0], [40, 50, 60, 255]),
        ];
        let d0: &[(u32, [f32; 3], [f32; 3])] = &[(0, [0.5, 0.0, 0.0], [1.0, 0.0, 0.0]), (1, [0.0, 2.0, 0.0], [0.0, 0.0, 1.0])];
        let d1: &[(u32, [f32; 3], [f32; 3])] = &[];
        let packed = pack_morph_csr(2, &[d0, d1]).unwrap();
        assert_eq!(packed.ranges[0], MorphRangeGpu { start: 0, count: 2 });
        assert_eq!(packed.ranges[1], MorphRangeGpu { start: 2, count: 0 });
        assert_eq!(packed.deltas.len(), 2);
        assert!((packed.max_displacement - 2.5).abs() < 1e-6);

        let out = eval_morph_cpu(&base, &packed.ranges, &packed.deltas, &[0.5, 0.25]);
        assert!((out[0].position[0] - 0.25).abs() < 1e-6);
        assert!((out[0].position[1] - 0.5).abs() < 1e-6);
        assert_eq!(out[0].color, [10, 20, 30, 255]);
        let n = out[0].normal;
        let len = (n[0] * n[0] + n[1] * n[1] + n[2] * n[2]).sqrt();
        assert!((len - 1.0).abs() < 1e-6);
        assert_eq!(out[1], base[1]);
    }
}
