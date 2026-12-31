//! Views of arrays (R84): `a[first + 1 .. first + 3]`, `g[y: first + 2]`.
//!
//! A view is made as a copy. Each view instruction has its own buffer in
//! static memory, big enough for any view of what it views (all of the
//! base's elements), and the view's lengths go into the buffer's header
//! when it is made. So a view reads as any array does, and what is
//! written to the base later is not seen through it, as on the VM, whose
//! views keep the elements they were made with (LN-1103). A constant
//! that holds a view (`DeclareView`) holds the buffer's address: the
//! instruction that made it runs again only when the block does.
//!
//! A view assigned to (`ViewStore`) copies the value's rows into the
//! base, after the VM's checks of the value's lengths.
//!
//! The brackets are checked as the VM checks them (`view_cuts`): an index
//! inside its dimension, a range that starts inside it (or just past its
//! end, empty) and doesn't run past its end.

use super::arrays::{header_bytes, Shape};
use super::encode::Val;
use super::gen::{unsupported, FnGen, G};
use super::records::{Base, Kind};
use crate::ir::{CutKind, Op, Slot};

/// Where a view's array comes from.
#[derive(Clone, Copy)]
pub enum From {
    /// A slot's array (`ViewAt`).
    Slot(Slot),
    /// The array under the brackets (`ViewTop`).
    Top,
    /// The array at a path (`views[id]`) from a slot (`ViewPath`).
    Path(Slot, u32),
    /// The array at a path from the value under its indices
    /// (`ViewPathTop`).
    PathTop(u32),
}

/// One bracket, its numbers in i64 locals.
#[derive(Clone, Copy)]
enum Cut {
    Index(u32),
    Range(u32, Option<u32>),
}

/// What a view takes of one dimension of its base: from `start`, `count`
/// positions (i64 locals); `kept` if it is a dimension of the view (a
/// range, or a dimension no bracket names). `len` is the base's length.
#[derive(Clone, Copy)]
struct Window {
    start: u32,
    count: u32,
    len: u32,
    kept: bool,
}

/// Text as the views read it: its characters in use, as an array of
/// characters (the count in use where an array has its length, the
/// characters where an array has its elements).
fn chars(cap: Option<u32>) -> Shape {
    Shape::Array(crate::types::Type::Character, vec![cap.map(u64::from)])
}

/// The most elements each array or text parameter of unknown length can
/// be given: the most any call passes it, where every call's argument
/// has a length known when compiling, or is itself such a parameter
/// (followed to a fixed point). A view of the parameter is copied into a
/// buffer of that many elements. Compared: native code reads such a view
/// in place, and Rust and Zig slices are a pointer and a length; here
/// every object is laid out when compiling (R5), so the bound is worked
/// out from the whole program, as Ada's static elaboration does.
pub fn param_rooms(ir: &crate::ir::Program) -> std::collections::HashMap<(usize, u32), u64> {
    use std::collections::{HashMap, HashSet};
    let mut room: HashMap<(usize, u32), u64> = HashMap::new();
    let mut unbounded: HashSet<(usize, u32)> = HashSet::new();
    let ranges: Vec<(Option<usize>, u32, u32)> =
        std::iter::once((None, ir.init_entry, ir.init_end))
            .chain(
                ir.funcs
                    .iter()
                    .enumerate()
                    .map(|(k, f)| (Some(k), f.entry, f.end)),
            )
            .collect();
    let operands: Vec<Vec<Vec<u32>>> = ranges
        .iter()
        .map(|&(_, start, end)| ir.operands(start, end))
        .collect();
    let elements = |t: &crate::types::Type| -> Option<Option<u64>> {
        let shape = super::arrays::shape_of(super::gen::plain(t))?;
        match shape {
            Shape::Record(_) => None,
            s => Some(s.fixed().map(|d| d.iter().product())),
        }
    };
    for _ in 0..16 {
        let mut changed = false;
        for (r, &(caller, start, _)) in ranges.iter().enumerate() {
            for (i, ops) in operands[r].iter().enumerate() {
                let at = start + i as u32;
                let crate::ir::Op::Call(g, _, _) = ir.code[at as usize] else {
                    continue;
                };
                let g = g as usize;
                for (k, &o) in ops.iter().enumerate() {
                    let key = (g, k as u32);
                    let Some(None) = ir.funcs[g].locals.get(k).and_then(|l| elements(&l.ty)) else {
                        continue;
                    };
                    // A view of a variable or parameter has at most its
                    // elements.
                    let given = match elements(ir.ty(o)) {
                        Some(Some(n)) => Some(n),
                        _ => match (caller, &ir.code[o as usize]) {
                            (
                                Some(c),
                                crate::ir::Op::Load(crate::ir::Slot::Local(n))
                                | crate::ir::Op::ViewAt(crate::ir::Slot::Local(n), _),
                            ) => {
                                let n = *n;
                                match ir.funcs[c]
                                    .locals
                                    .get(n as usize)
                                    .and_then(|l| elements(&l.ty))
                                {
                                    Some(Some(e)) => Some(e),
                                    _ if (n as usize) < usize::from(ir.funcs[c].params)
                                        && !unbounded.contains(&(c, n)) =>
                                    {
                                        room.get(&(c, n)).copied().or(Some(0))
                                    }
                                    _ => None,
                                }
                            }
                            (
                                _,
                                crate::ir::Op::Load(crate::ir::Slot::Global(n))
                                | crate::ir::Op::ViewAt(crate::ir::Slot::Global(n), _),
                            ) => ir
                                .global_names
                                .get(*n as usize)
                                .and_then(|g| elements(&g.ty))
                                .flatten(),
                            (_, crate::ir::Op::Const(_)) | (_, crate::ir::Op::CharAsText(..)) => {
                                elements(ir.ty(o)).flatten().or(Some(1))
                            }
                            _ => None,
                        },
                    };
                    match given {
                        Some(n) => {
                            let e = room.entry(key).or_insert(0);
                            if n > *e {
                                *e = n;
                                changed = true;
                            }
                        }
                        None => {
                            changed |= unbounded.insert(key);
                        }
                    }
                }
            }
        }
        if !changed {
            break;
        }
    }
    room.retain(|k, n| !unbounded.contains(k) && *n > 0);
    room
}

