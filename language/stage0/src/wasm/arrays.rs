//! Arrays and text in linear memory.
//!
//! An array or a text is an *object* in static memory, and an IR value of
//! one is its address, an i32. The object starts with a header, then the
//! elements, row after row (the last index varies fastest):
//!
//! | Bytes | Array of rank r | Text |
//! |-------|-----------------|------|
//! | 0..4 | length of dimension 1 | characters in use |
//! | 4..8 | length of dimension 2 (0 if r = 1) | capacity |
//! | 8.. | further lengths, to a multiple of 8 | |
//! | header.. | the elements | the characters |
//!
//! So a text and a character array of rank 1 are read the same way: the
//! word at 0 is how many characters there are. An element takes 8 bytes
//! (a whole number, a 64-bit pattern), 4 (a choice, a 32-bit pattern), 2,
//! or 1 (a character, a flag, a byte, an 8-bit pattern), as natively.
//!
//! Every object has its own storage, laid out when compiling: a
//! variable's in its routine's static memory (a routine that doesn't
//! recurse has one frame at a time, so its locals can be static, as the
//! main procedure's are natively, LN-1125), and each instruction that
//! makes a new array or text (a list, a fill, a literal) its own buffer.
//! A parameter is the caller's object, read in place: Lane's parameters
//! are read-only.

use super::encode::Val;
use super::gen::{describe, unsupported, FnGen, G};
use crate::ir::{DeclInfo, Op, Slot};
use crate::span::Span;
use crate::taster::CheckKind;
use crate::types::{Dim, Type};
use crate::value::Value;

/// What an object holds.
#[derive(Clone, Debug, PartialEq)]
pub enum Shape {
    /// Text of a capacity (`None`: known only when running).
    Text(Option<u32>),
    /// An array of scalars or records: the element type and each
    /// dimension's length.
    Array(Type, Vec<Option<u64>>),
    /// A record, by its type's lowercased name (`records.rs`).
    Record(std::rc::Rc<str>),
}

impl Shape {
    pub fn rank(&self) -> usize {
        match self {
            Shape::Text(_) => 1,
            Shape::Array(_, dims) => dims.len(),
            Shape::Record(_) => 0,
        }
    }

    /// Bytes per element.
    pub fn elem_size(&self) -> u32 {
        match self {
            Shape::Text(_) => 1,
            Shape::Array(e, _) => elem_size(e).expect("a laid-out element"),
            Shape::Record(_) => 0,
        }
    }

    /// The type of an element: a text's characters, an array's elements.
    pub fn elem(&self) -> Option<Type> {
        match self {
            Shape::Text(_) => Some(Type::Character),
            Shape::Array(e, _) => Some(e.clone()),
            Shape::Record(_) => None,
        }
    }

    pub fn header(&self) -> u32 {
        match self {
            Shape::Record(_) => 0,
            _ => header_bytes(self.rank()),
        }
    }

    /// Every length, when all are known.
    pub fn fixed(&self) -> Option<Vec<u64>> {
        match self {
            Shape::Text(c) => c.map(|c| vec![u64::from(c)]),
            Shape::Array(_, dims) => dims.iter().copied().collect(),
            Shape::Record(_) => Some(Vec::new()),
        }
    }

    /// The bytes an object of this shape takes, when its lengths are known.
    pub fn bytes(&self) -> Option<u64> {
        if let Shape::Record(r) = self {
            return super::records::layout(r).map(|l| u64::from(l.size));
        }
        let dims = self.fixed()?;
        let mut n = u64::from(self.elem_size());
        for d in dims {
            n = n.checked_mul(d)?;
        }
        n.checked_add(u64::from(self.header()))
    }
}

pub fn header_bytes(rank: usize) -> u32 {
    ((4 * rank as u32).div_ceil(8) * 8).max(8)
}

/// Bytes per element of a scalar type, as natively.
pub fn elem_size(t: &Type) -> Option<u32> {
    match t {
        Type::Whole | Type::Bits(64) | Type::Bits(0) | Type::Float => Some(8),
        Type::Choice(_) | Type::Bits(32) | Type::Float32 => Some(4),
        Type::Bits(16) => Some(2),
        Type::Character | Type::Flag | Type::Byte | Type::Bits(8) => Some(1),
        Type::Record(r) => super::records::layout(r).map(|l| l.size),
        Type::Wide(_) => Some(16),
        _ => None,
    }
}

/// Lay out an object of a shape whose lengths are all known in static
/// memory: its address, its headers (and those of the objects inside it)
/// written.
pub fn lay_out(s: &mut super::gen::Statics, shape: &Shape) -> Option<u32> {
    shape.fixed()?;
    let bytes = shape.bytes().filter(|&b| b < 0x4000_0000)?;
    s.align(8);
    let at = s.addr();
    let base = s.image.len();
    s.image.resize(base + bytes as usize, 0);
    super::records::write_headers(&mut s.image, base, shape);
    Some(at)
}

