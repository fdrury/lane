//! The WebAssembly binary format, written directly (no crates, as the rest
//! of the compiler): LEB128 numbers, a module's sections, and a builder
//! for one function's code.
//!
//! Only what the back end needs is here: the four number types, one
//! memory, mutable globals, imports of functions, exports of functions
//! and the memory, active data segments, and the instructions of the
//! WebAssembly 2.0 core (with `memory.copy` and `memory.fill` from bulk
//! memory, which every current engine has).

#![allow(dead_code)] // The float instructions are written for the float support to come.

/// A value type.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub enum Val {
    I32,
    I64,
    F32,
    F64,
}

impl Val {
    fn byte(self) -> u8 {
        match self {
            Val::I32 => 0x7f,
            Val::I64 => 0x7e,
            Val::F32 => 0x7d,
            Val::F64 => 0x7c,
        }
    }
}

pub fn uleb(out: &mut Vec<u8>, mut v: u64) {
    loop {
        let byte = (v & 0x7f) as u8;
        v >>= 7;
        if v == 0 {
            out.push(byte);
            return;
        }
        out.push(byte | 0x80);
    }
}

pub fn sleb(out: &mut Vec<u8>, mut v: i64) {
    loop {
        let byte = (v & 0x7f) as u8;
        v >>= 7;
        let done = (v == 0 && byte & 0x40 == 0) || (v == -1 && byte & 0x40 != 0);
        if done {
            out.push(byte);
            return;
        }
        out.push(byte | 0x80);
    }
}

fn name(out: &mut Vec<u8>, s: &str) {
    uleb(out, s.len() as u64);
    out.extend_from_slice(s.as_bytes());
}

/// A function signature.
pub type Sig = (Vec<Val>, Vec<Val>);

/// One function's body: its locals beyond the parameters and its code.
pub struct Body {
    pub ty: u32,
    pub locals: Vec<Val>,
    pub code: Vec<u8>,
}

/// A module being built. Imported functions come first in the function
/// index space, so every import is declared before any body is added.
#[derive(Default)]
pub struct Module {
    pub types: Vec<Sig>,
    imports: Vec<(String, String, u32)>,
    func_types: Vec<u32>,
    bodies: Vec<Option<Body>>,
    globals: Vec<(Val, i64)>,
    exports: Vec<(String, u8, u32)>,
    data: Vec<(u32, Vec<u8>)>,
    pub pages: u32,
    names: Vec<(u32, String)>,
    /// Custom sections of our own, after the names: a name and its bytes.
    pub custom: Vec<(String, Vec<u8>)>,
}

impl Module {
    pub fn sig(&mut self, params: &[Val], results: &[Val]) -> u32 {
        let s = (params.to_vec(), results.to_vec());
        if let Some(k) = self.types.iter().position(|t| *t == s) {
            return k as u32;
        }
        self.types.push(s);
        (self.types.len() - 1) as u32
    }

    /// Import a function; its index.
    pub fn import(&mut self, module: &str, field: &str, params: &[Val], results: &[Val]) -> u32 {
        assert!(self.func_types.is_empty(), "imports come first");
        let ty = self.sig(params, results);
        self.imports.push((module.into(), field.into(), ty));
        (self.imports.len() - 1) as u32
    }

    /// Declare a function whose body comes later; its index.
    pub fn declare(&mut self, params: &[Val], results: &[Val], label: &str) -> u32 {
        let ty = self.sig(params, results);
        self.func_types.push(ty);
        self.bodies.push(None);
        let index = (self.imports.len() + self.func_types.len() - 1) as u32;
        self.names.push((index, label.to_string()));
        index
    }

    pub fn signature(&self, func: u32) -> &Sig {
        let k = func as usize;
        let ty = if k < self.imports.len() {
            self.imports[k].2
        } else {
            self.func_types[k - self.imports.len()]
        };
        &self.types[ty as usize]
    }

    pub fn define(&mut self, func: u32, locals: Vec<Val>, code: Vec<u8>) {
        let k = func as usize - self.imports.len();
        self.bodies[k] = Some(Body {
            ty: self.func_types[k],
            locals,
            code,
        });
    }

    /// A mutable global with a starting value; its index.
    pub fn global(&mut self, ty: Val, init: i64) -> u32 {
        self.globals.push((ty, init));
        (self.globals.len() - 1) as u32
    }

    pub fn export_func(&mut self, name: &str, func: u32) {
        self.exports.push((name.into(), 0, func));
    }

    pub fn export_memory(&mut self, name: &str) {
        self.exports.push((name.into(), 2, 0));
    }

    pub fn data(&mut self, at: u32, bytes: Vec<u8>) {
        if !bytes.is_empty() {
            self.data.push((at, bytes));
        }
    }