impl FnGen<'_, '_> {
    /// Pop the brackets of view shape `shape` (pushed in order).
    fn pop_cuts(&mut self, shape: u32) -> Vec<Cut> {
        let kinds = self.ir().shapes[shape as usize].clone();
        let mut key = 200;
        let mut cuts: Vec<Cut> = kinds
            .iter()
            .map(|k| {
                let a = self.temp(Val::I64, key);
                key += 1;
                match k {
                    CutKind::Index => Cut::Index(a),
                    CutKind::All => Cut::Range(a, None),
                    CutKind::Count => {
                        let n = self.temp(Val::I64, key);
                        key += 1;
                        Cut::Range(a, Some(n))
                    }
                }
            })
            .collect();
        for cut in cuts.iter_mut().rev() {
            match *cut {
                Cut::Index(a) | Cut::Range(a, None) => self.code.local_set(a),
                Cut::Range(a, Some(n)) => {
                    self.code.local_set(n);
                    self.code.local_set(a);
                }
            }
        }
        cuts
    }

    /// The base's address (in an i32 local) and shape, the path's indices
    /// (and any value under them) taken from the stack.
    fn view_base(&mut self, from: From, at: u32) -> G<(u32, Shape)> {
        let span = self.span(at);
        let (p, shape) = match from {
            From::Slot(slot) => {
                let shape = self.slot_shape_or(slot, at)?;
                self.load(slot, at)?;
                let p = self.temp(Val::I32, 240);
                self.code.local_set(p);
                (p, shape)
            }
            From::Top => {
                let shape = self.shape_at(self.operand(at, 0))?;
                let p = self.temp(Val::I32, 240);
                self.code.local_set(p);
                (p, shape)
            }
            From::Path(slot, id) => {
                let path = self.ir().views[id as usize].0;
                self.view_path(Base::Slot(slot), path, at)?
            }
            From::PathTop(id) => {
                let path = self.ir().views[id as usize].0;
                self.view_path(Base::Top, path, at)?
            }
        };
        match shape {
            Shape::Array(..) => Ok((p, shape)),
            Shape::Text(cap) => Ok((p, chars(cap))),
            Shape::Record(_) => Err(unsupported(span, "this view")),
        }
    }