/// The shape of an array or text type, if the back end keeps it.
pub fn shape_of(t: &Type) -> Option<Shape> {
    let fixed = |d: &Dim| match d {
        Dim::Fixed(n) => Some(*n),
        Dim::Dynamic => None,
    };
    match t {
        Type::Text(d) => Some(Shape::Text(fixed(d).map(|n| n as u32))),
        Type::Array(e, dims) => {
            elem_size(e)?;
            Some(Shape::Array(
                (**e).clone(),
                dims.iter().map(fixed).collect(),
            ))
        }
        Type::Record(r) => {
            super::records::layout(r)?;
            Some(Shape::Record(r.clone()))
        }
        // 16 bytes, as a record of its own (`wide.rs`).
        Type::Wide(_) => Some(Shape::Record(std::rc::Rc::from(super::records::WIDE))),
        // A collection, as a record of its own (`colls.rs`).
        Type::Collection(c) => super::colls::layout(c).map(|l| Shape::Record(l.name.clone())),
        _ => None,
    }
}

impl FnGen<'_, '_> {
    /// Lay out an object of a shape whose lengths are all known: its
    /// address, its header written.
    pub(super) fn static_object(&mut self, shape: &Shape, span: Span) -> G<u32> {
        shape
            .fixed()
            .ok_or_else(|| unsupported(span, "arrays whose size is known only when running"))?;
        lay_out(&mut self.g.statics, shape).ok_or_else(|| unsupported(span, "an array this large"))
    }

    /// The shape of an IR value, or L1320.
    pub(super) fn shape_at(&self, at: u32) -> G<Shape> {
        let t = self.ty(at);
        shape_of(t).ok_or_else(|| unsupported(self.span(at), describe(t)))
    }

    /// The shape of a slot's value: its declared lengths where the type
    /// has none.
    pub(super) fn slot_shape(&self, slot: Slot) -> Option<Shape> {
        let info = match slot {
            Slot::Local(k) => self.func.map(|f| &self.ir().funcs[f].locals[k as usize])?,
            Slot::Global(k) => &self.ir().global_names[k as usize],
        };
        // A nullable object's, when it is known present (`load`).
        let shape = shape_of(super::gen::plain(&info.ty))?;
        Some(match shape {
            Shape::Text(None) => {
                let cap = info.dims.first().copied().flatten();
                Shape::Text(cap.and_then(|c| u32::try_from(c).ok()))
            }
            Shape::Array(e, dims) => {
                let dims = dims
                    .iter()
                    .enumerate()
                    .map(|(k, d)| {
                        d.or_else(|| {
                            info.dims
                                .get(k)
                                .copied()
                                .flatten()
                                .and_then(|n| u64::try_from(n).ok())
                        })
                    })
                    .collect();
                Shape::Array(e, dims)
            }
            s => s,
        })
    }

    /// Push the element at the address on the stack (a record's address
    /// is its value).
    pub(super) fn load_elem(&mut self, elem: &Type) {
        match elem {
            Type::Record(_) | Type::Wide(_) => return,
            Type::Float => return self.code.f64_load(0),
            Type::Float32 => return self.code.f32_load(0),
            _ => {}
        }
        match elem_size(elem) {
            Some(8) => self.code.i64_load(0),
            Some(4) => self.code.i64_load32_u(0),
            Some(2) => self.code.i64_load16_u(0),
            _ if *elem == Type::Flag => self.code.i32_load8_u(0),
            _ => self.code.i64_load8_u(0),
        }
    }

    /// Store the value on the stack at the address under it (a record is
    /// copied).
    pub(super) fn store_elem(&mut self, elem: &Type) {
        if let Type::Record(_) | Type::Wide(_) = elem {
            self.code
                .i32_const(elem_size(elem).expect("laid out") as i32);
            self.code.memory_copy();
            return;
        }
        match elem {
            Type::Float => return self.code.f64_store(0),
            Type::Float32 => return self.code.f32_store(0),
            _ => {}
        }
        match elem_size(elem) {
            Some(8) => self.code.i64_store(0),
            Some(4) => self.code.i64_store32(0),
            Some(2) => self.code.i64_store16(0),
            _ if *elem == Type::Flag => self.code.i32_store8(0),
            _ => self.code.i64_store8(0),
        }
    }

    /// Push dimension `k`'s length (as i64) of the object in local `p`.
    fn len_of(&mut self, p: u32, k: usize) {
        self.code.local_get(p);
        self.code.i64_load32_u(4 * k as u32);
    }