    pub fn finish(&self) -> Vec<u8> {
        let mut out = b"\0asm".to_vec();
        out.extend_from_slice(&1u32.to_le_bytes());
        let section = |out: &mut Vec<u8>, id: u8, body: Vec<u8>| {
            out.push(id);
            uleb(out, body.len() as u64);
            out.extend_from_slice(&body);
        };
        // Types.
        let mut b = Vec::new();
        uleb(&mut b, self.types.len() as u64);
        for (p, r) in &self.types {
            b.push(0x60);
            uleb(&mut b, p.len() as u64);
            b.extend(p.iter().map(|v| v.byte()));
            uleb(&mut b, r.len() as u64);
            b.extend(r.iter().map(|v| v.byte()));
        }
        section(&mut out, 1, b);
        // Imports.
        let mut b = Vec::new();
        uleb(&mut b, self.imports.len() as u64);
        for (m, f, ty) in &self.imports {
            name(&mut b, m);
            name(&mut b, f);
            b.push(0x00);
            uleb(&mut b, *ty as u64);
        }
        section(&mut out, 2, b);
        // Functions.
        let mut b = Vec::new();
        uleb(&mut b, self.func_types.len() as u64);
        for ty in &self.func_types {
            uleb(&mut b, *ty as u64);
        }
        section(&mut out, 3, b);
        // Memory: one, at least `pages` of 64 KiB, never grown.
        let mut b = Vec::new();
        uleb(&mut b, 1);
        b.push(0x01);
        uleb(&mut b, self.pages as u64);
        uleb(&mut b, self.pages as u64);
        section(&mut out, 5, b);
        // Globals.
        let mut b = Vec::new();
        uleb(&mut b, self.globals.len() as u64);
        for (ty, init) in &self.globals {
            b.push(ty.byte());
            b.push(0x01);
            match ty {
                Val::I32 => {
                    b.push(0x41);
                    sleb(&mut b, *init as i32 as i64);
                }
                Val::I64 => {
                    b.push(0x42);
                    sleb(&mut b, *init);
                }
                Val::F32 => {
                    b.push(0x43);
                    b.extend_from_slice(&(f32::from_bits(*init as u32)).to_le_bytes());
                }
                Val::F64 => {
                    b.push(0x44);
                    b.extend_from_slice(&(*init as u64).to_le_bytes());
                }
            }
            b.push(0x0b);
        }
        section(&mut out, 6, b);
        // Exports.
        let mut b = Vec::new();
        uleb(&mut b, self.exports.len() as u64);
        for (n, kind, index) in &self.exports {
            name(&mut b, n);
            b.push(*kind);
            uleb(&mut b, *index as u64);
        }
        section(&mut out, 7, b);
        // Data count (needed by `memory.copy` and `memory.fill` validation
        // only when data segments are dropped; harmless otherwise).
        let mut b = Vec::new();
        uleb(&mut b, self.data.len() as u64);
        section(&mut out, 12, b);
        // Code.
        let mut b = Vec::new();
        uleb(&mut b, self.bodies.len() as u64);
        for body in &self.bodies {
            let body = body.as_ref().expect("every declared function has a body");
            let mut f = Vec::new();
            // Locals, run-length encoded.
            let mut runs: Vec<(u32, Val)> = Vec::new();
            for v in &body.locals {
                match runs.last_mut() {
                    Some((n, t)) if t == v => *n += 1,
                    _ => runs.push((1, *v)),
                }
            }
            uleb(&mut f, runs.len() as u64);
            for (n, t) in runs {
                uleb(&mut f, n as u64);
                f.push(t.byte());
            }
            f.extend_from_slice(&body.code);
            uleb(&mut b, f.len() as u64);
            b.extend_from_slice(&f);
        }
        section(&mut out, 10, b);
        // Data.
        let mut b = Vec::new();
        uleb(&mut b, self.data.len() as u64);
        for (at, bytes) in &self.data {
            b.push(0x00);
            b.push(0x41);
            sleb(&mut b, *at as i32 as i64);
            b.push(0x0b);
            uleb(&mut b, bytes.len() as u64);
            b.extend_from_slice(bytes);
        }
        section(&mut out, 11, b);
        // Names (a custom section), for engines' stack traces.
        let mut b = Vec::new();
        name(&mut b, "name");
        let mut funcs = Vec::new();
        uleb(&mut funcs, (self.imports.len() + self.names.len()) as u64);
        for (k, (_, f, _)) in self.imports.iter().enumerate() {
            uleb(&mut funcs, k as u64);
            name(&mut funcs, f);
        }
        for (k, n) in &self.names {
            uleb(&mut funcs, *k as u64);
            name(&mut funcs, n);
        }
        b.push(1);
        uleb(&mut b, funcs.len() as u64);
        b.extend_from_slice(&funcs);
        section(&mut out, 0, b);
        for (n, bytes) in &self.custom {
            let mut b = Vec::new();
            name(&mut b, n);
            b.extend_from_slice(bytes);
            section(&mut out, 0, b);
        }
        out
    }
}

