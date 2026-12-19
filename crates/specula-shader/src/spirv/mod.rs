//! SPIR-V 1.6 (Vulkan 1.3) backend emitter for `.spesh` IR.

pub(crate) mod constants;
mod emit;
mod emit_builtins;
mod emit_expr;
pub(crate) mod types;

use crate::ast::StageKind;
use crate::diag::ShaderError;
use crate::ir::{IrBuiltin, IrExpr, IrExprKind, IrModule, IrStmt};
use constants::*;
use types::{SpvContext, encode_inst, encode_str, spirv_err};

pub(crate) struct ModuleVars {
    pub(crate) push_var: Option<u32>,
    pub(crate) binding_vars: Vec<u32>,
    pub(crate) input_vars: Vec<u32>,
    pub(crate) output_vars: Vec<u32>,
    pub(crate) gl_position: Option<u32>,
    pub(crate) gl_vertex_index: Option<u32>,
    pub(crate) gl_instance_index: Option<u32>,
    pub(crate) gl_frag_coord: Option<u32>,
}

pub(crate) struct Block {
    pub(crate) label: u32,
    pub(crate) insts: Vec<Vec<u32>>,
    pub(crate) terminated: bool,
    pub(crate) has_pred: bool,
}

pub(crate) struct LoopTargets {
    pub(crate) continue_lbl: u32,
    pub(crate) merge_lbl: u32,
}

pub(crate) struct FnBuilder<'a, 'b> {
    pub(crate) ctx: &'a mut SpvContext<'b>,
    pub(crate) fn_id: u32,
    pub(crate) param_ids: Vec<u32>,
    pub(crate) local_vars: Vec<u32>,
    pub(crate) entry_vars: Vec<Vec<u32>>,
    pub(crate) blocks: Vec<Block>,
    pub(crate) block_order: Vec<usize>,
    pub(crate) cur_block: usize,
    pub(crate) loop_stack: Vec<LoopTargets>,
    pub(crate) module_vars: &'a ModuleVars,
    pub(crate) fn_ids: &'a [u32],
}

impl<'a, 'b> FnBuilder<'a, 'b> {
    pub(crate) fn emit(&mut self, inst: Result<Vec<u32>, ShaderError>) {
        match inst {
            Ok(words) => {
                if !self.blocks[self.cur_block].terminated {
                    self.blocks[self.cur_block].insts.push(words);
                }
            }
            Err(e) => self.ctx.record_err(e),
        }
    }

    pub(crate) fn emit_term(&mut self, inst: Result<Vec<u32>, ShaderError>, targets: &[usize]) {
        match inst {
            Ok(words) => {
                if !self.blocks[self.cur_block].terminated {
                    self.blocks[self.cur_block].insts.push(words);
                    self.blocks[self.cur_block].terminated = true;
                    for &t in targets {
                        self.blocks[t].has_pred = true;
                    }
                }
            }
            Err(e) => self.ctx.record_err(e),
        }
    }

    pub(crate) fn new_block(&mut self) -> usize {
        let label = self.ctx.alloc_id();
        let idx = self.blocks.len();
        self.blocks.push(Block {
            label,
            insts: Vec::new(),
            terminated: false,
            has_pred: false,
        });
        idx
    }

    pub(crate) fn switch_to(&mut self, idx: usize) {
        self.cur_block = idx;
        self.block_order.push(idx);
    }

    pub(crate) fn cur_label(&self) -> u32 {
        self.blocks[self.cur_block].label
    }

    pub(crate) fn is_terminated(&self) -> bool {
        self.blocks[self.cur_block].terminated
    }

    pub(crate) fn alloc_local_var(&mut self, val_ty_id: u32) -> u32 {
        let ptr_ty = self.ctx.ptr_ty(SC_FUNCTION, val_ty_id);
        let var_id = self.ctx.alloc_id();
        match encode_inst(OP_VARIABLE, &[ptr_ty, var_id, SC_FUNCTION]) {
            Ok(inst) => self.entry_vars.push(inst),
            Err(e) => self.ctx.record_err(e),
        }
        var_id
    }