    /// Check index `i` (an i64 local) against dimension `k` of the object
    /// in local `p` (L1001, `value::outside`), unless proved.
    pub(super) fn bounds(&mut self, p: u32, i: u32, k: usize, rank: usize, at: u32, proved: bool) {
        if proved {
            return;
        }
        let span = self.span(at);
        let within = crate::value::in_dimension(crate::value::dimension(k, rank));
        let msg =
            |rest: String| crate::value::rt("L1001", span, format!("\u{1}p0\u{1}{rest}{within}"));
        let len = self.temp(Val::I64, 20);
        self.len_of(p, k);
        self.code.local_set(len);
        self.code.local_get(i);
        self.code.i64_const(0);
        self.code.i64_lt_s();
        self.stop_if(&msg(" is before first".into()), &[i]);
        self.code.local_get(i);
        self.code.local_get(len);
        self.code.i64_ge_s();
        self.code.if_();
        self.code.local_get(len);
        self.code.i64_eqz();
        self.stop_if(&msg(" is outside an empty array".into()), &[i]);
        let last = self.temp(Val::I64, 21);
        self.code.local_get(len);
        self.code.i64_const(1);
        self.code.i64_sub();
        self.code.local_set(last);
        self.stop(&msg(" is past last (\u{1}p1\u{1})".into()), &[i, last]);
        self.code.end();
    }

    /// The decisions on the bounds checks of `at`'s indices, in order:
    /// `true` where proved (R100).
    pub(super) fn index_proofs(&self, at: u32) -> Vec<bool> {
        let Some(&first) = self.g.sites.get(&at) else {
            return Vec::new();
        };
        self.ir().sites[first..]
            .iter()
            .take_while(|s| s.at == at)
            .filter(|s| s.kind == CheckKind::Index)
            .map(|s| matches!(s.decision, crate::ir::Decision::Omitted(_)))
            .collect()
    }

    /// With `n` indices on the stack (the last on top) into the object in
    /// local `p`: check each, then push the element's address (i32).
    fn element_address(&mut self, p: u32, shape: &Shape, n: usize, at: u32) -> G<()> {
        if n != shape.rank() {
            return Err(unsupported(
                self.span(at),
                "a row of an array as a value of its own",
            ));
        }
        let proofs = self.index_proofs(at);
        let idx: Vec<u32> = (0..n).map(|k| self.temp(Val::I64, 30 + k as u32)).collect();
        for &l in idx.iter().rev() {
            self.code.local_set(l);
        }
        self.element_address_of(p, shape, &idx, &proofs, at)
    }

    /// The element's address (i32) in the object in local `p`, its
    /// indices in the i64 locals `idx`, each checked unless `proofs` says
    /// it is proved.
    pub(super) fn element_address_of(
        &mut self,
        p: u32,
        shape: &Shape,
        idx: &[u32],
        proofs: &[bool],
        at: u32,
    ) -> G<()> {
        let rank = shape.rank();
        if idx.len() != rank || rank == 0 {
            return Err(unsupported(
                self.span(at),
                "a row of an array as a value of its own",
            ));
        }
        for (k, &l) in idx.iter().enumerate() {
            let proved = proofs.get(k).copied().unwrap_or(false);
            self.bounds(p, l, k, rank, at, proved);
        }
        // offset = ((i0 * len1 + i1) * len2 + i2) ...
        self.code.local_get(idx[0]);
        for (k, &l) in idx.iter().enumerate().skip(1) {
            self.len_of(p, k);
            self.code.i64_mul();
            self.code.local_get(l);
            self.code.i64_add();
        }
        let size = shape.elem_size();
        if size != 1 {
            self.code.i64_const(i64::from(size));
            self.code.i64_mul();
        }
        self.code.i32_wrap_i64();
        self.code.local_get(p);
        self.code.i32_add();
        self.code.i32_const(shape.header() as i32);
        self.code.i32_add();
        Ok(())
    }

    /// The object of a slot: its address in a fresh i32 local.
    fn slot_object(&mut self, slot: Slot, at: u32) -> G<u32> {
        self.load(slot, at)?;
        let p = self.temp(Val::I32, 40);
        self.code.local_set(p);
        Ok(p)
    }

    pub(super) fn slot_shape_or(&self, slot: Slot, at: u32) -> G<Shape> {
        self.slot_shape(slot).ok_or_else(|| {
            let t = match slot {
                Slot::Local(k) => self
                    .func
                    .map(|f| self.ir().funcs[f].locals[k as usize].ty.clone())
                    .unwrap_or(Type::Unknown),
                Slot::Global(k) => self.ir().global_names[k as usize].ty.clone(),
            };
            unsupported(self.span(at), describe(&t))
        })
    }

    pub(super) fn load_index(&mut self, slot: Slot, n: u8, at: u32) -> G<()> {
        let shape = self.slot_shape_or(slot, at)?;
        if usize::from(n) < shape.rank() {
            return self.load_row(slot, n, at);
        }
        let elem = shape
            .elem()
            .ok_or_else(|| unsupported(self.span(at), "indexing a record"))?;
        let p = self.slot_object(slot, at)?;
        self.element_address(p, &shape, n as usize, at)?;
        self.load_elem(&elem);
        Ok(())
    }