/// A block's type: no value, or one value.
#[derive(Clone, Copy)]
pub enum BlockTy {
    Empty,
    One(Val),
}

/// One function's code, instruction by instruction.
#[derive(Default)]
pub struct Code {
    pub bytes: Vec<u8>,
}

macro_rules! simple {
    ($($name:ident = $byte:expr;)*) => {
        $(pub fn $name(&mut self) { self.bytes.push($byte); })*
    };
}

impl Code {
    fn idx(&mut self, op: u8, k: u32) {
        self.bytes.push(op);
        uleb(&mut self.bytes, k as u64);
    }

    fn block_ty(&mut self, op: u8, t: BlockTy) {
        self.bytes.push(op);
        match t {
            BlockTy::Empty => self.bytes.push(0x40),
            BlockTy::One(v) => self.bytes.push(v.byte()),
        }
    }

    pub fn block(&mut self) {
        self.block_ty(0x02, BlockTy::Empty);
    }
    pub fn loop_(&mut self) {
        self.block_ty(0x03, BlockTy::Empty);
    }
    pub fn if_(&mut self) {
        self.block_ty(0x04, BlockTy::Empty);
    }
    pub fn if_val(&mut self, v: Val) {
        self.block_ty(0x04, BlockTy::One(v));
    }
    pub fn br(&mut self, depth: u32) {
        self.idx(0x0c, depth);
    }
    pub fn br_if(&mut self, depth: u32) {
        self.idx(0x0d, depth);
    }
    pub fn call(&mut self, f: u32) {
        self.idx(0x10, f);
    }
    pub fn local_get(&mut self, k: u32) {
        self.idx(0x20, k);
    }
    pub fn local_set(&mut self, k: u32) {
        self.idx(0x21, k);
    }
    pub fn local_tee(&mut self, k: u32) {
        self.idx(0x22, k);
    }
    pub fn global_get(&mut self, k: u32) {
        self.idx(0x23, k);
    }
    pub fn global_set(&mut self, k: u32) {
        self.idx(0x24, k);
    }
    pub fn i32_const(&mut self, v: i32) {
        self.bytes.push(0x41);
        sleb(&mut self.bytes, v as i64);
    }
    pub fn i64_const(&mut self, v: i64) {
        self.bytes.push(0x42);
        sleb(&mut self.bytes, v);
    }
    pub fn f32_const(&mut self, v: f32) {
        self.bytes.push(0x43);
        self.bytes.extend_from_slice(&v.to_le_bytes());
    }
    pub fn f64_const(&mut self, v: f64) {
        self.bytes.push(0x44);
        self.bytes.extend_from_slice(&v.to_le_bytes());
    }

    fn mem(&mut self, op: u8, align: u32, offset: u32) {
        self.bytes.push(op);
        uleb(&mut self.bytes, align as u64);
        uleb(&mut self.bytes, offset as u64);
    }
    pub fn i32_load(&mut self, off: u32) {
        self.mem(0x28, 2, off);
    }
    pub fn i64_load(&mut self, off: u32) {
        self.mem(0x29, 3, off);
    }
    pub fn f32_load(&mut self, off: u32) {
        self.mem(0x2a, 2, off);
    }
    pub fn f64_load(&mut self, off: u32) {
        self.mem(0x2b, 3, off);
    }
    pub fn i32_load16_u(&mut self, off: u32) {
        self.mem(0x2f, 1, off);
    }
    pub fn i32_load8_u(&mut self, off: u32) {
        self.mem(0x2d, 0, off);
    }
    pub fn i64_load8_u(&mut self, off: u32) {
        self.mem(0x31, 0, off);
    }
    pub fn i64_load16_u(&mut self, off: u32) {
        self.mem(0x33, 1, off);
    }
    pub fn i64_load32_u(&mut self, off: u32) {
        self.mem(0x35, 2, off);
    }
    pub fn i32_store(&mut self, off: u32) {
        self.mem(0x36, 2, off);
    }
    pub fn i64_store(&mut self, off: u32) {
        self.mem(0x37, 3, off);
    }
    pub fn f32_store(&mut self, off: u32) {
        self.mem(0x38, 2, off);
    }
    pub fn f64_store(&mut self, off: u32) {
        self.mem(0x39, 3, off);
    }
    pub fn i32_store8(&mut self, off: u32) {
        self.mem(0x3a, 0, off);
    }
    pub fn i64_store8(&mut self, off: u32) {
        self.mem(0x3c, 0, off);
    }
    pub fn i64_store16(&mut self, off: u32) {
        self.mem(0x3d, 1, off);
    }
    pub fn i64_store32(&mut self, off: u32) {
        self.mem(0x3e, 2, off);
    }
    /// `memory.copy` (destination, source, length on the stack).
    pub fn memory_copy(&mut self) {
        self.bytes.extend_from_slice(&[0xfc, 10, 0, 0]);
    }
    /// `memory.fill` (destination, byte, length on the stack).
    pub fn memory_fill(&mut self) {
        self.bytes.extend_from_slice(&[0xfc, 11, 0]);
    }

