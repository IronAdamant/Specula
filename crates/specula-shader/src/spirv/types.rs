//! SPIR-V type/constant/layout manager separating decorated buffer/push layout types
//! (`Block`, `Offset`, `ArrayStride`, `ColMajor`, `MatrixStride`) from plain `Function`-scope types.

use crate::diag::{Diagnostic, ErrorCode, ShaderError, Span};
use crate::ir::{IrConstInit, IrConstVal, IrExpr, IrExprKind, IrModule};
use crate::spirv::constants::*;
use crate::types::{Scalar, StructLayout, Ty, std430_struct_layout, std430_ty_layout};
use std::collections::{BTreeMap, BTreeSet};

pub(crate) fn encode_inst(op: u16, operands: &[u32]) -> Result<Vec<u32>, ShaderError> {
    let wc = operands
        .len()
        .checked_add(1)
        .ok_or_else(|| spirv_err(format!("SPIR-V instruction opcode {op} word count overflow")))?;
    if wc > u16::MAX as usize {
        return Err(spirv_err(format!(
            "SPIR-V instruction opcode {op} requires {wc} words, exceeding u16::MAX ({})",
            u16::MAX
        )));
    }
    let mut v = Vec::with_capacity(wc);
    v.push(((wc as u32) << 16) | u32::from(op));
    v.extend_from_slice(operands);
    Ok(v)
}

fn push_checked(err_slot: &mut Option<ShaderError>, dest: &mut Vec<Vec<u32>>, op: u16, operands: &[u32]) {
    match encode_inst(op, operands) {
        Ok(inst) => dest.push(inst),
        Err(e) => {
            if err_slot.is_none() {
                *err_slot = Some(e);
            }
        }
    }
}

pub(crate) fn encode_str(s: &str) -> Vec<u32> {
    let bytes = s.as_bytes();
    let total = bytes.len() + 1;
    let words = total.div_ceil(4);
    let mut out = vec![0u32; words];
    for (i, &b) in bytes.iter().enumerate() {
        out[i / 4] |= u32::from(b) << ((i % 4) * 8);
    }
    out
}

pub(crate) fn spirv_err(msg: impl Into<String>) -> ShaderError {
    ShaderError::single(Diagnostic::new(
        ErrorCode::SpirvEmit,
        Span::synthetic("<spirv>"),
        msg,
    ))
}

#[derive(Clone, Debug, PartialEq, Eq, PartialOrd, Ord)]
enum LayoutKey {
    Array { elem: Ty, len: u32 },
    RuntimeArray { elem: Ty },
    Struct(u32),
    BufferBlock(u32),
    PushBlock,
}

pub(crate) struct SpvContext<'a> {
    pub(crate) ir: &'a IrModule,
    next_id: u32,
    pub(crate) caps: BTreeSet<u32>,
    pub(crate) exts: BTreeSet<String>,
    pub(crate) glsl_ext_id: u32,
    pub(crate) memory_model: Vec<u32>,
    pub(crate) entry_points: Vec<Vec<u32>>,
    pub(crate) exec_modes: Vec<Vec<u32>>,
    pub(crate) debug_names: Vec<Vec<u32>>,
    pub(crate) annotations: Vec<Vec<u32>>,
    pub(crate) types_consts_globals: Vec<Vec<u32>>,
    pub(crate) functions: Vec<Vec<u32>>,

    struct_layouts: BTreeMap<u32, StructLayout>,
    void_ty: Option<u32>,
    bool_ty: Option<u32>,
    int_ty: BTreeMap<(u32, bool), u32>,
    float_ty: Option<u32>,
    vec_ty: BTreeMap<(Scalar, u8), u32>,
    mat_ty: BTreeMap<u8, u32>,
    image_2d: Option<u32>,
    sampled_2d: Option<u32>,
    image_2d_shadow: Option<u32>,
    sampled_2d_shadow: Option<u32>,
    runtime_sampled_2d_array: Option<u32>,
    val_arrays: BTreeMap<(Ty, u32), u32>,
    val_structs: BTreeMap<u32, u32>,
    layout_tys: BTreeMap<LayoutKey, u32>,
    buffer_ptrs: BTreeMap<u32, u32>,
    building_buffers: BTreeSet<u32>,
    forwarded_buffers: BTreeSet<u32>,
    ptr_tys: BTreeMap<(u32, u32), u32>,
    fn_tys: BTreeMap<(u32, Vec<u32>), u32>,

    const_bool: BTreeMap<bool, u32>,
    const_i32: BTreeMap<i32, u32>,
    const_u32: BTreeMap<u32, u32>,
    const_f32: BTreeMap<u32, u32>,
    const_composite: BTreeMap<(u32, Vec<u32>), u32>,

    pub(crate) spec_const_ids: Vec<u32>,
    pub(crate) global_const_ids: Vec<Option<u32>>,
    pub(crate) emit_err: Option<ShaderError>,
}

