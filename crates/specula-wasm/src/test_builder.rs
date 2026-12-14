//! Minimal WebAssembly binary builder for self-contained unit tests.

use crate::module::{Limits, ValType};

pub fn push_u32(out: &mut Vec<u8>, mut v: u32) {
    loop {
        let mut b = (v & 0x7F) as u8;
        v >>= 7;
        if v != 0 {
            b |= 0x80;
        }
        out.push(b);
        if v == 0 {
            break;
        }
    }
}

pub fn push_i32(out: &mut Vec<u8>, mut v: i32) {
    loop {
        let byte = (v & 0x7F) as u8;
        v >>= 7;
        let done = (v == 0 && (byte & 0x40) == 0) || (v == -1 && (byte & 0x40) != 0);
        out.push(if done { byte } else { byte | 0x80 });
        if done {
            break;
        }
    }
}

pub fn push_i64(out: &mut Vec<u8>, mut v: i64) {
    loop {
        let byte = (v & 0x7F) as u8;
        v >>= 7;
        let done = (v == 0 && (byte & 0x40) == 0) || (v == -1 && (byte & 0x40) != 0);
        out.push(if done { byte } else { byte | 0x80 });
        if done {
            break;
        }
    }
}

pub fn push_str(out: &mut Vec<u8>, s: &str) {
    push_u32(out, s.len() as u32);
    out.extend_from_slice(s.as_bytes());
}

pub fn push_section(out: &mut Vec<u8>, id: u8, payload: &[u8]) {
    out.push(id);
    push_u32(out, payload.len() as u32);
    out.extend_from_slice(payload);
}

pub fn val_byte(ty: ValType) -> u8 {
    match ty {
        ValType::I32 => 0x7F,
        ValType::I64 => 0x7E,
        ValType::F32 => 0x7D,
        ValType::F64 => 0x7C,
    }
}

fn push_limits(out: &mut Vec<u8>, lim: Limits) {
    match lim.max {
        None => {
            out.push(0x00);
            push_u32(out, lim.min);
        }
        Some(max) => {
            out.push(0x01);
            push_u32(out, lim.min);
            push_u32(out, max);
        }
    }
}

/// Fluent instruction encoder for test function bodies.
#[derive(Default)]
pub struct Code {
    bytes: Vec<u8>,
}

impl Code {
    pub fn new() -> Self {
        Self::default()
    }

    pub fn op(mut self, b: u8) -> Self {
        self.bytes.push(b);
        self
    }

    pub fn u32(mut self, v: u32) -> Self {
        push_u32(&mut self.bytes, v);
        self
    }

    pub fn i32_const(mut self, v: i32) -> Self {
        self.bytes.push(0x41);
        push_i32(&mut self.bytes, v);
        self
    }

    pub fn i64_const(mut self, v: i64) -> Self {
        self.bytes.push(0x42);
        push_i64(&mut self.bytes, v);
        self
    }

    pub fn f32_const(mut self, v: f32) -> Self {
        self.bytes.push(0x43);
        self.bytes.extend_from_slice(&v.to_bits().to_le_bytes());
        self
    }

    pub fn f32_bits(mut self, bits: u32) -> Self {
        self.bytes.push(0x43);
        self.bytes.extend_from_slice(&bits.to_le_bytes());
        self
    }

    pub fn f64_const(mut self, v: f64) -> Self {
        self.bytes.push(0x44);
        self.bytes.extend_from_slice(&v.to_bits().to_le_bytes());
        self
    }

    pub fn f64_bits(mut self, bits: u64) -> Self {
        self.bytes.push(0x44);
        self.bytes.extend_from_slice(&bits.to_le_bytes());
        self
    }

    pub fn memarg(mut self, align: u32, offset: u32) -> Self {
        push_u32(&mut self.bytes, align);
        push_u32(&mut self.bytes, offset);
        self
    }

    pub fn fc(mut self, sub: u32) -> Self {
        self.bytes.push(0xFC);
        push_u32(&mut self.bytes, sub);
        self
    }

    pub fn end(mut self) -> Self {
        self.bytes.push(0x0B);
        self
    }

    pub fn finish(mut self) -> Vec<u8> {
        self.bytes.push(0x0B);
        self.bytes
    }
}