    pub(crate) fn emit_val(&mut self, op: u16, res_ty: u32, operands: &[u32]) -> u32 {
        let id = self.ctx.alloc_id();
        let mut ops = Vec::with_capacity(2 + operands.len());
        ops.push(res_ty);
        ops.push(id);
        ops.extend_from_slice(operands);
        self.emit(encode_inst(op, &ops));
        id
    }
}

#[derive(Default)]
struct UsageScan {
    uses_bda: bool,
    uses_bindless: bool,
    uses_nonuniform: bool,
    uses_image_query: bool,
    uses_position: bool,
    uses_vertex_index: bool,
    uses_instance_index: bool,
    uses_frag_coord: bool,
    uses_demote: bool,
}

fn scan_module(ir: &IrModule) -> UsageScan {
    let mut scan = UsageScan {
        uses_bda: !ir.buffers.is_empty(),
        uses_bindless: ir
            .bindings
            .iter()
            .any(|b| b.ty == crate::types::Ty::Sampler2dArray),
        ..UsageScan::default()
    };
    for f in &ir.functions {
        scan_stmts(&f.body, &mut scan);
    }
    scan
}

fn scan_stmts(stmts: &[IrStmt], scan: &mut UsageScan) {
    for s in stmts {
        match s {
            IrStmt::Store { target, value, .. } => {
                scan_expr(target, scan);
                scan_expr(value, scan);
            }
            IrStmt::Expr(e) | IrStmt::Return(Some(e)) => scan_expr(e, scan),
            IrStmt::If { cond, then_body, else_body } => {
                scan_expr(cond, scan);
                scan_stmts(then_body, scan);
                scan_stmts(else_body, scan);
            }
            IrStmt::Loop { cond, body, step, .. } => {
                if let Some(c) = cond {
                    scan_expr(c, scan);
                }
                scan_stmts(body, scan);
                scan_stmts(step, scan);
            }
            IrStmt::Discard => scan.uses_demote = true,
            IrStmt::Break | IrStmt::Continue | IrStmt::Return(None) => {}
        }
    }
}

fn scan_expr(expr: &IrExpr, scan: &mut UsageScan) {
    match &expr.kind {
        IrExprKind::VertexIndex => scan.uses_vertex_index = true,
        IrExprKind::InstanceIndex => scan.uses_instance_index = true,
        IrExprKind::FragCoord => scan.uses_frag_coord = true,
        IrExprKind::SetPosition(e) => {
            scan.uses_position = true;
            scan_expr(e, scan);
        }
        IrExprKind::Index { base, index, nonuniform } => {
            if *nonuniform {
                scan.uses_nonuniform = true;
            }
            scan_expr(base, scan);
            scan_expr(index, scan);
        }
        IrExprKind::Builtin { op, args } => {
            if *op == IrBuiltin::TextureSize {
                scan.uses_image_query = true;
            }
            for a in args {
                scan_expr(a, scan);
            }
        }
        IrExprKind::Unary { expr: e, .. }
        | IrExprKind::Cast { expr: e, .. }
        | IrExprKind::Swizzle { base: e, .. }
        | IrExprKind::Field { base: e, .. }
        | IrExprKind::BufferField { base: e, .. }
        | IrExprKind::BufferFromUvec2 { expr: e, .. }
        | IrExprKind::PtrToUvec2 { expr: e } => scan_expr(e, scan),
        IrExprKind::Binary { lhs, rhs, .. } => {
            scan_expr(lhs, scan);
            scan_expr(rhs, scan);
        }
        IrExprKind::Select { cond, then_val, else_val } => {
            scan_expr(cond, scan);
            scan_expr(then_val, scan);
            scan_expr(else_val, scan);
        }
        IrExprKind::Construct { args, .. }
        | IrExprKind::StructLit { fields: args, .. }
        | IrExprKind::ArrayLit(args) => {
            for a in args {
                scan_expr(a, scan);
            }
        }
        IrExprKind::Call { args, .. } => {
            for a in args {
                scan_expr(&a.expr, scan);
            }
        }
        IrExprKind::Atomic { target, args, .. } => {
            scan_expr(target, scan);
            for a in args {
                scan_expr(a, scan);
            }
        }
        _ => {}
    }
}