    pub(super) fn store_index(&mut self, slot: Slot, n: u8, at: u32) -> G<()> {
        let shape = self.slot_shape_or(slot, at)?;
        let elem = shape
            .elem()
            .ok_or_else(|| unsupported(self.span(at), "indexing a record"))?;
        let v = self.temp(super::gen::held(&elem).expect("laid out"), 41);
        self.code.local_set(v);
        let p = self.slot_object(slot, at)?;
        self.element_address(p, &shape, n as usize, at)?;
        self.code.local_get(v);
        self.store_elem(&elem);
        Ok(())
    }

    /// `.capacity()` or `.used()` of a slot's array, `n` indices deep.
    pub(super) fn length_of(&mut self, slot: Slot, n: u8, used: bool, at: u32) -> G<()> {
        let shape = self.slot_shape_or(slot, at)?;
        let p = self.slot_object(slot, at)?;
        let n = n as usize;
        if n > 0 {
            // Indices into the outer dimensions, each checked.
            let rank = shape.rank();
            let proofs = self.index_proofs(at);
            let idx: Vec<u32> = (0..n).map(|k| self.temp(Val::I64, 30 + k as u32)).collect();
            for &l in idx.iter().rev() {
                self.code.local_set(l);
            }
            for (k, &l) in idx.iter().enumerate() {
                let proved = proofs.get(k).copied().unwrap_or(false);
                self.bounds(p, l, k, rank, at, proved);
            }
        }
        self.length_in(p, &shape, n, used);
        Ok(())
    }

    /// Push the length of dimension `k` of the object in local `p`: a
    /// text's capacity unless `used`.
    fn length_in(&mut self, p: u32, shape: &Shape, k: usize, used: bool) {
        match shape {
            Shape::Text(_) if !used => {
                self.code.local_get(p);
                self.code.i64_load32_u(4);
            }
            _ => self.len_of(p, k),
        }
    }

    /// `LengthTop`/`LengthDim` on the object on the stack.
    pub(super) fn length_top(&mut self, k: usize, used: bool, at: u32) -> G<()> {
        let o = self.operand(at, 0);
        let shape = self.shape_at(o)?;
        let p = self.temp(Val::I32, 40);
        self.code.local_set(p);
        if k == 0 {
            self.length_in(p, &shape, 0, used);
        } else {
            // A later dimension of an array with no rows has none either
            // (`value::dim_length`).
            self.len_of(p, k);
            for j in 0..k {
                self.len_of(p, j);
                self.code.i64_eqz();
                let r = self.temp(Val::I64, 22);
                let c = self.temp(Val::I32, 23);
                self.code.local_set(c);
                self.code.local_set(r);
                self.code.i64_const(0);
                self.code.local_get(r);
                self.code.local_get(c);
                self.code.select();
            }
        }
        Ok(())
    }

    /// A constant array or text: its object in static memory.
    pub(super) fn const_object(&mut self, items: &[Value], at: u32) -> G<()> {
        let span = self.span(at);
        let shape = self.shape_at(at)?;
        // The static type gives the lengths; a text's capacity may be
        // more than its characters (LN-195).
        let flat = flatten(items).ok_or_else(|| unsupported(span, "this constant"))?;
        let shape = match shape {
            Shape::Text(None) => Shape::Text(Some(flat.len() as u32)),
            s => s,
        };
        let addr = self.static_object(&shape, span)?;
        let size = shape.elem_size() as usize;
        let data = (addr + shape.header()) as usize - super::runtime::STATIC_BASE as usize;
        let img = &mut self.g.statics.image;
        for (k, v) in flat.iter().enumerate() {
            let bytes = v.to_le_bytes();
            img[data + k * size..data + (k + 1) * size].copy_from_slice(&bytes[..size]);
        }
        if let Shape::Text(_) = shape {
            let base = addr as usize - super::runtime::STATIC_BASE as usize;
            img[base..base + 4].copy_from_slice(&(flat.len() as u32).to_le_bytes());
        }
        self.code.i32_const(addr as i32);
        Ok(())
    }

    /// `MakeList(n)` of scalars: a new object, the items stored in order.
    pub(super) fn make_list(&mut self, n: u32, at: u32) -> G<()> {
        let span = self.span(at);
        let shape = self.shape_at(at)?;
        let Shape::Array(elem, dims) = &shape else {
            return Err(unsupported(span, "this list"));
        };
        if dims.len() != 1
            || super::gen::held(elem).is_none()
            || shape_of(elem).is_some_and(|s| !matches!(s, Shape::Record(_)))
        {
            return Err(unsupported(span, "lists of arrays"));
        }
        let shape = Shape::Array(elem.clone(), vec![Some(u64::from(n))]);
        let addr = self.static_object(&shape, span)?;
        let v = super::gen::held(elem).expect("laid out");
        let size = shape.elem_size();
        // The last item is on top: store from the end.
        for k in (0..n).rev() {
            let t = self.temp(v, 41);
            self.code.local_set(t);
            self.code
                .i32_const((addr + shape.header() + k * size) as i32);
            self.code.local_get(t);
            self.store_elem(elem);
        }
        self.code.i32_const(addr as i32);
        Ok(())
    }