struct FuncDef {
    type_idx: u32,
    locals: Vec<(u32, ValType)>,
    body: Vec<u8>,
}

/// Self-contained WebAssembly module binary assembler.
#[derive(Default)]
pub struct WasmBuilder {
    types: Vec<(Vec<ValType>, Vec<ValType>)>,
    imports: Vec<(String, String, Vec<u8>)>,
    funcs: Vec<FuncDef>,
    tables: Vec<Limits>,
    memories: Vec<Limits>,
    globals: Vec<(ValType, bool, Vec<u8>)>,
    exports: Vec<(String, u8, u32)>,
    start: Option<u32>,
    elems: Vec<(u32, Vec<u32>)>,
    emit_data_count: bool,
    override_data_count: Option<u32>,
    data: Vec<(Option<u32>, Vec<u8>)>,
}

impl WasmBuilder {
    pub fn new() -> Self {
        Self::default()
    }

    pub fn add_type(&mut self, params: &[ValType], results: &[ValType]) -> u32 {
        let idx = self.types.len() as u32;
        self.types.push((params.to_vec(), results.to_vec()));
        idx
    }

    pub fn import_func(&mut self, module: &str, name: &str, type_idx: u32) -> u32 {
        let mut desc = vec![0x00];
        push_u32(&mut desc, type_idx);
        let idx = self.imports.iter().filter(|(_, _, d)| d[0] == 0x00).count() as u32;
        self.imports.push((module.to_owned(), name.to_owned(), desc));
        idx
    }

    pub fn import_global(&mut self, module: &str, name: &str, ty: ValType, mutable: bool) {
        let desc = vec![0x03, val_byte(ty), u8::from(mutable)];
        self.imports.push((module.to_owned(), name.to_owned(), desc));
    }

    pub fn add_func(&mut self, type_idx: u32, locals: Vec<(u32, ValType)>, body: Vec<u8>) -> u32 {
        let imp_funcs = self.imports.iter().filter(|(_, _, d)| d[0] == 0x00).count() as u32;
        let idx = imp_funcs + self.funcs.len() as u32;
        self.funcs.push(FuncDef { type_idx, locals, body });
        idx
    }

    pub fn add_table(&mut self, min: u32, max: Option<u32>) {
        self.tables.push(Limits { min, max });
    }

    pub fn add_memory(&mut self, min: u32, max: Option<u32>) {
        self.memories.push(Limits { min, max });
    }

    pub fn add_global(&mut self, ty: ValType, mutable: bool, init_expr: Vec<u8>) -> u32 {
        let imp_globals = self.imports.iter().filter(|(_, _, d)| d[0] == 0x03).count() as u32;
        let idx = imp_globals + self.globals.len() as u32;
        self.globals.push((ty, mutable, init_expr));
        idx
    }

    pub fn export_func(&mut self, name: &str, index: u32) {
        self.exports.push((name.to_owned(), 0x00, index));
    }

    pub fn export_memory(&mut self, name: &str, index: u32) {
        self.exports.push((name.to_owned(), 0x02, index));
    }

    pub fn set_start(&mut self, func_idx: u32) {
        self.start = Some(func_idx);
    }

    pub fn add_active_elem(&mut self, offset: u32, funcs: Vec<u32>) {
        self.elems.push((offset, funcs));
    }

    pub fn add_active_data(&mut self, offset: u32, bytes: Vec<u8>) {
        self.data.push((Some(offset), bytes));
    }

    pub fn add_passive_data(&mut self, bytes: Vec<u8>) {
        self.data.push((None, bytes));
    }

    pub fn enable_data_count(&mut self) {
        self.emit_data_count = true;
    }

    pub fn set_data_count(&mut self, count: u32) {
        self.emit_data_count = true;
        self.override_data_count = Some(count);
    }