impl<'a> SpvContext<'a> {
    pub(crate) fn new(ir: &'a IrModule) -> Result<Self, ShaderError> {
        let mut struct_layouts = BTreeMap::new();
        for (idx, s) in ir.structs.iter().enumerate() {
            if let Some(sl) = &s.layout {
                struct_layouts.insert(idx as u32, sl.clone());
            }
        }
        let mut ctx = Self {
            ir,
            next_id: 1,
            caps: BTreeSet::new(),
            exts: BTreeSet::new(),
            glsl_ext_id: 0,
            memory_model: Vec::new(),
            entry_points: Vec::new(),
            exec_modes: Vec::new(),
            debug_names: Vec::new(),
            annotations: Vec::new(),
            types_consts_globals: Vec::new(),
            functions: Vec::new(),
            struct_layouts,
            void_ty: None,
            bool_ty: None,
            int_ty: BTreeMap::new(),
            float_ty: None,
            vec_ty: BTreeMap::new(),
            mat_ty: BTreeMap::new(),
            image_2d: None,
            sampled_2d: None,
            image_2d_shadow: None,
            sampled_2d_shadow: None,
            runtime_sampled_2d_array: None,
            val_arrays: BTreeMap::new(),
            val_structs: BTreeMap::new(),
            layout_tys: BTreeMap::new(),
            buffer_ptrs: BTreeMap::new(),
            building_buffers: BTreeSet::new(),
            forwarded_buffers: BTreeSet::new(),
            ptr_tys: BTreeMap::new(),
            fn_tys: BTreeMap::new(),
            const_bool: BTreeMap::new(),
            const_i32: BTreeMap::new(),
            const_u32: BTreeMap::new(),
            const_f32: BTreeMap::new(),
            const_composite: BTreeMap::new(),
            spec_const_ids: Vec::with_capacity(ir.spec_consts.len()),
            global_const_ids: vec![None; ir.consts.len()],
            emit_err: None,
        };
        ctx.glsl_ext_id = ctx.alloc_id();
        Ok(ctx)
    }

    pub(crate) fn alloc_id(&mut self) -> u32 {
        let id = self.next_id;
        self.next_id += 1;
        id
    }

    pub(crate) fn bound(&self) -> u32 {
        self.next_id
    }

    pub(crate) fn record_err(&mut self, e: ShaderError) {
        if self.emit_err.is_none() {
            self.emit_err = Some(e);
        }
    }

    pub(crate) fn add_name(&mut self, id: u32, name: &str) {
        let mut ops = vec![id];
        ops.extend(encode_str(name));
        push_checked(&mut self.emit_err, &mut self.debug_names, OP_NAME, &ops);
    }

    pub(crate) fn add_member_name(&mut self, struct_id: u32, member: u32, name: &str) {
        let mut ops = vec![struct_id, member];
        ops.extend(encode_str(name));
        push_checked(&mut self.emit_err, &mut self.debug_names, OP_MEMBER_NAME, &ops);
    }

    pub(crate) fn add_decorate(&mut self, id: u32, dec: u32, args: &[u32]) {
        let mut ops = vec![id, dec];
        ops.extend_from_slice(args);
        push_checked(&mut self.emit_err, &mut self.annotations, OP_DECORATE, &ops);
    }

    pub(crate) fn add_member_decorate(&mut self, struct_id: u32, member: u32, dec: u32, args: &[u32]) {
        let mut ops = vec![struct_id, member, dec];
        ops.extend_from_slice(args);
        push_checked(&mut self.emit_err, &mut self.annotations, OP_MEMBER_DECORATE, &ops);
    }

    pub(crate) fn void_ty(&mut self) -> u32 {
        if let Some(id) = self.void_ty {
            return id;
        }
        let id = self.alloc_id();
        push_checked(&mut self.emit_err, &mut self.types_consts_globals, OP_TYPE_VOID, &[id]);
        self.void_ty = Some(id);
        id
    }

    pub(crate) fn bool_ty(&mut self) -> u32 {
        if let Some(id) = self.bool_ty {
            return id;
        }
        let id = self.alloc_id();
        push_checked(&mut self.emit_err, &mut self.types_consts_globals, OP_TYPE_BOOL, &[id]);
        self.bool_ty = Some(id);
        id
    }

    pub(crate) fn i32_ty(&mut self) -> u32 {
        self.int_ty(32, true)
    }

    pub(crate) fn u32_ty(&mut self) -> u32 {
        self.int_ty(32, false)
    }

    fn int_ty(&mut self, width: u32, signed: bool) -> u32 {
        if let Some(&id) = self.int_ty.get(&(width, signed)) {
            return id;
        }
        let id = self.alloc_id();
        push_checked(
            &mut self.emit_err,
            &mut self.types_consts_globals,
            OP_TYPE_INT,
            &[id, width, u32::from(signed)],
        );
        self.int_ty.insert((width, signed), id);
        id
    }