    fn view_path(&mut self, base: Base, path: u32, at: u32) -> G<(u32, Shape)> {
        let (cur, kind) = self.follow(base, path, at, true)?;
        match kind {
            Kind::Object(Shape::Text(cap)) => Ok((cur, chars(cap))),
            Kind::Object(shape) => Ok((cur, shape)),
            // A nullable field the checker has proved present: its object.
            Kind::NullObject(shape) => {
                self.code.local_get(cur);
                self.code.i32_const(8);
                self.code.i32_add();
                self.code.local_set(cur);
                Ok((
                    cur,
                    match shape {
                        Shape::Text(cap) => chars(cap),
                        s => s,
                    },
                ))
            }
            _ => Err(unsupported(self.span(at), "this view")),
        }
    }

    /// Check the brackets against the base in local `p`, in the VM's
    /// order, and give what the view takes of each dimension.
    /// An index's message names its dimension among `named` (a view's
    /// brackets, or a row's array's dimensions); `proofs` says which
    /// indices are proved inside.
    fn windows(
        &mut self,
        p: u32,
        rank: usize,
        cuts: &[Cut],
        named: usize,
        proofs: &[bool],
        at: u32,
    ) -> Vec<Window> {
        let span = self.span(at);
        let zero = self.temp(Val::I64, 250);
        let one = self.temp(Val::I64, 251);
        self.code.i64_const(0);
        self.code.local_set(zero);
        self.code.i64_const(1);
        self.code.local_set(one);
        let mut out = Vec::with_capacity(rank);
        for k in 0..rank {
            let len = self.temp(Val::I64, 260 + k as u32);
            self.code.local_get(p);
            self.code.i64_load32_u(4 * k as u32);
            self.code.local_set(len);
            let Some(&cut) = cuts.get(k) else {
                out.push(Window {
                    start: zero,
                    count: len,
                    len,
                    kept: true,
                });
                continue;
            };
            let within = crate::value::in_dimension(crate::value::dimension(k, cuts.len()));
            let msg = |text: String| crate::value::rt("L1001", span, text + &within);
            match cut {
                Cut::Index(i) => {
                    let proved = proofs.get(k).copied().unwrap_or(false);
                    self.bounds(p, i, k, named, at, proved);
                    out.push(Window {
                        start: i,
                        count: one,
                        len,
                        kept: false,
                    });
                }
                Cut::Range(s, length) => {
                    self.code.local_get(s);
                    self.code.i64_const(0);
                    self.code.i64_lt_s();
                    self.stop_if(
                        &msg("a view starts at \u{1}p0\u{1}, before first".into()),
                        &[s],
                    );
                    self.code.local_get(s);
                    self.code.local_get(len);
                    self.code.i64_gt_s();
                    self.code.if_();
                    self.code.local_get(len);
                    self.code.i64_eqz();
                    self.stop_if(
                        &msg("a view starts at \u{1}p0\u{1}, in an empty array".into()),
                        &[s],
                    );
                    let last = self.temp(Val::I64, 252);
                    self.code.local_get(len);
                    self.code.i64_const(1);
                    self.code.i64_sub();
                    self.code.local_set(last);
                    self.stop(
                        &msg("a view starts at \u{1}p0\u{1}, past last (\u{1}p1\u{1})".into()),
                        &[s, last],
                    );
                    self.code.end();
                    let count = match length {
                        Some(n) => {
                            // Negative, or past the end.
                            let room = self.temp(Val::I64, 253);
                            self.code.local_get(len);
                            self.code.local_get(s);
                            self.code.i64_sub();
                            self.code.local_set(room);
                            self.code.local_get(n);
                            self.code.i64_const(0);
                            self.code.i64_lt_s();
                            self.code.local_get(n);
                            self.code.local_get(room);
                            self.code.i64_gt_s();
                            self.code.i32_or();
                            self.stop_if(
                                &msg(
                                    "the view from \u{1}p0\u{1}, \u{1}d1\u{1} long, goes past the end of an array of \u{1}d2\u{1}"
                                        .into(),
                                ),
                                &[s, n, len],
                            );
                            n
                        }
                        None => {
                            let c = self.temp(Val::I64, 270 + k as u32);
                            self.code.local_get(len);
                            self.code.local_get(s);
                            self.code.i64_sub();
                            self.code.local_set(c);
                            c
                        }
                    };
                    out.push(Window {
                        start: s,
                        count,
                        len,
                        kept: true,
                    });
                }
            }
        }
        out
    }