    pub fn finish(&self) -> Vec<u8> {
        let mut out = Vec::new();
        out.extend_from_slice(b"\0asm");
        out.extend_from_slice(&[1, 0, 0, 0]);

        if !self.types.is_empty() {
            let mut s = Vec::new();
            push_u32(&mut s, self.types.len() as u32);
            for (p, r) in &self.types {
                s.push(0x60);
                push_u32(&mut s, p.len() as u32);
                for &t in p {
                    s.push(val_byte(t));
                }
                push_u32(&mut s, r.len() as u32);
                for &t in r {
                    s.push(val_byte(t));
                }
            }
            push_section(&mut out, 1, &s);
        }

        if !self.imports.is_empty() {
            let mut s = Vec::new();
            push_u32(&mut s, self.imports.len() as u32);
            for (m, n, d) in &self.imports {
                push_str(&mut s, m);
                push_str(&mut s, n);
                s.extend_from_slice(d);
            }
            push_section(&mut out, 2, &s);
        }

        if !self.funcs.is_empty() {
            let mut s = Vec::new();
            push_u32(&mut s, self.funcs.len() as u32);
            for f in &self.funcs {
                push_u32(&mut s, f.type_idx);
            }
            push_section(&mut out, 3, &s);
        }

        if !self.tables.is_empty() {
            let mut s = Vec::new();
            push_u32(&mut s, self.tables.len() as u32);
            for &lim in &self.tables {
                s.push(0x70);
                push_limits(&mut s, lim);
            }
            push_section(&mut out, 4, &s);
        }

        if !self.memories.is_empty() {
            let mut s = Vec::new();
            push_u32(&mut s, self.memories.len() as u32);
            for &lim in &self.memories {
                push_limits(&mut s, lim);
            }
            push_section(&mut out, 5, &s);
        }

        if !self.globals.is_empty() {
            let mut s = Vec::new();
            push_u32(&mut s, self.globals.len() as u32);
            for (ty, mutable, init) in &self.globals {
                s.push(val_byte(*ty));
                s.push(u8::from(*mutable));
                s.extend_from_slice(init);
            }
            push_section(&mut out, 6, &s);
        }

        if !self.exports.is_empty() {
            let mut s = Vec::new();
            push_u32(&mut s, self.exports.len() as u32);
            for (name, kind, idx) in &self.exports {
                push_str(&mut s, name);
                s.push(*kind);
                push_u32(&mut s, *idx);
            }
            push_section(&mut out, 7, &s);
        }

        if let Some(st) = self.start {
            let mut s = Vec::new();
            push_u32(&mut s, st);
            push_section(&mut out, 8, &s);
        }

        if !self.elems.is_empty() {
            let mut s = Vec::new();
            push_u32(&mut s, self.elems.len() as u32);
            for (off, funcs) in &self.elems {
                push_u32(&mut s, 0);
                s.push(0x41);
                push_i32(&mut s, *off as i32);
                s.push(0x0B);
                push_u32(&mut s, funcs.len() as u32);
                for &f in funcs {
                    push_u32(&mut s, f);
                }
            }
            push_section(&mut out, 9, &s);
        }

        if self.emit_data_count {
            let mut s = Vec::new();
            push_u32(&mut s, self.override_data_count.unwrap_or(self.data.len() as u32));
            push_section(&mut out, 12, &s);
        }

        if !self.funcs.is_empty() {
            let mut s = Vec::new();
            push_u32(&mut s, self.funcs.len() as u32);
            for f in &self.funcs {
                let mut fb = Vec::new();
                push_u32(&mut fb, f.locals.len() as u32);
                for &(n, ty) in &f.locals {
                    push_u32(&mut fb, n);
                    fb.push(val_byte(ty));
                }
                fb.extend_from_slice(&f.body);
                push_u32(&mut s, fb.len() as u32);
                s.extend_from_slice(&fb);
            }
            push_section(&mut out, 10, &s);
        }

        if !self.data.is_empty() {
            let mut s = Vec::new();
            push_u32(&mut s, self.data.len() as u32);
            for (offset, bytes) in &self.data {
                match offset {
                    Some(off) => {
                        push_u32(&mut s, 0);
                        s.push(0x41);
                        push_i32(&mut s, *off as i32);
                        s.push(0x0B);
                    }
                    None => {
                        push_u32(&mut s, 1);
                    }
                }
                push_u32(&mut s, bytes.len() as u32);
                s.extend_from_slice(bytes);
            }
            push_section(&mut out, 11, &s);
        }

        out
    }
}