    pub(crate) fn f32_ty(&mut self) -> u32 {
        if let Some(id) = self.float_ty {
            return id;
        }
        let id = self.alloc_id();
        push_checked(&mut self.emit_err, &mut self.types_consts_globals, OP_TYPE_FLOAT, &[id, 32]);
        self.float_ty = Some(id);
        id
    }

    pub(crate) fn scalar_ty(&mut self, s: Scalar) -> u32 {
        match s {
            Scalar::Bool => self.bool_ty(),
            Scalar::I32 => self.i32_ty(),
            Scalar::U32 => self.u32_ty(),
            Scalar::F32 => self.f32_ty(),
        }
    }

    pub(crate) fn vec_ty(&mut self, s: Scalar, len: u8) -> u32 {
        if let Some(&id) = self.vec_ty.get(&(s, len)) {
            return id;
        }
        let elem = self.scalar_ty(s);
        let id = self.alloc_id();
        push_checked(
            &mut self.emit_err,
            &mut self.types_consts_globals,
            OP_TYPE_VECTOR,
            &[id, elem, u32::from(len)],
        );
        self.vec_ty.insert((s, len), id);
        id
    }

    pub(crate) fn mat_ty(&mut self, n: u8) -> u32 {
        if let Some(&id) = self.mat_ty.get(&n) {
            return id;
        }
        let col = self.vec_ty(Scalar::F32, n);
        let id = self.alloc_id();
        push_checked(
            &mut self.emit_err,
            &mut self.types_consts_globals,
            OP_TYPE_MATRIX,
            &[id, col, u32::from(n)],
        );
        self.mat_ty.insert(n, id);
        id
    }

    pub(crate) fn image_2d_ty(&mut self) -> u32 {
        if let Some(id) = self.image_2d {
            return id;
        }
        let f32_id = self.f32_ty();
        let id = self.alloc_id();
        push_checked(
            &mut self.emit_err,
            &mut self.types_consts_globals,
            OP_TYPE_IMAGE,
            &[id, f32_id, DIM_2D, 0, 0, 0, 1, IMG_FMT_UNKNOWN],
        );
        self.image_2d = Some(id);
        id
    }

    pub(crate) fn sampled_2d_ty(&mut self) -> u32 {
        if let Some(id) = self.sampled_2d {
            return id;
        }
        let img = self.image_2d_ty();
        let id = self.alloc_id();
        push_checked(
            &mut self.emit_err,
            &mut self.types_consts_globals,
            OP_TYPE_SAMPLED_IMAGE,
            &[id, img],
        );
        self.sampled_2d = Some(id);
        id
    }

    pub(crate) fn image_2d_shadow_ty(&mut self) -> u32 {
        if let Some(id) = self.image_2d_shadow {
            return id;
        }
        let f32_id = self.f32_ty();
        let id = self.alloc_id();
        push_checked(
            &mut self.emit_err,
            &mut self.types_consts_globals,
            OP_TYPE_IMAGE,
            &[id, f32_id, DIM_2D, 1, 1, 0, 1, IMG_FMT_UNKNOWN],
        );
        self.image_2d_shadow = Some(id);
        id
    }

    pub(crate) fn sampled_2d_shadow_ty(&mut self) -> u32 {
        if let Some(id) = self.sampled_2d_shadow {
            return id;
        }
        let img = self.image_2d_shadow_ty();
        let id = self.alloc_id();
        push_checked(
            &mut self.emit_err,
            &mut self.types_consts_globals,
            OP_TYPE_SAMPLED_IMAGE,
            &[id, img],
        );
        self.sampled_2d_shadow = Some(id);
        id
    }

    pub(crate) fn runtime_sampled_2d_array_ty(&mut self) -> u32 {
        if let Some(id) = self.runtime_sampled_2d_array {
            return id;
        }
        let elem = self.sampled_2d_ty();
        let id = self.alloc_id();
        push_checked(
            &mut self.emit_err,
            &mut self.types_consts_globals,
            OP_TYPE_RUNTIME_ARRAY,
            &[id, elem],
        );
        self.runtime_sampled_2d_array = Some(id);
        id
    }

    pub(crate) fn ptr_ty(&mut self, storage_class: u32, pointee: u32) -> u32 {
        if let Some(&id) = self.ptr_tys.get(&(storage_class, pointee)) {
            return id;
        }
        let id = self.alloc_id();
        push_checked(
            &mut self.emit_err,
            &mut self.types_consts_globals,
            OP_TYPE_POINTER,
            &[id, storage_class, pointee],
        );
        self.ptr_tys.insert((storage_class, pointee), id);
        id
    }