/// Emits a valid SPIR-V 1.6 (Vulkan 1.3) module from a validated [`IrModule`].
pub fn emit_spirv(ir: &IrModule) -> Result<Vec<u8>, ShaderError> {
    let scan = scan_module(ir);
    let mut ctx = SpvContext::new(ir)?;

    ctx.caps.insert(CAP_SHADER);
    if scan.uses_image_query {
        ctx.caps.insert(CAP_IMAGE_QUERY);
    }
    if scan.uses_bda {
        ctx.caps.insert(CAP_PHYSICAL_STORAGE_BUFFER_ADDRESSES);
        ctx.exts.insert("SPV_KHR_physical_storage_buffer".into());
    }
    if scan.uses_bindless {
        ctx.caps.insert(CAP_RUNTIME_DESCRIPTOR_ARRAY);
        ctx.exts.insert("SPV_EXT_descriptor_indexing".into());
    }
    if scan.uses_nonuniform {
        ctx.caps.insert(CAP_SHADER_NON_UNIFORM);
        ctx.caps.insert(CAP_SAMPLED_IMAGE_ARRAY_NON_UNIFORM_INDEXING);
        ctx.exts.insert("SPV_EXT_descriptor_indexing".into());
    }
    if scan.uses_demote {
        ctx.caps.insert(CAP_DEMOTE_TO_HELPER_INVOCATION);
    }

    let addr_model = if scan.uses_bda {
        ADDR_PHYSICAL_STORAGE_BUFFER_64
    } else {
        ADDR_LOGICAL
    };
    ctx.memory_model = encode_inst(OP_MEMORY_MODEL, &[addr_model, MEM_GLSL450])?;

    // Pre-materialize all buffers in layout order (if BDA used).
    for bid in 0..ir.buffers.len() {
        let _ = ctx.buffer_ptr_ty(bid as u32)?;
    }

    // Specialization constants (`#[spec(id)]`).
    for sc in &ir.spec_consts {
        let ty_id = ctx.value_ty(&sc.ty)?;
        let id = ctx.alloc_id();
        ctx.add_name(id, &sc.name);
        ctx.add_decorate(id, DEC_SPEC_ID, &[sc.spec_id]);
        match &sc.default {
            crate::ir::IrConstVal::Bool(b) => {
                let op = if *b { OP_SPEC_CONSTANT_TRUE } else { OP_SPEC_CONSTANT_FALSE };
                ctx.types_consts_globals.push(encode_inst(op, &[ty_id, id])?);
            }
            crate::ir::IrConstVal::I32(v) => {
                ctx.types_consts_globals
                    .push(encode_inst(OP_SPEC_CONSTANT, &[ty_id, id, *v as u32])?);
            }
            crate::ir::IrConstVal::U32(v) => {
                ctx.types_consts_globals
                    .push(encode_inst(OP_SPEC_CONSTANT, &[ty_id, id, *v])?);
            }
            crate::ir::IrConstVal::F32(v) => {
                ctx.types_consts_globals
                    .push(encode_inst(OP_SPEC_CONSTANT, &[ty_id, id, v.to_bits()])?);
            }
            _ => return Err(spirv_err("composite spec constants are unsupported")),
        }
        ctx.spec_const_ids.push(id);
    }

    // Global constants (`const` + `OpSpecConstantOp`).
    for i in 0..ir.consts.len() {
        let _ = ctx.emit_global_const(i as u32)?;
    }

    // Push constant block.
    let mut iface_vars = Vec::new();
    let push_var = if let Some(push_block_ty) = ctx.layout_push_block()? {
        let ptr_ty = ctx.ptr_ty(SC_PUSH_CONSTANT, push_block_ty);
        let vid = ctx.alloc_id();
        ctx.add_name(vid, "pc");
        ctx.types_consts_globals
            .push(encode_inst(OP_VARIABLE, &[ptr_ty, vid, SC_PUSH_CONSTANT])?);
        iface_vars.push(vid);
        Some(vid)
    } else {
        None
    };

    // Descriptor bindings.
    let mut binding_vars = Vec::with_capacity(ir.bindings.len());
    for b in &ir.bindings {
        let val_ty = ctx.value_ty(&b.ty)?;
        let ptr_ty = ctx.ptr_ty(SC_UNIFORM_CONSTANT, val_ty);
        let vid = ctx.alloc_id();
        ctx.add_name(vid, &b.name);
        ctx.add_decorate(vid, DEC_DESCRIPTOR_SET, &[b.set]);
        ctx.add_decorate(vid, DEC_BINDING, &[b.binding]);
        ctx.types_consts_globals
            .push(encode_inst(OP_VARIABLE, &[ptr_ty, vid, SC_UNIFORM_CONSTANT])?);
        iface_vars.push(vid);
        binding_vars.push(vid);
    }

    // Stage inputs (live only after eliminate_dead_inputs).
    let mut input_vars = Vec::with_capacity(ir.inputs.len());
    for inp in &ir.inputs {
        let val_ty = ctx.value_ty(&inp.ty)?;
        let ptr_ty = ctx.ptr_ty(SC_INPUT, val_ty);
        let vid = ctx.alloc_id();
        ctx.add_name(vid, &inp.name);
        ctx.add_decorate(vid, DEC_LOCATION, &[inp.location]);
        if inp.flat && ir.stage == StageKind::Fragment {
            ctx.add_decorate(vid, DEC_FLAT, &[]);
        }
        ctx.types_consts_globals
            .push(encode_inst(OP_VARIABLE, &[ptr_ty, vid, SC_INPUT])?);
        iface_vars.push(vid);
        input_vars.push(vid);
    }

    // Stage outputs.
    let mut output_vars = Vec::with_capacity(ir.outputs.len());
    for out in &ir.outputs {
        let val_ty = ctx.value_ty(&out.ty)?;
        let ptr_ty = ctx.ptr_ty(SC_OUTPUT, val_ty);
        let vid = ctx.alloc_id();
        ctx.add_name(vid, &out.name);
        ctx.add_decorate(vid, DEC_LOCATION, &[out.location]);
        if out.flat && ir.stage == StageKind::Vertex {
            ctx.add_decorate(vid, DEC_FLAT, &[]);
        }
        ctx.types_consts_globals
            .push(encode_inst(OP_VARIABLE, &[ptr_ty, vid, SC_OUTPUT])?);
        iface_vars.push(vid);
        output_vars.push(vid);
    }

    // BuiltIn variables.
    let gl_position = if scan.uses_position {
        let vec4_ty = ctx.vec_ty(crate::types::Scalar::F32, 4);
        let ptr_ty = ctx.ptr_ty(SC_OUTPUT, vec4_ty);
        let vid = ctx.alloc_id();
        ctx.add_name(vid, "gl_Position");
        ctx.add_decorate(vid, DEC_BUILT_IN, &[BUILTIN_POSITION]);
        ctx.types_consts_globals
            .push(encode_inst(OP_VARIABLE, &[ptr_ty, vid, SC_OUTPUT])?);
        iface_vars.push(vid);
        Some(vid)
    } else {
        None
    };
    let gl_vertex_index = if scan.uses_vertex_index {
        let i32_ty = ctx.i32_ty();
        let ptr_ty = ctx.ptr_ty(SC_INPUT, i32_ty);
        let vid = ctx.alloc_id();
        ctx.add_name(vid, "gl_VertexIndex");
        ctx.add_decorate(vid, DEC_BUILT_IN, &[BUILTIN_VERTEX_INDEX]);
        ctx.types_consts_globals
            .push(encode_inst(OP_VARIABLE, &[ptr_ty, vid, SC_INPUT])?);
        iface_vars.push(vid);
        Some(vid)
    } else {
        None
    };
    let gl_instance_index = if scan.uses_instance_index {
        let i32_ty = ctx.i32_ty();
        let ptr_ty = ctx.ptr_ty(SC_INPUT, i32_ty);
        let vid = ctx.alloc_id();
        ctx.add_name(vid, "gl_InstanceIndex");
        ctx.add_decorate(vid, DEC_BUILT_IN, &[BUILTIN_INSTANCE_INDEX]);
        ctx.types_consts_globals
            .push(encode_inst(OP_VARIABLE, &[ptr_ty, vid, SC_INPUT])?);
        iface_vars.push(vid);
        Some(vid)
    } else {
        None
    };
    let gl_frag_coord = if scan.uses_frag_coord {
        let vec4_ty = ctx.vec_ty(crate::types::Scalar::F32, 4);
        let ptr_ty = ctx.ptr_ty(SC_INPUT, vec4_ty);
        let vid = ctx.alloc_id();
        ctx.add_name(vid, "gl_FragCoord");
        ctx.add_decorate(vid, DEC_BUILT_IN, &[BUILTIN_FRAG_COORD]);
        ctx.types_consts_globals
            .push(encode_inst(OP_VARIABLE, &[ptr_ty, vid, SC_INPUT])?);
        iface_vars.push(vid);
        Some(vid)
    } else {
        None
    };

    let module_vars = ModuleVars {
        push_var,
        binding_vars,
        input_vars,
        output_vars,
        gl_position,
        gl_vertex_index,
        gl_instance_index,
        gl_frag_coord,
    };

    // Allocate function IDs and types.
    let mut fn_ids = Vec::with_capacity(ir.functions.len());
    let mut fn_sig_ids = Vec::with_capacity(ir.functions.len());
    let mut fn_param_ids = Vec::with_capacity(ir.functions.len());
    for f in &ir.functions {
        let fid = ctx.alloc_id();
        ctx.add_name(fid, &f.name);
        let ret_ty_id = ctx.value_ty(&f.ret)?;
        let mut p_ty_ids = Vec::with_capacity(f.params.len());
        let mut p_ids = Vec::with_capacity(f.params.len());
        for p in &f.params {
            let vty = ctx.value_ty(&p.ty)?;
            let pty = if p.is_mut { ctx.ptr_ty(SC_FUNCTION, vty) } else { vty };
            p_ty_ids.push(pty);
            let pid = ctx.alloc_id();
            ctx.add_name(pid, &p.name);
            p_ids.push(pid);
        }
        let fn_ty_id = ctx.fn_ty(ret_ty_id, p_ty_ids);
        fn_ids.push(fid);
        fn_sig_ids.push((ret_ty_id, fn_ty_id));
        fn_param_ids.push(p_ids);
    }

    let entry_fn_id = *fn_ids
        .get(ir.entry_fn as usize)
        .ok_or_else(|| spirv_err("entry_fn index out of range"))?;
    let exec_model = match ir.stage {
        StageKind::Vertex => EXEC_VERTEX,
        StageKind::Fragment => EXEC_FRAGMENT,
    };
    let mut ep_ops = vec![exec_model, entry_fn_id];
    ep_ops.extend(encode_str("main"));
    ep_ops.extend_from_slice(&iface_vars);
    ctx.entry_points.push(encode_inst(OP_ENTRY_POINT, &ep_ops)?);

    if ir.stage == StageKind::Fragment {
        ctx.exec_modes
            .push(encode_inst(OP_EXECUTION_MODE, &[entry_fn_id, MODE_ORIGIN_UPPER_LEFT])?);
        if ir.early_depth {
            ctx.exec_modes
                .push(encode_inst(OP_EXECUTION_MODE, &[entry_fn_id, MODE_EARLY_FRAGMENT_TESTS])?);
        }
    }

    // Emit each function body.
    for (idx, func) in ir.functions.iter().enumerate() {
        let (ret_ty_id, fn_ty_id) = fn_sig_ids[idx];
        let mut local_vars = Vec::with_capacity(func.locals.len());
        let mut entry_vars = Vec::with_capacity(func.locals.len());
        for loc in &func.locals {
            let val_ty = ctx.value_ty(&loc.ty)?;
            let ptr_ty = ctx.ptr_ty(SC_FUNCTION, val_ty);
            let vid = ctx.alloc_id();
            ctx.add_name(vid, &loc.name);
            entry_vars.push(encode_inst(OP_VARIABLE, &[ptr_ty, vid, SC_FUNCTION])?);
            local_vars.push(vid);
        }

        let entry_lbl = ctx.alloc_id();
        let mut fb = FnBuilder {
            ctx: &mut ctx,
            fn_id: fn_ids[idx],
            param_ids: fn_param_ids[idx].clone(),
            local_vars,
            entry_vars,
            blocks: vec![Block {
                label: entry_lbl,
                insts: Vec::new(),
                terminated: false,
                has_pred: true,
            }],
            block_order: vec![0],
            cur_block: 0,
            loop_stack: Vec::new(),
            module_vars: &module_vars,
            fn_ids: &fn_ids,
        };

        emit::emit_stmts(&mut fb, &func.body)?;

        // Ensure current block terminates cleanly.
        if !fb.is_terminated() {
            if func.ret == crate::types::Ty::Void {
                fb.emit_term(encode_inst(OP_RETURN, &[]), &[]);
            } else if !fb.blocks[fb.cur_block].has_pred {
                fb.emit_term(encode_inst(OP_UNREACHABLE, &[]), &[]);
            } else {
                let zero_id = emit_builtins::zero_val_for_ty(fb.ctx, &func.ret)?;
                fb.emit_term(encode_inst(OP_RETURN_VALUE, &[zero_id]), &[]);
            }
        }

        let FnBuilder {
            ctx: _,
            fn_id,
            param_ids,
            entry_vars,
            mut blocks,
            block_order,
            ..
        } = fb;

        ctx.functions.push(encode_inst(
            OP_FUNCTION,
            &[ret_ty_id, fn_id, FN_CTRL_NONE, fn_ty_id],
        )?);
        for (pi, p) in func.params.iter().enumerate() {
            let vty = ctx.value_ty(&p.ty)?;
            let pty = if p.is_mut { ctx.ptr_ty(SC_FUNCTION, vty) } else { vty };
            ctx.functions
                .push(encode_inst(OP_FUNCTION_PARAMETER, &[pty, param_ids[pi]])?);
        }
        for (order_pos, blk_idx) in block_order.into_iter().enumerate() {
            let blk = &mut blocks[blk_idx];
            ctx.functions.push(encode_inst(OP_LABEL, &[blk.label])?);
            if order_pos == 0 {
                for ev in &entry_vars {
                    ctx.functions.push(ev.clone());
                }
            }
            for inst in std::mem::take(&mut blk.insts) {
                ctx.functions.push(inst);
            }
            if !blk.terminated {
                ctx.functions.push(encode_inst(OP_UNREACHABLE, &[])?);
            }
        }
        ctx.functions.push(encode_inst(OP_FUNCTION_END, &[])?);
    }

    if let Some(e) = ctx.emit_err.take() {
        return Err(e);
    }

    // Assemble final word stream in strict SPIR-V section order.
    let mut words = vec![SPIRV_MAGIC, SPIRV_VERSION_1_6, 0, ctx.bound(), 0];

    for &cap in &ctx.caps {
        words.extend(encode_inst(OP_CAPABILITY, &[cap])?);
    }
    for ext in &ctx.exts {
        words.extend(encode_inst(OP_EXTENSION, &encode_str(ext))?);
    }
    let mut glsl_ops = vec![ctx.glsl_ext_id];
    glsl_ops.extend(encode_str("GLSL.std.450"));
    words.extend(encode_inst(OP_EXT_INST_IMPORT, &glsl_ops)?);
    words.extend(&ctx.memory_model);
    for ep in &ctx.entry_points {
        words.extend(ep);
    }
    for em in &ctx.exec_modes {
        words.extend(em);
    }
    for dbg in &ctx.debug_names {
        words.extend(dbg);
    }
    for ann in &ctx.annotations {
        words.extend(ann);
    }
    for tcg in &ctx.types_consts_globals {
        words.extend(tcg);
    }
    for f in &ctx.functions {
        words.extend(f);
    }

    let mut bytes = Vec::with_capacity(words.len() * 4);
    for w in words {
        bytes.extend_from_slice(&w.to_le_bytes());
    }
    Ok(bytes)
}