    /// The constant value an instruction gives, if it is one: a literal,
    /// or a constant's value.
    fn constant_of(&self, at: u32) -> Option<i64> {
        let ir = self.ir();
        match &ir.code[at as usize] {
            Op::Const(k) => match &ir.consts[*k as usize] {
                Value::Int(n) => Some(*n),
                _ => None,
            },
            Op::Load(Slot::Global(k)) => ir.global_names[*k as usize]
                .konst
                .and_then(|n| i64::try_from(n).ok()),
            Op::Load(Slot::Local(k)) => self
                .func
                .and_then(|f| ir.funcs[f].locals[*k as usize].konst)
                .and_then(|n| i64::try_from(n).ok()),
            _ => None,
        }
    }

    /// `MakeFill(n)`: an object of the sizes (constants) filled with the
    /// value on top.
    pub(super) fn make_fill(&mut self, n: u8, at: u32) -> G<()> {
        let span = self.span(at);
        let n = n as usize;
        let mut dims = Vec::new();
        for k in 0..n {
            let o = self.operand(at, k);
            match self.constant_of(o) {
                Some(d) if d > 0 => dims.push(Some(d as u64)),
                _ => {
                    return Err(unsupported(
                        span,
                        "arrays whose size is known only when running",
                    ))
                }
            }
        }
        let fill = self.operand(at, n);
        // A literal pattern fills elements of the size the place gives
        // (`retype`).
        let elem = match (self.ty(at), self.ty(fill)) {
            (Type::Array(e, _), f)
                if super::gen::val_of(e) == Some(Val::I64)
                    && super::gen::val_of(f) == Some(Val::I64) =>
            {
                (**e).clone()
            }
            (_, f) => f.clone(),
        };
        let Some(v) = super::gen::val_of(&elem).or_else(|| match &elem {
            Type::Record(_) | Type::Wide(_) => super::gen::held(&elem),
            _ => None,
        }) else {
            return Err(unsupported(span, format!("arrays of {}", describe(&elem))));
        };
        let shape = Shape::Array(elem.clone(), dims);
        let addr = self.static_object(&shape, span)?;
        let value = self.temp(v, 41);
        self.code.local_set(value);
        for _ in 0..n {
            self.code.drop();
        }
        self.fill_object(addr, &shape, value);
        self.code.i32_const(addr as i32);
        Ok(())
    }

    /// `FillLike` (R113): `{ all := v }` stored where the place's sizes
    /// are known, an array of them with every element `v`
    /// (`value::filled_like`). The place's value is dropped.
    pub(super) fn fill_like(&mut self, at: u32) -> G<()> {
        let span = self.span(at);
        let place = self.ty(self.operand(at, 0)).clone();
        let fill = super::gen::plain(self.ty(self.operand(at, 1))).clone();
        let shape = match shape_of(&place) {
            Some(Shape::Array(elem, dims))
                if dims.iter().all(|d| d.is_some_and(|n| n > 0)) && elem == fill =>
            {
                Shape::Array(elem, dims)
            }
            _ => {
                return Err(unsupported(
                    span,
                    format!("`{{ all := ... }}` stored in {}", describe(&place)),
                ))
            }
        };
        let Shape::Array(elem, _) = &shape else {
            unreachable!("an array")
        };
        if elem != &fill {
            return Err(unsupported(span, "`{ all := ... }` of another type"));
        }
        let Some(v) = super::gen::held(elem) else {
            return Err(unsupported(span, format!("arrays of {}", describe(elem))));
        };
        let addr = self.static_object(&shape, span)?;
        let value = self.temp(v, 41);
        self.code.local_set(value);
        self.code.drop();
        self.fill_object(addr, &shape, value);
        self.code.i32_const(addr as i32);
        Ok(())
    }

    /// `FitLike`: the list, after the VM's check that it has the place's
    /// lengths (`value::fitted_like`), dimension by dimension, deeper
    /// only where there are rows.
    pub(super) fn fit_like(&mut self, at: u32) -> G<()> {
        let span = self.span(at);
        let place = self.ty(self.operand(at, 0)).clone();
        let list = self.ty(self.operand(at, 1)).clone();
        let (t_shape, l_shape) = match (shape_of(&place), shape_of(&list)) {
            (Some(t @ Shape::Array(..)), Some(l @ Shape::Array(..)))
                if t.rank() == l.rank()
                    && t.elem() == l.elem()
                    && !matches!(t.elem(), Some(Type::Bits(_) | Type::Character)) =>
            {
                (t, l)
            }
            _ => {
                return Err(unsupported(
                    span,
                    format!("a list stored in {}", describe(&place)),
                ))
            }
        };
        debug_assert_eq!(t_shape.header(), l_shape.header());
        let l = self.temp(Val::I32, 42);
        let t = self.temp(Val::I32, 43);
        let go = self.temp(Val::I32, 44);
        let got = self.temp(Val::I64, 45);
        let want = self.temp(Val::I64, 46);
        self.code.local_set(l);
        self.code.local_set(t);
        self.code.i32_const(1);
        self.code.local_set(go);
        let msg = crate::value::rt(
            "L1011",
            span,
            "\u{1}d0\u{1} items can't fill an array of \u{1}d1\u{1}",
        );
        for j in 0..t_shape.rank() as u32 {
            self.code.local_get(l);
            self.code.i64_load32_u(4 * j);
            self.code.local_set(got);
            self.code.local_get(t);
            self.code.i64_load32_u(4 * j);
            self.code.local_set(want);
            self.code.local_get(go);
            self.code.if_();
            self.code.local_get(got);
            self.code.local_get(want);
            self.code.i64_ne();
            self.stop_if(&msg, &[got, want]);
            self.code.end();
            self.code.local_get(go);
            self.code.local_get(want);
            self.code.i64_const(0);
            self.code.i64_ne();
            self.code.i32_and();
            self.code.local_set(go);
        }
        self.code.local_get(l);
        Ok(())
    }