    pub(crate) fn fn_ty(&mut self, ret: u32, params: Vec<u32>) -> u32 {
        if let Some(&id) = self.fn_tys.get(&(ret, params.clone())) {
            return id;
        }
        let id = self.alloc_id();
        let mut ops = Vec::with_capacity(2 + params.len());
        ops.push(id);
        ops.push(ret);
        ops.extend_from_slice(&params);
        push_checked(&mut self.emit_err, &mut self.types_consts_globals, OP_TYPE_FUNCTION, &ops);
        self.fn_tys.insert((ret, params), id);
        id
    }

    pub(crate) fn value_ty(&mut self, ty: &Ty) -> Result<u32, ShaderError> {
        Ok(match ty {
            Ty::Void => self.void_ty(),
            Ty::Scalar(s) => self.scalar_ty(*s),
            Ty::Vec { scalar, len } => self.vec_ty(*scalar, *len),
            Ty::Mat { cols, .. } => self.mat_ty(*cols),
            Ty::Array { elem, len } => {
                let key = (elem.as_ref().clone(), *len);
                if let Some(&id) = self.val_arrays.get(&key) {
                    return Ok(id);
                }
                let elem_id = self.value_ty(elem)?;
                let len_id = self.const_u32(*len);
                let id = self.alloc_id();
                self.types_consts_globals
                    .push(encode_inst(OP_TYPE_ARRAY, &[id, elem_id, len_id])?);
                self.val_arrays.insert(key, id);
                id
            }
            Ty::RuntimeArray { .. } => {
                return Err(spirv_err("RuntimeArray has no value type outside buffer blocks"));
            }
            Ty::Struct(sid) => {
                if let Some(&id) = self.val_structs.get(sid) {
                    return Ok(id);
                }
                let sdef = self
                    .ir
                    .structs
                    .get(*sid as usize)
                    .ok_or_else(|| spirv_err(format!("unknown struct id {sid}")))?;
                let mut field_ids = Vec::with_capacity(sdef.fields.len());
                for f in &sdef.fields {
                    field_ids.push(self.value_ty(&f.ty)?);
                }
                let id = self.alloc_id();
                let mut ops = Vec::with_capacity(1 + field_ids.len());
                ops.push(id);
                ops.extend_from_slice(&field_ids);
                self.types_consts_globals.push(encode_inst(OP_TYPE_STRUCT, &ops)?);
                self.add_name(id, &sdef.name);
                for (i, f) in sdef.fields.iter().enumerate() {
                    self.add_member_name(id, i as u32, &f.name);
                }
                self.val_structs.insert(*sid, id);
                id
            }
            Ty::BufferPtr(bid) => self.buffer_ptr_ty(*bid)?,
            Ty::Sampler2d => self.sampled_2d_ty(),
            Ty::Sampler2dArrayShadow => self.sampled_2d_shadow_ty(),
            Ty::Sampler2dArray => self.runtime_sampled_2d_array_ty(),
        })
    }

    pub(crate) fn buffer_ptr_ty(&mut self, bid: u32) -> Result<u32, ShaderError> {
        if let Some(&ptr_id) = self.buffer_ptrs.get(&bid) {
            if self.building_buffers.contains(&bid) && self.forwarded_buffers.insert(bid) {
                self.types_consts_globals.push(encode_inst(
                    OP_TYPE_FORWARD_POINTER,
                    &[ptr_id, SC_PHYSICAL_STORAGE_BUFFER],
                )?);
            }
            return Ok(ptr_id);
        }
        let ptr_id = self.alloc_id();
        self.buffer_ptrs.insert(bid, ptr_id);
        let block_id = self.layout_buffer_block(bid)?;
        self.types_consts_globals.push(encode_inst(
            OP_TYPE_POINTER,
            &[ptr_id, SC_PHYSICAL_STORAGE_BUFFER, block_id],
        )?);
        self.ptr_tys.insert((SC_PHYSICAL_STORAGE_BUFFER, block_id), ptr_id);
        Ok(ptr_id)
    }