    /// Copy the view's rows between the base in local `p` and the packed
    /// array in local `q` (header `q_header` bytes): out of the base, or
    /// into it when `into`.
    fn copy_rows(
        &mut self,
        p: u32,
        base: &Shape,
        wins: &[Window],
        q: u32,
        q_header: u32,
        into: bool,
    ) {
        let size = i64::from(base.elem_size());
        let rank = wins.len();
        // Each dimension's stride in elements.
        let mut strides = vec![0u32; rank];
        for k in (0..rank).rev() {
            let s = self.temp(Val::I64, 280 + k as u32);
            if k + 1 == rank {
                self.code.i64_const(1);
            } else {
                self.code.local_get(strides[k + 1]);
                self.code.local_get(wins[k + 1].len);
                self.code.i64_mul();
            }
            self.code.local_set(s);
            strides[k] = s;
        }
        let rows = self.temp(Val::I64, 254);
        let r = self.temp(Val::I64, 255);
        let rest = self.temp(Val::I64, 256);
        let off = self.temp(Val::I64, 257);
        let run = wins[rank - 1].count;
        self.code.i64_const(1);
        for w in &wins[..rank - 1] {
            self.code.local_get(w.count);
            self.code.i64_mul();
        }
        self.code.local_set(rows);
        self.code.i64_const(0);
        self.code.local_set(r);
        self.code.block();
        self.code.loop_();
        self.code.local_get(r);
        self.code.local_get(rows);
        self.code.i64_ge_u();
        self.code.br_if(1);
        // The row's first element in the base: the last dimension's
        // start, then each outer position from the row's number.
        self.code.local_get(wins[rank - 1].start);
        self.code.local_set(off);
        self.code.local_get(r);
        self.code.local_set(rest);
        for k in (0..rank - 1).rev() {
            self.code.local_get(off);
            self.code.local_get(wins[k].start);
            self.code.local_get(rest);
            self.code.local_get(wins[k].count);
            self.code.i64_rem_u();
            self.code.i64_add();
            self.code.local_get(strides[k]);
            self.code.i64_mul();
            self.code.i64_add();
            self.code.local_set(off);
            self.code.local_get(rest);
            self.code.local_get(wins[k].count);
            self.code.i64_div_u();
            self.code.local_set(rest);
        }
        let in_base = |f: &mut Self| {
            f.code.local_get(p);
            f.code.i32_const(base.header() as i32);
            f.code.i32_add();
            f.code.local_get(off);
            f.code.i64_const(size);
            f.code.i64_mul();
            f.code.i32_wrap_i64();
            f.code.i32_add();
        };
        let in_q = |f: &mut Self| {
            f.code.local_get(q);
            f.code.i32_const(q_header as i32);
            f.code.i32_add();
            f.code.local_get(r);
            f.code.local_get(run);
            f.code.i64_mul();
            f.code.i64_const(size);
            f.code.i64_mul();
            f.code.i32_wrap_i64();
            f.code.i32_add();
        };
        if into {
            in_base(self);
            in_q(self);
        } else {
            in_q(self);
            in_base(self);
        }
        self.code.local_get(run);
        self.code.i64_const(size);
        self.code.i64_mul();
        self.code.i32_wrap_i64();
        self.code.memory_copy();
        self.code.local_get(r);
        self.code.i64_const(1);
        self.code.i64_add();
        self.code.local_set(r);
        self.code.br(0);
        self.code.end();
        self.code.end();
    }

    /// `ViewAt`, `ViewTop`, `ViewPath`, `ViewPathTop`: push a copy of the
    /// view.
    pub(super) fn view(&mut self, from: From, shape: u32, at: u32) -> G<()> {
        let span = self.span(at);
        self.no_objects_here(at, "views")?;
        let cuts = self.pop_cuts(shape);
        let (p, base) = self.view_base(from, at)?;
        let rank = base.rank();
        if cuts.len() > rank {
            return Err(unsupported(span, "this view"));
        }
        let wins = self.windows(p, rank, &cuts, cuts.len(), &[], at);
        // A parameter of unknown length: the most any call gives it.
        let room = match (from, self.func) {
            (From::Slot(Slot::Local(k)), Some(f))
                if (k as usize) < usize::from(self.ir().funcs[f].params) =>
            {
                self.g.param_room(f, k)
            }
            _ => None,
        };
        self.copy_out(p, &base, &wins, room, at)
    }