    /// Store the scalar in local `value` in every element of the object at
    /// `addr` (its lengths known).
    fn fill_object(&mut self, addr: u32, shape: &Shape, value: u32) {
        let count: u64 = shape.fixed().expect("known").iter().product();
        let size = shape.elem_size();
        let data = addr + shape.header();
        let Shape::Array(elem, _) = shape else {
            return;
        };
        let elem = elem.clone();
        if size == 1 && !matches!(elem, Type::Record(_) | Type::Wide(_)) {
            // memory.fill with the byte.
            self.code.i32_const(data as i32);
            self.code.local_get(value);
            if elem != Type::Flag {
                self.code.i32_wrap_i64();
            }
            self.code.i32_const(count as i32);
            self.code.memory_fill();
            return;
        }
        let p = self.temp(Val::I32, 42);
        let end = data + count as u32 * size;
        self.code.i32_const(data as i32);
        self.code.local_set(p);
        self.code.block();
        self.code.loop_();
        self.code.local_get(p);
        self.code.i32_const(end as i32);
        self.code.i32_ge_u();
        self.code.br_if(1);
        self.code.local_get(p);
        self.code.local_get(value);
        self.store_elem(&elem);
        self.code.local_get(p);
        self.code.i32_const(size as i32);
        self.code.i32_add();
        self.code.local_set(p);
        self.code.br(0);
        self.code.end();
        self.code.end();
    }

    /// `Declare`, `Store` or `Set` of an array or text slot: copy the
    /// object on the stack into the slot's own, with the VM's checks
    /// (`vm::fit`, `value::store_into`).
    pub(super) fn store_object(&mut self, slot: Slot, info: Option<DeclInfo>, at: u32) -> G<()> {
        let span = self.span(at);
        let dest = self.slot_shape_or(slot, at)?;
        let declare = info.is_some();
        let sized = info.is_some_and(|i| i.sizes == 1);
        let value_at = self.operand(at, usize::from(sized));
        let src_ty = super::gen::plain(self.ty(value_at)).clone();
        let src = self.temp(Val::I32, 43);
        let d = self.temp(Val::I32, 44);
        if src_ty == Type::Character {
            // A single character is a text of one (R21): build it.
            let one = self.static_object(&Shape::Text(Some(1)), span)?;
            let c = self.temp(Val::I64, 45);
            self.code.local_set(c);
            self.code.i32_const((one + 8) as i32);
            self.code.local_get(c);
            self.code.i64_store8(0);
            self.code.i32_const(one as i32);
            self.code.i32_const(1);
            self.code.i32_store(0);
            self.code.i32_const(one as i32);
        } else if shape_of(&src_ty).is_none() {
            return Err(unsupported(span, describe(&src_ty)));
        }
        self.code.local_set(src);
        let size = self.temp(Val::I64, 46);
        if sized {
            self.code.local_set(size);
        }
        self.load(slot, at)?;
        self.code.local_set(d);
        let size = sized.then_some(size);
        self.copy_object(d, &dest, src, &src_ty, size, declare, at)
    }