    simple! {
        unreachable = 0x00;
        nop = 0x01;
        else_ = 0x05;
        end = 0x0b;
        return_ = 0x0f;
        drop = 0x1a;
        select = 0x1b;
        i32_eqz = 0x45;
        i32_eq = 0x46;
        i32_ne = 0x47;
        i32_lt_s = 0x48;
        i32_lt_u = 0x49;
        i32_gt_s = 0x4a;
        i32_gt_u = 0x4b;
        i32_le_s = 0x4c;
        i32_le_u = 0x4d;
        i32_ge_s = 0x4e;
        i32_ge_u = 0x4f;
        i64_eqz = 0x50;
        i64_eq = 0x51;
        i64_ne = 0x52;
        i64_lt_s = 0x53;
        i64_lt_u = 0x54;
        i64_gt_s = 0x55;
        i64_gt_u = 0x56;
        i64_le_s = 0x57;
        i64_le_u = 0x58;
        i64_ge_s = 0x59;
        i64_ge_u = 0x5a;
        f32_eq = 0x5b;
        f32_ne = 0x5c;
        f32_lt = 0x5d;
        f32_gt = 0x5e;
        f32_le = 0x5f;
        f32_ge = 0x60;
        f64_eq = 0x61;
        f64_ne = 0x62;
        f64_lt = 0x63;
        f64_gt = 0x64;
        f64_le = 0x65;
        f64_ge = 0x66;
        i32_add = 0x6a;
        i32_sub = 0x6b;
        i32_mul = 0x6c;
        i32_div_u = 0x6e;
        i32_rem_u = 0x70;
        i32_and = 0x71;
        i32_or = 0x72;
        i32_xor = 0x73;
        i32_shl = 0x74;
        i32_shr_u = 0x76;
        i64_clz = 0x79;
        i64_add = 0x7c;
        i64_sub = 0x7d;
        i64_mul = 0x7e;
        i64_div_s = 0x7f;
        i64_div_u = 0x80;
        i64_rem_s = 0x81;
        i64_rem_u = 0x82;
        i64_and = 0x83;
        i64_or = 0x84;
        i64_xor = 0x85;
        i64_shl = 0x86;
        i64_shr_s = 0x87;
        i64_shr_u = 0x88;
        i64_rotl = 0x89;
        i64_rotr = 0x8a;
        f32_abs = 0x8b;
        f32_neg = 0x8c;
        f32_sqrt = 0x91;
        f32_add = 0x92;
        f32_sub = 0x93;
        f32_mul = 0x94;
        f32_div = 0x95;
        f64_abs = 0x99;
        f64_neg = 0x9a;
        f64_sqrt = 0x9f;
        f64_add = 0xa0;
        f64_sub = 0xa1;
        f64_mul = 0xa2;
        f64_div = 0xa3;
        i32_wrap_i64 = 0xa7;
        i64_extend_i32_s = 0xac;
        i64_extend_i32_u = 0xad;
        i64_trunc_f64_s = 0xb0;
        f32_convert_i64_s = 0xb4;
        f32_convert_i64_u = 0xb5;
        f32_demote_f64 = 0xb6;
        f64_convert_i64_s = 0xb9;
        f64_convert_i64_u = 0xba;
        f64_promote_f32 = 0xbb;
        i64_reinterpret_f64 = 0xbd;
        f64_reinterpret_i64 = 0xbf;
        f32_reinterpret_i32 = 0xbe;
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn leb128_round_numbers() {
        let mut b = Vec::new();
        uleb(&mut b, 624_485);
        assert_eq!(b, [0xe5, 0x8e, 0x26]);
        let mut b = Vec::new();
        sleb(&mut b, -123_456);
        assert_eq!(b, [0xc0, 0xbb, 0x78]);
        let mut b = Vec::new();
        sleb(&mut b, 63);
        assert_eq!(b, [0x3f]);
        let mut b = Vec::new();
        sleb(&mut b, 64);
        assert_eq!(b, [0xc0, 0x00]);
        let mut b = Vec::new();
        sleb(&mut b, i64::MIN);
        assert_eq!(b.len(), 10);
    }

    #[test]
    fn an_empty_module_has_the_header_and_its_sections() {
        let m = Module {
            pages: 1,
            ..Default::default()
        };
        let bytes = m.finish();
        assert_eq!(&bytes[..8], b"\0asm\x01\0\0\0");
    }
}