#[cfg(test)]
mod tests {
    use crate::resolve::EmptyLoader;
    use crate::{CompileOptions, compile_source};

    fn assert_khronos_spirv_val(name: &str, bytes: &[u8]) {
        let exe = std::path::Path::new(r"C:\VulkanSDK\1.4.363.0\Bin\spirv-val.exe");
        if !exe.exists() {
            return;
        }
        let dir = std::env::temp_dir().join("specula_shader_spirv_test");
        std::fs::create_dir_all(&dir).unwrap();
        let path = dir.join(format!("{name}.spv"));
        std::fs::write(&path, bytes).unwrap();
        let out = std::process::Command::new(exe)
            .arg("--target-env")
            .arg("vulkan1.3")
            .arg(&path)
            .output()
            .expect("run spirv-val.exe");
        let _ = std::fs::remove_file(&path);
        assert!(
            out.status.success(),
            "spirv-val failed for {name}:\nstdout: {}\nstderr: {}",
            String::from_utf8_lossy(&out.stdout),
            String::from_utf8_lossy(&out.stderr)
        );
    }

    #[test]
    fn emits_valid_vertex_and_fragment_with_bda_bindless_atomics_and_spec() {
        let vert_src = r#"
            struct Light { pos_range: vec4, color: vec4 }
            #[buffer(readonly, align = 16)]
            struct Frame {
                vp: mat4,
                lights: [Light; 2],
                shadow_mats: [mat4; 2],
            }
            #[buffer(readonly, align = 16)]
            struct Draws { items: [mat4] }
            #[push]
            struct Push { frame: Frame, draws: Draws }
            #[in(0)] in_pos: vec3;
            #[in(1)] in_norm: vec3;
            #[out(0)] v_world: vec3;
            #[out(1)] #[flat] v_id: u32;
            #[stage(vertex)]
            fn main() {
                let idx: u32 = u32(instance_index()) + u32(vertex_index() & 0);
                let m: mat4 = pc.draws.items[idx];
                let w: vec4 = m * vec4(in_pos, 1.0);
                set_position(pc.frame.vp * w);
                v_world = w.xyz + mat3(m) * in_norm * 0.0;
                v_id = idx;
            }
        "#;
        let v_res = compile_source("test.vert.spesh", vert_src, &CompileOptions::default(), &EmptyLoader).unwrap();
        assert!(v_res.spirv_summary.has_bda);
        assert_khronos_spirv_val("test_vert", &v_res.spirv);

        let frag_src = r#"
            struct Pair { a: vec4, b: uvec4 }
            #[buffer(readonly, align = 16)]
            struct Frame { cam: vec4, pairs: [Pair; 2] }
            #[buffer(align = 4)]
            struct Stats { v: [u32] }
            #[buffer(readonly, align = 4)]
            struct GlyphWords { words: [u32] }
            #[spec(0)] const FEATURES: u32 = 0u;
            const SHADOWS: bool = (FEATURES & 1u) != 0u;
            #[binding(0, 0)] uniform shadow_map: sampler2d_array_shadow;
            #[binding(0, 1)] uniform textures: [sampler2d];
            #[push]
            struct Push { frame: Frame, stats: Stats, src: u32, texel: vec2, glyph: uvec2 }
            #[in(0)] v_uv: vec2;
            #[in(1)] #[flat] v_id: u32;
            #[out(0)] out_color: vec4;

            fn helper(p: vec2, acc: &mut f32) -> vec4 {
                let mut tmp: f32;
                if SHADOWS {
                    tmp = sample_shadow(shadow_map, vec4(p, 0.0, 0.5));
                } else {
                    tmp = 1.0;
                }
                acc = tmp;
                return vec4(tmp);
            }

            #[stage(fragment, early_depth)]
            fn main() {
                if v_id == 0u {
                    discard;
                }
                let mut a: f32 = 0.0;
                let h: vec4 = helper(v_uv, &mut a);
                let g: vec4 = gather_offset(textures[nonuniform(pc.src)], v_uv, ivec2(-1, -1), 3);
                let m: vec2 = mod(v_uv, vec2(0.5));
                let sz: ivec2 = texture_size(textures[pc.src], 0);
                let gw: GlyphWords = GlyphWords::from_uvec2(pc.glyph);
                let packed_pair: uvec2 = ptr_to_uvec2(gw);
                let word0: u32 = gw.words[0u];
                let whole_pair: Pair = pc.frame.pairs[0];
                let inv: u32 = ~v_id;
                let prev: u32 = atomic_add(&mut pc.stats.v[0u], 1u);
                let mx: u32 = atomic_max(&mut pc.stats.v[1u], inv);
                let cas: u32 = atomic_cas(&mut pc.stats.v[2u], 0u, 1u);
                let mut sum: f32 = 0.0;
                #[dont_unroll]
                for i in 0..4 {
                    if i == 2 && m.x > 0.25 {
                        continue;
                    }
                    sum += f32(i);
                }
                out_color = vec4(
                    h.x + g.w + whole_pair.a.x + dfdx(m.x) + fwidth(sum),
                    a + f32(sz.x + i32(word0 + prev + mx + cas + packed_pair.x)),
                    0.0,
                    1.0,
                );
            }
        "#;
        let f_res = compile_source("test.frag.spesh", frag_src, &CompileOptions::default(), &EmptyLoader).unwrap();
        assert!(f_res.spirv_summary.has_bda);
        assert!(f_res.spirv_summary.has_bindless);
        assert!(f_res
            .spirv_summary
            .capabilities
            .contains(&crate::spirv::constants::CAP_DEMOTE_TO_HELPER_INVOCATION));
        let words: Vec<u32> = f_res.spirv[20..]
            .as_chunks::<4>()
            .0
            .iter()
            .map(|c| u32::from_le_bytes(*c))
            .collect();
        let mut opcodes = Vec::new();
        let mut p = 0;
        while p < words.len() {
            opcodes.push((words[p] & 0xffff) as u16);
            p += (words[p] >> 16) as usize;
        }
        assert!(opcodes.contains(&crate::spirv::constants::OP_DEMOTE_TO_HELPER_INVOCATION));
        assert!(!opcodes.contains(&4416));
        assert_khronos_spirv_val("test_frag", &f_res.spirv);

        let custom_surf = r#"
            #[shader(surface)]
            fn surface(ctx: SurfaceInput) -> SurfaceOutput {
                return SurfaceOutput {
                    albedo: ctx.color.rgb,
                    emissive: vec3(0.0),
                    roughness: 0.5,
                    metallic: 0.0,
                    specular: 0.5,
                    opacity: ctx.color.a,
                    alpha_discard: false,
                };
            }
        "#;
        let cs_res = compile_source("custom_surface.spesh", custom_surf, &CompileOptions::default(), &EmptyLoader).unwrap();
        crate::spirv_val::check_raptorlake_guards("custom_surface", &cs_res.spirv).unwrap();
        assert_khronos_spirv_val("custom_surface", &cs_res.spirv);

        let custom_post = r#"
            #[shader(post)]
            fn post(ctx: PostInput) -> vec4 {
                return sample_scene(ctx.uv) * 0.9 + sample_aux(ctx.uv) * 0.1;
            }
        "#;
        let cp_res = compile_source("custom_post.spesh", custom_post, &CompileOptions::default(), &EmptyLoader).unwrap();
        assert_khronos_spirv_val("custom_post", &cp_res.spirv);

        let uv_surf = r#"
            #[shader(surface)]
            fn surface(ctx: SurfaceInput) -> SurfaceOutput {
                let checker: f32 = step(0.5, fract(ctx.uv.x * 4.0 + ctx.uv.y * 4.0));
                return SurfaceOutput {
                    albedo: mix(ctx.color.rgb, vec3(0.2, 0.7, 0.9), checker * 0.5),
                    emissive: vec3(0.0),
                    roughness: 0.45,
                    metallic: 0.1,
                    specular: 0.4,
                    opacity: 1.0,
                    alpha_discard: false,
                };
            }
        "#;
        let uv_untex = compile_source("uv_surface.spesh", uv_surf, &CompileOptions::default(), &EmptyLoader).unwrap();
        crate::spirv_val::check_custom_surface_guards(&uv_untex.spirv).unwrap();
        assert_khronos_spirv_val("uv_surf_untex", &uv_untex.spirv);

        let mut tex_opts = CompileOptions::default();
        tex_opts.features.insert("TEXTURED".into());
        let uv_tex = compile_source("uv_surface.spesh", uv_surf, &tex_opts, &EmptyLoader).unwrap();
        crate::spirv_val::check_custom_surface_guards(&uv_tex.spirv).unwrap();
        assert_khronos_spirv_val("uv_surf_tex", &uv_tex.spirv);
    }
}