    pub(crate) fn layout_ty(&mut self, ty: &Ty) -> Result<u32, ShaderError> {
        Ok(match ty {
            Ty::Scalar(_) | Ty::Vec { .. } | Ty::Mat { .. } | Ty::BufferPtr(_) => self.value_ty(ty)?,
            Ty::Array { elem, len } => {
                let key = LayoutKey::Array { elem: elem.as_ref().clone(), len: *len };
                if let Some(&id) = self.layout_tys.get(&key) {
                    return Ok(id);
                }
                let info = std430_ty_layout(ty, &self.struct_layouts).map_err(spirv_err)?;
                let elem_id = self.layout_ty(elem)?;
                let len_id = self.const_u32(*len);
                let id = self.alloc_id();
                self.types_consts_globals
                    .push(encode_inst(OP_TYPE_ARRAY, &[id, elem_id, len_id])?);
                self.add_decorate(id, DEC_ARRAY_STRIDE, &[info.stride]);
                self.layout_tys.insert(key, id);
                id
            }
            Ty::RuntimeArray { elem } => {
                let key = LayoutKey::RuntimeArray { elem: elem.as_ref().clone() };
                if let Some(&id) = self.layout_tys.get(&key) {
                    return Ok(id);
                }
                let info = std430_ty_layout(ty, &self.struct_layouts).map_err(spirv_err)?;
                let elem_id = self.layout_ty(elem)?;
                let id = self.alloc_id();
                self.types_consts_globals
                    .push(encode_inst(OP_TYPE_RUNTIME_ARRAY, &[id, elem_id])?);
                self.add_decorate(id, DEC_ARRAY_STRIDE, &[info.stride]);
                self.layout_tys.insert(key, id);
                id
            }
            Ty::Struct(sid) => self.layout_struct(*sid)?,
            _ => return Err(spirv_err(format!("type `{ty}` invalid in std430 layout"))),
        })
    }

    fn ensure_struct_layout(&mut self, sid: u32) -> Result<StructLayout, ShaderError> {
        if let Some(sl) = self.struct_layouts.get(&sid) {
            return Ok(sl.clone());
        }
        let sdef = self
            .ir
            .structs
            .get(sid as usize)
            .ok_or_else(|| spirv_err(format!("unknown struct id {sid}")))?;
        let mut field_tys = Vec::with_capacity(sdef.fields.len());
        for f in &sdef.fields {
            if let Ty::Struct(nested) = f.ty {
                self.ensure_struct_layout(nested)?;
            }
            field_tys.push(f.ty.clone());
        }
        let sl = std430_struct_layout(&field_tys, &self.struct_layouts, false).map_err(spirv_err)?;
        self.struct_layouts.insert(sid, sl.clone());
        Ok(sl)
    }

    fn layout_struct(&mut self, sid: u32) -> Result<u32, ShaderError> {
        let key = LayoutKey::Struct(sid);
        if let Some(&id) = self.layout_tys.get(&key) {
            return Ok(id);
        }
        let _ = self.ensure_struct_layout(sid)?;
        let sdef = self
            .ir
            .structs
            .get(sid as usize)
            .ok_or_else(|| spirv_err(format!("unknown struct id {sid}")))?;
        let mut field_ids = Vec::with_capacity(sdef.fields.len());
        for f in &sdef.fields {
            field_ids.push(self.layout_ty(&f.ty)?);
        }
        let id = self.alloc_id();
        let mut ops = Vec::with_capacity(1 + field_ids.len());
        ops.push(id);
        ops.extend_from_slice(&field_ids);
        self.types_consts_globals.push(encode_inst(OP_TYPE_STRUCT, &ops)?);
        self.add_name(id, &format!("{}_std430", sdef.name));
        for (i, f) in sdef.fields.iter().enumerate() {
            self.add_member_name(id, i as u32, &f.name);
            self.decorate_member(id, i as u32, &f.ty, f.offset, false);
        }
        self.layout_tys.insert(key, id);
        Ok(id)
    }

    pub(crate) fn layout_buffer_block(&mut self, bid: u32) -> Result<u32, ShaderError> {
        let key = LayoutKey::BufferBlock(bid);
        if let Some(&id) = self.layout_tys.get(&key) {
            return Ok(id);
        }
        let bdef = self
            .ir
            .buffers
            .get(bid as usize)
            .ok_or_else(|| spirv_err(format!("unknown buffer id {bid}")))?;
        self.building_buffers.insert(bid);
        let mut field_ids = Vec::with_capacity(bdef.fields.len());
        for f in &bdef.fields {
            field_ids.push(self.layout_ty(&f.ty)?);
        }
        self.building_buffers.remove(&bid);
        let id = self.alloc_id();
        let mut ops = Vec::with_capacity(1 + field_ids.len());
        ops.push(id);
        ops.extend_from_slice(&field_ids);
        self.types_consts_globals.push(encode_inst(OP_TYPE_STRUCT, &ops)?);
        self.add_name(id, &bdef.name);
        self.add_decorate(id, DEC_BLOCK, &[]);
        for (i, f) in bdef.fields.iter().enumerate() {
            self.add_member_name(id, i as u32, &f.name);
            self.decorate_member(id, i as u32, &f.ty, f.offset, bdef.readonly);
        }
        self.layout_tys.insert(key, id);
        Ok(id)
    }