    /// `LoadIndex` of fewer indices than the array has dimensions: a copy
    /// of the row, as the VM's `index_into` gives.
    pub(super) fn load_row(&mut self, slot: Slot, n: u8, at: u32) -> G<()> {
        let span = self.span(at);
        self.no_objects_here(at, "rows of arrays")?;
        let base = self.slot_shape_or(slot, at)?;
        if !matches!(base, Shape::Array(..)) || usize::from(n) >= base.rank() || n == 0 {
            return Err(unsupported(span, "a row of an array as a value of its own"));
        }
        let cuts: Vec<Cut> = (0..n)
            .map(|k| Cut::Index(self.temp(Val::I64, 200 + u32::from(k))))
            .collect();
        for cut in cuts.iter().rev() {
            if let Cut::Index(i) = *cut {
                self.code.local_set(i);
            }
        }
        self.load(slot, at)?;
        let p = self.temp(Val::I32, 240);
        self.code.local_set(p);
        let proofs = self.index_proofs(at);
        let wins = self.windows(p, base.rank(), &cuts, base.rank(), &proofs, at);
        self.copy_out(p, &base, &wins, None, at)
    }

    /// Copy what the windows take of the base in local `p` into a buffer
    /// of the instruction's own, and push its address.
    fn copy_out(
        &mut self,
        p: u32,
        base: &Shape,
        wins: &[Window],
        room: Option<u64>,
        at: u32,
    ) -> G<()> {
        let span = self.span(at);
        let Shape::Array(elem, _) = base else {
            unreachable!("an array")
        };
        let out_rank = wins.iter().filter(|w| w.kept).count();
        if out_rank == 0 {
            return Err(unsupported(span, "a view of one element"));
        }
        // Room for every element of the base, or of the view's type.
        let cap = base
            .fixed()
            .or_else(|| self.shape_at(at).ok().and_then(|s| s.fixed()))
            .map(|d| d.iter().product::<u64>())
            .or(room)
            .ok_or_else(|| {
                unsupported(
                    span,
                    "views of arrays whose size is known only when running",
                )
            })?;
        let mut dims = vec![Some(cap)];
        dims.resize(out_rank, Some(1));
        // A view of text is text, laid out with the room it may need.
        let text = matches!(
            super::arrays::shape_of(super::gen::plain(self.ty(at))),
            Some(Shape::Text(_))
        );
        let buf = if text {
            let cap = u32::try_from(cap).map_err(|_| unsupported(span, "text this long"))?;
            self.static_object(&Shape::Text(Some(cap)), span)?
        } else {
            self.static_object(&Shape::Array(elem.clone(), dims), span)?
        };
        let q = self.temp(Val::I32, 241);
        self.code.i32_const(buf as i32);
        self.code.local_set(q);
        for (j, w) in wins.iter().filter(|w| w.kept).enumerate() {
            self.code.local_get(q);
            self.code.local_get(w.count);
            self.code.i64_store32(4 * j as u32);
            if text {
                // Its capacity is its length, as the VM's slice's is.
                self.code.local_get(q);
                self.code.local_get(w.count);
                self.code.i64_store32(4);
            }
        }
        self.copy_rows(p, base, wins, q, header_bytes(out_rank), false);
        self.code.local_get(q);
        Ok(())
    }