    /// Copy the object in local `src` (of type `src_ty`) into the object of
    /// shape `dest` in local `d`, with the VM's checks: a declaration's
    /// size (`size`, an i64 local), text that doesn't fit, an array of
    /// another length (`declare`: the checker has seen to that).
    #[allow(clippy::too_many_arguments)]
    pub(super) fn copy_object(
        &mut self,
        d: u32,
        dest: &Shape,
        src: u32,
        src_ty: &Type,
        size: Option<u32>,
        declare: bool,
        at: u32,
    ) -> G<()> {
        let span = self.span(at);
        let sized = size.is_some();
        let size = size.unwrap_or(0);
        if let Shape::Record(name) = dest {
            if super::colls::by_name(name).is_some() {
                return self.copy_collection_object(d, name, src, src_ty, at);
            }
            let bytes = dest.bytes().expect("laid out");
            self.code.local_get(d);
            self.code.local_get(src);
            self.code.i32_const(bytes as i32);
            self.code.memory_copy();
            return Ok(());
        }
        let n = self.temp(Val::I64, 47);
        self.code.local_get(src);
        self.code.i64_load32_u(0);
        self.code.local_set(n);
        match &dest {
            Shape::Text(_) => {
                // Text keeps its capacity and takes the characters in use
                // (LN-232): longer text never fits.
                let cap = self.temp(Val::I64, 48);
                self.code.local_get(d);
                self.code.i64_load32_u(4);
                self.code.local_set(cap);
                if sized {
                    // A declaration's capacity is the size written.
                    self.code.local_get(size);
                    self.code.local_set(cap);
                }
                self.code.local_get(n);
                self.code.local_get(cap);
                self.code.i64_gt_s();
                let msg = crate::value::rt(
                    "L1011",
                    span,
                    "text of \u{1}d0\u{1} characters doesn't fit in a text of \u{1}d1\u{1}",
                )
                .with_help("text longer than where it is stored is never cut (LN-232)");
                self.stop_if(&msg, &[n, cap]);
                // The characters, then the count in use.
                self.code.local_get(d);
                self.code.i32_const(8);
                self.code.i32_add();
                self.code.local_get(src);
                self.code.i32_const(8);
                self.code.i32_add();
                self.code.local_get(n);
                self.code.i32_wrap_i64();
                self.code.memory_copy();
                self.code.local_get(d);
                self.code.local_get(n);
                self.code.i64_store32(0);
            }
            Shape::Array(..) => {
                let len = self.temp(Val::I64, 48);
                self.code.local_get(d);
                self.code.i64_load32_u(0);
                self.code.local_set(len);
                if sized {
                    self.code.local_get(n);
                    self.code.local_get(size);
                    self.code.i64_ne();
                    let msg = crate::value::rt(
                        "L1011",
                        span,
                        "\u{1}d0\u{1} items can't initialize an array of \u{1}d1\u{1}",
                    );
                    self.stop_if(&msg, &[n, size]);
                }
                self.code.local_get(n);
                self.code.local_get(len);
                self.code.i64_ne();
                if declare {
                    // The checker gave the declaration its value's shape.
                    self.code.if_();
                    self.code.unreachable();
                    self.code.end();
                } else {
                    let msg = crate::value::rt(
                        "L1011",
                        span,
                        "cannot store \u{1}d0\u{1} items into an array of \u{1}d1\u{1}",
                    )
                    .with_help("an array is stored whole, from an array of its length");
                    self.stop_if(&msg, &[n, len]);
                }
                // The rows' lengths agree by type; copy every element.
                let bytes = dest.bytes();
                let header = dest.header();
                match (bytes, shape_of(src_ty)) {
                    (Some(b), Some(s))
                        if s.header() == header && s.elem_size() == dest.elem_size() =>
                    {
                        self.code.local_get(d);
                        self.code.i32_const(header as i32);
                        self.code.i32_add();
                        self.code.local_get(src);
                        self.code.i32_const(header as i32);
                        self.code.i32_add();
                        self.code.i32_const((b - u64::from(header)) as i32);
                        self.code.memory_copy();
                    }
                    _ => return Err(unsupported(span, "storing an array of a different shape")),
                }
            }
            Shape::Record(_) => unreachable!("copied above"),
        }
        Ok(())
    }

    /// Write the text or character array whose object is on the stack to
    /// standard output or error.
    pub(super) fn write_object(&mut self, error: bool) {
        let p = self.temp(Val::I32, 40);
        self.code.local_tee(p);
        self.code.i32_const(8);
        self.code.i32_add();
        self.code.local_get(p);
        self.code.i32_load(0);
        let f = if error { self.g.rt.err } else { self.g.rt.out };
        self.code.call(f);
    }

    /// `EachStart(slot, copy)` of an array: the items are the array
    /// itself, or a copy taken now when the body may change it.
    pub(super) fn each_start(&mut self, slot: u32, copy: bool, at: u32) -> G<()> {
        let span = self.span(at);
        let o = self.operand(at, 0);
        let shape = self.shape_at(o)?;
        if copy {
            let bytes = shape
                .bytes()
                .ok_or_else(|| unsupported(span, "for-each over this array"))?;
            let addr = self.static_object(&shape, span)?;
            let p = self.temp(Val::I32, 40);
            self.code.local_set(p);
            self.code.i32_const(addr as i32);
            self.code.local_get(p);
            self.code.i32_const(bytes as i32);
            self.code.memory_copy();
            self.code.i32_const(addr as i32);
        }
        self.store(Slot::Local(slot), at)
    }

    /// `EachTest(items, counter)`: whether the counter is below the
    /// items' count.
    pub(super) fn each_test(&mut self, items: u32, counter: u32, at: u32) -> G<()> {
        let c = self.slot_local(Slot::Local(counter), at)?;
        self.code.local_get(c);
        self.load(Slot::Local(items), at)?;
        self.code.i64_load32_u(0);
        self.code.i64_lt_s();
        Ok(())
    }