    pub(crate) fn layout_push_block(&mut self) -> Result<Option<u32>, ShaderError> {
        let Some(pdef) = &self.ir.push else {
            return Ok(None);
        };
        if let Some(&id) = self.layout_tys.get(&LayoutKey::PushBlock) {
            return Ok(Some(id));
        }
        let mut field_ids = Vec::with_capacity(pdef.fields.len());
        for f in &pdef.fields {
            field_ids.push(self.layout_ty(&f.ty)?);
        }
        let id = self.alloc_id();
        let mut ops = Vec::with_capacity(1 + field_ids.len());
        ops.push(id);
        ops.extend_from_slice(&field_ids);
        self.types_consts_globals.push(encode_inst(OP_TYPE_STRUCT, &ops)?);
        self.add_name(id, &pdef.name);
        self.add_decorate(id, DEC_BLOCK, &[]);
        for (i, f) in pdef.fields.iter().enumerate() {
            self.add_member_name(id, i as u32, &f.name);
            self.decorate_member(id, i as u32, &f.ty, f.offset, false);
        }
        self.layout_tys.insert(LayoutKey::PushBlock, id);
        Ok(Some(id))
    }

    fn decorate_member(&mut self, struct_id: u32, idx: u32, ty: &Ty, offset: u32, readonly: bool) {
        self.add_member_decorate(struct_id, idx, DEC_OFFSET, &[offset]);
        if readonly {
            self.add_member_decorate(struct_id, idx, DEC_NON_WRITABLE, &[]);
        }
        let mut cur = ty;
        loop {
            match cur {
                Ty::Array { elem, .. } | Ty::RuntimeArray { elem } => cur = elem,
                Ty::Mat { rows, .. } => {
                    let stride = if *rows == 2 { 8 } else { 16 };
                    self.add_member_decorate(struct_id, idx, DEC_COL_MAJOR, &[]);
                    self.add_member_decorate(struct_id, idx, DEC_MATRIX_STRIDE, &[stride]);
                    break;
                }
                _ => break,
            }
        }
    }

    pub(crate) fn ty_needs_layout_convert(&self, ty: &Ty) -> bool {
        matches!(ty, Ty::Array { .. } | Ty::Struct(_))
    }

    pub(crate) fn const_bool(&mut self, v: bool) -> u32 {
        if let Some(&id) = self.const_bool.get(&v) {
            return id;
        }
        let ty = self.bool_ty();
        let id = self.alloc_id();
        let op = if v { OP_CONSTANT_TRUE } else { OP_CONSTANT_FALSE };
        push_checked(&mut self.emit_err, &mut self.types_consts_globals, op, &[ty, id]);
        self.const_bool.insert(v, id);
        id
    }

    pub(crate) fn const_i32(&mut self, v: i32) -> u32 {
        if let Some(&id) = self.const_i32.get(&v) {
            return id;
        }
        let ty = self.i32_ty();
        let id = self.alloc_id();
        push_checked(
            &mut self.emit_err,
            &mut self.types_consts_globals,
            OP_CONSTANT,
            &[ty, id, v as u32],
        );
        self.const_i32.insert(v, id);
        id
    }

    pub(crate) fn const_u32(&mut self, v: u32) -> u32 {
        if let Some(&id) = self.const_u32.get(&v) {
            return id;
        }
        let ty = self.u32_ty();
        let id = self.alloc_id();
        push_checked(
            &mut self.emit_err,
            &mut self.types_consts_globals,
            OP_CONSTANT,
            &[ty, id, v],
        );
        self.const_u32.insert(v, id);
        id
    }

    pub(crate) fn const_f32(&mut self, v: f32) -> u32 {
        let bits = v.to_bits();
        if let Some(&id) = self.const_f32.get(&bits) {
            return id;
        }
        let ty = self.f32_ty();
        let id = self.alloc_id();
        push_checked(
            &mut self.emit_err,
            &mut self.types_consts_globals,
            OP_CONSTANT,
            &[ty, id, bits],
        );
        self.const_f32.insert(bits, id);
        id
    }

    pub(crate) fn const_composite(&mut self, ty_id: u32, elems: Vec<u32>) -> u32 {
        let key = (ty_id, elems.clone());
        if let Some(&id) = self.const_composite.get(&key) {
            return id;
        }
        let id = self.alloc_id();
        let mut ops = Vec::with_capacity(2 + elems.len());
        ops.push(ty_id);
        ops.push(id);
        ops.extend_from_slice(&elems);
        push_checked(
            &mut self.emit_err,
            &mut self.types_consts_globals,
            OP_CONSTANT_COMPOSITE,
            &ops,
        );
        self.const_composite.insert(key, id);
        id
    }

    pub(crate) fn emit_const_val(&mut self, val: &IrConstVal) -> Result<u32, ShaderError> {
        Ok(match val {
            IrConstVal::Bool(b) => self.const_bool(*b),
            IrConstVal::I32(v) => self.const_i32(*v),
            IrConstVal::U32(v) => self.const_u32(*v),
            IrConstVal::F32(v) => self.const_f32(*v),
            IrConstVal::Composite(ty, elems) => {
                let ty_id = self.value_ty(ty)?;
                let mut elem_ids = Vec::with_capacity(elems.len());
                for e in elems {
                    elem_ids.push(self.emit_const_val(e)?);
                }
                self.const_composite(ty_id, elem_ids)
            }
        })
    }