    /// `ViewStore`: write the value into the view of the array at the path
    /// from the slot, its lengths checked as the VM checks them
    /// (`view_write`).
    pub(super) fn view_store(&mut self, slot: Slot, path: u32, shape: u32, at: u32) -> G<()> {
        let span = self.span(at);
        let value_ty = self.ty(self.operand(at, 0)).clone();
        if super::arrays::shape_of(&value_ty).is_none() {
            return Err(unsupported(span, "this view assigned to"));
        }
        let cuts = self.pop_cuts(shape);
        let (p, base) = self.view_path(Base::Slot(slot), path, at)?;
        let v = self.temp(Val::I32, 242);
        self.code.local_set(v);
        if !matches!(base, Shape::Array(..)) {
            return Err(unsupported(span, "this view assigned to"));
        }
        let rank = base.rank();
        if cuts.len() > rank {
            return Err(unsupported(span, "this view"));
        }
        let wins = self.windows(p, rank, &cuts, cuts.len(), &[], at);
        let out_rank = wins.iter().filter(|w| w.kept).count();
        if out_rank == 0 {
            return Err(unsupported(span, "a view of one element"));
        }
        // The VM checks each range's length against the value's at that
        // depth, going deeper only into rows there are; after the last
        // bracket, an index, the row it names is stored whole, its length
        // checked.
        let last_is_index = matches!(cuts.last(), Some(Cut::Index(_)));
        let go = self.temp(Val::I32, 243);
        let got = self.temp(Val::I64, 258);
        self.code.i32_const(1);
        self.code.local_set(go);
        let msg = crate::value::rt(
            "L1011",
            span,
            "cannot store \u{1}d0\u{1} items into an array of \u{1}d1\u{1}",
        )
        .with_help("an array is stored whole, from an array of its length");
        for (j, (k, w)) in wins.iter().enumerate().filter(|(_, w)| w.kept).enumerate() {
            let checked = k < cuts.len() || (k == cuts.len() && last_is_index);
            if !checked {
                continue;
            }
            self.code.local_get(go);
            self.code.if_();
            self.code.local_get(v);
            self.code.i64_load32_u(4 * j as u32);
            self.code.local_set(got);
            self.code.local_get(got);
            self.code.local_get(w.count);
            self.code.i64_ne();
            self.stop_if(&msg, &[got, w.count]);
            self.code.end();
            self.code.local_get(go);
            self.code.local_get(w.count);
            self.code.i64_const(0);
            self.code.i64_ne();
            self.code.i32_and();
            self.code.local_set(go);
        }
        let v_header = super::arrays::shape_of(&value_ty)
            .map(|s| s.header())
            .unwrap_or(header_bytes(out_rank));
        if v_header != header_bytes(out_rank) {
            return Err(unsupported(span, "this view assigned to"));
        }
        self.copy_rows(p, &base, &wins, v, v_header, true);
        Ok(())
    }

    /// `DeclareView`: the constant holds the view's buffer.
    pub(super) fn declare_view(&mut self, slot: Slot, copy: Option<u64>, at: u32) -> G<()> {
        if let Slot::Global(_) = slot {
            return self.store_object(slot, None, at);
        }
        // A view made here is already a copy of its own; anything else
        // (`[same as xs]` of a parameter, LN-058) is copied now when the
        // block may write what it holds.
        let o = self.operand(at, 0);
        let fresh = matches!(
            self.ir().code[o as usize],
            Op::ViewAt(..) | Op::ViewTop(..) | Op::ViewPath(..) | Op::ViewPathTop(..)
        );
        if let (Some(n), false) = (copy, fresh) {
            self.copy_held(n, at)?;
        }
        self.store(slot, at)
    }

    /// Copy the array or text whose address is on the stack, whatever its
    /// lengths, into a buffer of the instruction's own with room for `n`
    /// elements, and push the buffer's address.
    fn copy_held(&mut self, n: u64, at: u32) -> G<()> {
        let span = self.span(at);
        self.no_objects_here(at, "a copy of an array")?;
        let shape = self.shape_at(self.operand(at, 0))?;
        let room = match &shape {
            Shape::Text(_) => Shape::Text(Some(
                u32::try_from(n).map_err(|_| unsupported(span, "text this long"))?,
            )),
            Shape::Array(elem, dims) => {
                let mut d = vec![Some(n)];
                d.resize(dims.len(), Some(1));
                Shape::Array(elem.clone(), d)
            }
            Shape::Record(_) => return Err(unsupported(span, "this copy")),
        };
        let buf = self.static_object(&room, span)?;
        let p = self.temp(Val::I32, 243);
        let bytes = self.temp(Val::I32, 244);
        self.code.local_set(p);
        // The bytes in use: the characters, or every element.
        match &shape {
            Shape::Text(_) => {
                self.code.local_get(p);
                self.code.i32_load(0);
            }
            _ => {
                self.code.i32_const(shape.elem_size() as i32);
                for j in 0..shape.rank() {
                    self.code.local_get(p);
                    self.code.i32_load(4 * j as u32);
                    self.code.i32_mul();
                }
            }
        }
        self.code.i32_const(shape.header() as i32);
        self.code.i32_add();
        self.code.local_set(bytes);
        // The headers (lengths, or used and capacity) come with them.
        self.code.i32_const(buf as i32);
        self.code.local_get(p);
        self.code.local_get(bytes);
        self.code.memory_copy();
        self.code.i32_const(buf as i32);
        Ok(())
    }
}