    /// `EachItem(items, counter, item)`.
    pub(super) fn each_item(&mut self, items: u32, counter: u32, item: u32, at: u32) -> G<()> {
        let shape = self.slot_shape_or(Slot::Local(items), at)?;
        let elem = shape
            .elem()
            .ok_or_else(|| unsupported(self.span(at), "for-each over a record"))?;
        let c = self.slot_local(Slot::Local(counter), at)?;
        if shape.rank() > 1 {
            return self.each_row(&shape, items, c, item, at);
        }
        self.load(Slot::Local(items), at)?;
        self.code.local_get(c);
        self.code.i32_wrap_i64();
        self.code.i32_const(shape.elem_size() as i32);
        self.code.i32_mul();
        self.code.i32_add();
        self.code.i32_const(shape.header() as i32);
        self.code.i32_add();
        self.load_elem(&elem);
        self.store(Slot::Local(item), at)
    }

    /// `EachItem` over an array of rows: a copy of row `c` (an i64
    /// local) in a buffer of the instruction's own, its lengths the
    /// array's later ones.
    fn each_row(&mut self, shape: &Shape, items: u32, c: u32, item: u32, at: u32) -> G<()> {
        let span = self.span(at);
        self.no_objects_here(at, "for-each over an array of rows")?;
        let Shape::Array(elem, dims) = shape else {
            return Err(unsupported(span, "for-each over this array"));
        };
        let row = Shape::Array(elem.clone(), dims[1..].to_vec());
        let rank = shape.rank();
        let buf = self.static_object(&row, span)?;
        let p = self.temp(Val::I32, 40);
        let n = self.temp(Val::I64, 47);
        self.load(Slot::Local(items), at)?;
        self.code.local_set(p);
        // The row's lengths, and its bytes.
        self.code.i64_const(i64::from(shape.elem_size()));
        for j in 1..rank {
            self.code.i32_const(buf as i32);
            self.code.local_get(p);
            self.code.i32_load(4 * j as u32);
            self.code.i32_store(4 * (j as u32 - 1));
            self.len_of(p, j);
            self.code.i64_mul();
        }
        self.code.local_set(n);
        self.code.i32_const((buf + row.header()) as i32);
        self.code.local_get(p);
        self.code.i32_const(shape.header() as i32);
        self.code.i32_add();
        self.code.local_get(c);
        self.code.local_get(n);
        self.code.i64_mul();
        self.code.i32_wrap_i64();
        self.code.i32_add();
        self.code.local_get(n);
        self.code.i32_wrap_i64();
        self.code.memory_copy();
        self.code.i32_const(buf as i32);
        self.store(Slot::Local(item), at)
    }

    /// `CheckParamLen(slot, depth)`: the parameter has the expected count
    /// of elements at that depth (R75), else the call stops (L1011).
    pub(super) fn check_param_len(&mut self, slot: u32, depth: u8, at: u32) -> G<()> {
        let want = self.temp(Val::I64, 24);
        let got = self.temp(Val::I64, 25);
        self.code.local_set(want);
        self.load(Slot::Local(slot), at)?;
        self.code.i64_load32_u(4 * u32::from(depth));
        self.code.local_set(got);
        self.code.local_get(want);
        self.code.local_get(got);
        self.code.i64_ne();
        self.code.if_();
        // The message names the call's line, which only the caller knows:
        // one message per call of this routine, chosen by the call.
        let callers = self.callers();
        let site = self.g.call_site;
        for call in callers {
            self.code.global_get(site);
            self.code.i32_const(call as i32);
            self.code.i32_eq();
            let d = crate::value::rt(
                "L1011",
                self.ir().spans[call as usize],
                "a parameter needs \u{1}d0\u{1} elements but the argument has \u{1}d1\u{1}",
            );
            self.stop_if(&d, &[want, got]);
        }
        self.code.unreachable();
        self.code.end();
        Ok(())
    }

    /// Every call of the routine being compiled.
    fn callers(&self) -> Vec<u32> {
        let Some(f) = self.func else {
            return Vec::new();
        };
        let ir = self.ir();
        (0..ir.code.len() as u32)
            .filter(|&k| matches!(ir.code[k as usize], Op::Call(g, ..) if g as usize == f))
            .collect()
    }
}

/// A constant's scalars in order, row after row, as little-endian words.
fn flatten(items: &[Value]) -> Option<Vec<u64>> {
    let mut out = Vec::new();
    for v in items {
        match v {
            Value::Int(n) => out.push(*n as u64),
            Value::Char(c) => out.push(u64::from(*c)),
            Value::Bool(b) => out.push(u64::from(*b)),
            Value::Bits { value, .. } => out.push(*value),
            Value::Choice { index, .. } => out.push(u64::from(*index)),
            Value::Array(rows) => out.extend(flatten(rows)?),
            _ => return None,
        }
    }
    Some(out)
}