    pub(crate) fn emit_global_const(&mut self, idx: u32) -> Result<u32, ShaderError> {
        if let Some(id) = self.global_const_ids.get(idx as usize).and_then(|x| *x) {
            return Ok(id);
        }
        let cdef = self
            .ir
            .consts
            .get(idx as usize)
            .ok_or_else(|| spirv_err(format!("unknown global const {idx}")))?;
        let id = match &cdef.value {
            IrConstInit::Literal(val) => self.emit_const_val(val)?,
            IrConstInit::SpecExpr(expr) => self.emit_spec_expr(expr)?,
        };
        self.global_const_ids[idx as usize] = Some(id);
        Ok(id)
    }

    fn emit_spec_expr(&mut self, expr: &IrExpr) -> Result<u32, ShaderError> {
        match &expr.kind {
            IrExprKind::Const(v) => self.emit_const_val(v),
            IrExprKind::SpecConst(idx) => self
                .spec_const_ids
                .get(*idx as usize)
                .copied()
                .ok_or_else(|| spirv_err(format!("unknown spec_const {idx}"))),
            IrExprKind::GlobalConst(idx) => self.emit_global_const(*idx),
            IrExprKind::Unary { op, expr: inner } => {
                let ty_id = self.value_ty(&expr.ty)?;
                let a = self.emit_spec_expr(inner)?;
                let spv_op = match (op, inner.ty.scalar_of()) {
                    (crate::ast::UnOp::Neg, Some(Scalar::I32)) => OP_S_NEGATE,
                    (crate::ast::UnOp::Not, Some(Scalar::Bool)) => OP_LOGICAL_NOT,
                    (crate::ast::UnOp::BitNot, Some(Scalar::I32 | Scalar::U32)) => OP_NOT,
                    _ => return Err(spirv_err("unsupported unary op in spec_const expression")),
                };
                let id = self.alloc_id();
                self.types_consts_globals
                    .push(encode_inst(OP_SPEC_CONSTANT_OP, &[ty_id, id, u32::from(spv_op), a])?);
                Ok(id)
            }
            IrExprKind::Binary { op, lhs, rhs } => {
                let ty_id = self.value_ty(&expr.ty)?;
                let a = self.emit_spec_expr(lhs)?;
                let b = self.emit_spec_expr(rhs)?;
                let scalar = lhs.ty.scalar_of();
                let spv_op = spec_binary_opcode(*op, scalar)?;
                let id = self.alloc_id();
                self.types_consts_globals.push(encode_inst(
                    OP_SPEC_CONSTANT_OP,
                    &[ty_id, id, u32::from(spv_op), a, b],
                )?);
                Ok(id)
            }
            IrExprKind::Select { cond, then_val, else_val } => {
                let ty_id = self.value_ty(&expr.ty)?;
                let c = self.emit_spec_expr(cond)?;
                let t = self.emit_spec_expr(then_val)?;
                let e = self.emit_spec_expr(else_val)?;
                let id = self.alloc_id();
                self.types_consts_globals.push(encode_inst(
                    OP_SPEC_CONSTANT_OP,
                    &[ty_id, id, u32::from(OP_SELECT), c, t, e],
                )?);
                Ok(id)
            }
            IrExprKind::Cast { expr: inner, to } => {
                if &inner.ty == to {
                    return self.emit_spec_expr(inner);
                }
                let ty_id = self.value_ty(to)?;
                let v = self.emit_spec_expr(inner)?;
                match (&inner.ty, to) {
                    (Ty::Scalar(Scalar::Bool), Ty::Scalar(Scalar::U32)) => {
                        let one = self.const_u32(1);
                        let zero = self.const_u32(0);
                        let id = self.alloc_id();
                        self.types_consts_globals.push(encode_inst(
                            OP_SPEC_CONSTANT_OP,
                            &[ty_id, id, u32::from(OP_SELECT), v, one, zero],
                        )?);
                        Ok(id)
                    }
                    (Ty::Scalar(Scalar::Bool), Ty::Scalar(Scalar::I32)) => {
                        let one = self.const_i32(1);
                        let zero = self.const_i32(0);
                        let id = self.alloc_id();
                        self.types_consts_globals.push(encode_inst(
                            OP_SPEC_CONSTANT_OP,
                            &[ty_id, id, u32::from(OP_SELECT), v, one, zero],
                        )?);
                        Ok(id)
                    }
                    (Ty::Scalar(Scalar::U32 | Scalar::I32), Ty::Scalar(Scalar::Bool)) => {
                        let zero = if inner.ty == Ty::Scalar(Scalar::U32) {
                            self.const_u32(0)
                        } else {
                            self.const_i32(0)
                        };
                        let id = self.alloc_id();
                        self.types_consts_globals.push(encode_inst(
                            OP_SPEC_CONSTANT_OP,
                            &[ty_id, id, u32::from(OP_I_NOT_EQUAL), v, zero],
                        )?);
                        Ok(id)
                    }
                    _ => Err(spirv_err(format!("unsupported spec_const cast `{}` -> `{to}`", inner.ty))),
                }
            }
            IrExprKind::Construct { ty, args } => {
                let ty_id = self.value_ty(ty)?;
                let mut elem_ids = Vec::with_capacity(args.len());
                for a in args {
                    elem_ids.push(self.emit_spec_expr(a)?);
                }
                let id = self.alloc_id();
                let mut ops = Vec::with_capacity(2 + elem_ids.len());
                ops.push(ty_id);
                ops.push(id);
                ops.extend_from_slice(&elem_ids);
                self.types_consts_globals
                    .push(encode_inst(OP_SPEC_CONSTANT_COMPOSITE, &ops)?);
                Ok(id)
            }
            _ => Err(spirv_err("unsupported expression inside `#[spec]` derived constant")),
        }
    }

    pub(crate) fn field_layout_info(&self, ty: &Ty) -> Result<(u32, u32, u32), ShaderError> {
        let info = std430_ty_layout(ty, &self.struct_layouts).map_err(spirv_err)?;
        Ok((info.align, info.stride, info.matrix_stride))
    }
}

fn spec_binary_opcode(op: crate::ast::BinOp, scalar: Option<Scalar>) -> Result<u16, ShaderError> {
    use crate::ast::BinOp;
    Ok(match (op, scalar) {
        (BinOp::Add, Some(Scalar::I32 | Scalar::U32)) => OP_I_ADD,
        (BinOp::Sub, Some(Scalar::I32 | Scalar::U32)) => OP_I_SUB,
        (BinOp::Mul, Some(Scalar::I32 | Scalar::U32)) => OP_I_MUL,
        (BinOp::Div, Some(Scalar::U32)) => OP_U_DIV,
        (BinOp::Div, Some(Scalar::I32)) => OP_S_DIV,
        (BinOp::Rem, Some(Scalar::U32)) => OP_U_MOD,
        (BinOp::Rem, Some(Scalar::I32)) => OP_S_REM,
        (BinOp::BitAnd, Some(Scalar::I32 | Scalar::U32)) => OP_BITWISE_AND,
        (BinOp::BitOr, Some(Scalar::I32 | Scalar::U32)) => OP_BITWISE_OR,
        (BinOp::BitXor, Some(Scalar::I32 | Scalar::U32)) => OP_BITWISE_XOR,
        (BinOp::Shl, Some(Scalar::I32 | Scalar::U32)) => OP_SHIFT_LEFT_LOGICAL,
        (BinOp::Shr, Some(Scalar::U32)) => OP_SHIFT_RIGHT_LOGICAL,
        (BinOp::Shr, Some(Scalar::I32)) => OP_SHIFT_RIGHT_ARITHMETIC,
        (BinOp::Eq, Some(Scalar::I32 | Scalar::U32)) => OP_I_EQUAL,
        (BinOp::Ne, Some(Scalar::I32 | Scalar::U32)) => OP_I_NOT_EQUAL,
        (BinOp::Lt, Some(Scalar::U32)) => OP_U_LESS_THAN,
        (BinOp::Lt, Some(Scalar::I32)) => OP_S_LESS_THAN,
        (BinOp::Le, Some(Scalar::U32)) => OP_U_LESS_THAN_EQUAL,
        (BinOp::Le, Some(Scalar::I32)) => OP_S_LESS_THAN_EQUAL,
        (BinOp::Gt, Some(Scalar::U32)) => OP_U_GREATER_THAN,
        (BinOp::Gt, Some(Scalar::I32)) => OP_S_GREATER_THAN,
        (BinOp::Ge, Some(Scalar::U32)) => OP_U_GREATER_THAN_EQUAL,
        (BinOp::Ge, Some(Scalar::I32)) => OP_S_GREATER_THAN_EQUAL,
        (BinOp::Eq, Some(Scalar::Bool)) => OP_LOGICAL_EQUAL,
        (BinOp::Ne, Some(Scalar::Bool)) => OP_LOGICAL_NOT_EQUAL,
        (BinOp::And, Some(Scalar::Bool)) => OP_LOGICAL_AND,
        (BinOp::Or, Some(Scalar::Bool)) => OP_LOGICAL_OR,
        _ => return Err(spirv_err(format!("unsupported binary op {op:?} in spec_const expression"))),
    })
}
