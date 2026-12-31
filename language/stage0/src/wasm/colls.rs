//! Queues, sets and maps (R92) in static memory (LN-2041).
//!
//! A collection is an object as a record is, laid out when compiling
//! from its type, whose capacity is known then:
//!
//! - bytes 0..4 the count, 4..8 the capacity, 8..12 where a queue's
//!   oldest item is (its ring's start);
//! - from byte 16, `capacity` items (a map's keys), each in the bytes a
//!   record field of its type takes, rounded to its alignment;
//! - a map's values after them, from the next multiple of 8.
//!
//! A queue is a ring, as the VM keeps it (`collections::Collection`). A
//! set's items and a map's keys are kept in sorted order from the start
//! (R88), found by binary search, as the VM does; an item added or taken
//! moves the items after it, where the VM's ring moves the nearer side.
//! The order and the results are the same. Each collection type is held
//! as a record type of its own with no fields (`records::register`), so
//! a variable, a parameter, a copy and a result need nothing new.
//! Compared: Rust's `VecDeque` and `BTreeSet` and Go's maps allocate as
//! they grow; Zig's `BoundedArray` and Ada's bounded containers keep a
//! fixed capacity in place, as here (R5).

use std::cell::RefCell;
use std::collections::HashMap;
use std::rc::Rc;

use super::arrays::{elem_size, Shape};
use super::encode::{Code, Val};
use super::gen::{describe, unsupported, val_of, FnGen, G};
use super::records::{self, Kind};
use crate::builtins::Method;
use crate::ir::Slot;
use crate::names::CollKind;
use crate::types::{Coll, Dim, Type};

/// Where the items start.
const HEADER: u32 = 16;

/// How one collection type is laid out.
#[derive(Debug)]
pub struct Layout {
    pub name: Rc<str>,
    pub kind: CollKind,
    pub cap: u32,
    pub item: Kind,
    pub istride: u32,
    pub value: Option<(Kind, Type)>,
    pub vstride: u32,
    pub values_at: u32,
    pub size: u32,
}

thread_local! {
    static LAYOUTS: RefCell<HashMap<String, Option<Rc<Layout>>>> = RefCell::new(HashMap::new());
}

/// How an item, a key or a value of type `t` is held: as a record field
/// of the type is.
fn kind_of(t: &Type) -> Option<Kind> {
    match t {
        Type::Text(Dim::Fixed(n)) => Some(Kind::Object(Shape::Text(Some(u32::try_from(*n).ok()?)))),
        Type::Record(r) => {
            records::layout(r)?;
            Some(Kind::Object(Shape::Record(r.clone())))
        }
        t if val_of(t).is_some() && elem_size(t).is_some() && !matches!(t, Type::Wide(_)) => {
            Some(Kind::Scalar(t.clone()))
        }
        _ => None,
    }
}

fn round(n: u32, a: u32) -> u32 {
    n.div_ceil(a) * a
}

/// The layout of collection type `c`, if it can be laid out: a capacity
/// known when compiling, items of a kind held in place, and (a set) the
/// default order.
pub fn layout(c: &Coll) -> Option<Rc<Layout>> {
    let name = format!("#collection {c:?}");
    if let Some(l) = LAYOUTS.with(|l| l.borrow().get(&name).cloned()) {
        return l;
    }
    let made = (|| {
        if c.order.is_some() {
            return None;
        }
        // A parameter's capacity is known only when running: 0 here, and
        // read from the header (byte 4) where it is needed.
        let cap = match c.capacity {
            Some(n) => u32::try_from(n).ok().filter(|&n| n > 0)?,
            None => 0,
        };
        let item = kind_of(&c.item)?;
        let istride = round(item.size(), item.align());
        let value = match &c.value {
            Some(v) => Some((kind_of(v)?, v.clone())),
            None => None,
        };
        let vstride = value
            .as_ref()
            .map_or(0, |(k, _)| round(k.size(), k.align()));
        let values_at = round(HEADER.checked_add(cap.checked_mul(istride)?)?, 8);
        let size = round(values_at.checked_add(cap.checked_mul(vstride)?)?, 8);
        if size >= 0x4000_0000 {
            return None;
        }
        records::register(&name, size);
        Some(Rc::new(Layout {
            name: Rc::from(name.as_str()),
            kind: c.kind,
            cap,
            item,
            istride,
            value,
            vstride,
            values_at,
            size,
        }))
    })();
    LAYOUTS.with(|l| l.borrow_mut().insert(name, made.clone()));
    made
}

/// The layout of a collection held as the record type `name`.
pub fn by_name(name: &str) -> Option<Rc<Layout>> {
    LAYOUTS.with(|l| l.borrow().get(name).cloned().flatten())
}

/// Forget the layouts (a new program).
pub fn clear() {
    LAYOUTS.with(|l| l.borrow_mut().clear());
}

/// Emit code that compares the values of `kind` at `a + off` and
/// `b + off` (i32 locals), and when they differ, sets local `r` to -1
/// or 1 and branches out `depth` labels (to the end of the comparison).
/// Locals `x`, `y` (i64) and `i`, `la`, `lb` (i32) are scratch.
struct Cmp {
    a: u32,
    b: u32,
    r: u32,
    x: u32,
    y: u32,
    i: u32,
    la: u32,
    lb: u32,
}

impl Cmp {
    /// `x < y` gives -1, `x > y` 1 (i64 locals, signed or not).
    fn differ(&self, c: &mut Code, depth: u32, signed: bool) {
        c.local_get(self.x);
        c.local_get(self.y);
        if signed {
            c.i64_lt_s();
        } else {
            c.i64_lt_u();
        }
        c.if_();
        c.i32_const(-1);
        c.local_set(self.r);
        c.br(depth + 1);
        c.end();
        c.local_get(self.x);
        c.local_get(self.y);
        if signed {
            c.i64_gt_s();
        } else {
            c.i64_gt_u();
        }
        c.if_();
        c.i32_const(1);
        c.local_set(self.r);
        c.br(depth + 1);
        c.end();
    }

    fn load(&self, c: &mut Code, base: u32, t: &Type, off: u32) -> Result<bool, String> {
        c.local_get(base);
        Ok(match t {
            Type::Whole => {
                c.i64_load(off);
                true
            }
            Type::Bits(64) | Type::Bits(0) => {
                c.i64_load(off);
                false
            }
            Type::Choice(_) | Type::Bits(32) => {
                c.i64_load32_u(off);
                false
            }
            Type::Bits(16) => {
                c.i32_load16_u(off);
                c.i64_extend_i32_u();
                false
            }
            Type::Character | Type::Flag | Type::Byte | Type::Bits(8) => {
                c.i32_load8_u(off);
                c.i64_extend_i32_u();
                false
            }
            t => return Err(format!("keys holding {}", describe(t))),
        })
    }

    fn scalar(&self, c: &mut Code, t: &Type, off: u32, depth: u32) -> Result<(), String> {
        let signed = self.load(c, self.a, t, off)?;
        c.local_set(self.x);
        self.load(c, self.b, t, off)?;
        c.local_set(self.y);
        self.differ(c, depth, signed);
        Ok(())
    }

    /// Text by its characters in use, then its length (`collections::order`).
    fn text(&self, c: &mut Code, off: u32, depth: u32) {
        c.local_get(self.a);
        c.i32_load(off);
        c.local_set(self.la);
        c.local_get(self.b);
        c.i32_load(off);
        c.local_set(self.lb);
        c.i32_const(0);
        c.local_set(self.i);
        c.block();
        c.loop_();
        c.local_get(self.i);
        c.local_get(self.la);
        c.i32_ge_u();
        c.local_get(self.i);
        c.local_get(self.lb);
        c.i32_ge_u();
        c.i32_or();
        c.br_if(1);
        c.local_get(self.a);
        c.local_get(self.i);
        c.i32_add();
        c.i32_load8_u(off + 8);
        c.i64_extend_i32_u();
        c.local_set(self.x);
        c.local_get(self.b);
        c.local_get(self.i);
        c.i32_add();
        c.i32_load8_u(off + 8);
        c.i64_extend_i32_u();
        c.local_set(self.y);
        self.differ(c, depth + 2, false);
        c.local_get(self.i);
        c.i32_const(1);
        c.i32_add();
        c.local_set(self.i);
        c.br(0);
        c.end();
        c.end();
        c.local_get(self.la);
        c.i64_extend_i32_u();
        c.local_set(self.x);
        c.local_get(self.lb);
        c.i64_extend_i32_u();
        c.local_set(self.y);
        self.differ(c, depth, false);
    }

    fn kind(&self, c: &mut Code, kind: &Kind, off: u32, depth: u32) -> Result<(), String> {
        match kind {
            Kind::Scalar(t) => self.scalar(c, t, off, depth),
            Kind::Nullable(t) => {
                // Null comes first.
                let p = elem_size(t).expect("a scalar");
                c.local_get(self.a);
                c.i32_load8_u(off + p);
                c.i64_extend_i32_u();
                c.local_set(self.x);
                c.local_get(self.b);
                c.i32_load8_u(off + p);
                c.i64_extend_i32_u();
                c.local_set(self.y);
                self.differ(c, depth, false);
                c.local_get(self.a);
                c.i32_load8_u(off + p);
                c.if_();
                self.scalar(c, t, off, depth + 1)?;
                c.end();
                Ok(())
            }
            Kind::Object(Shape::Text(_)) => {
                self.text(c, off, depth);
                Ok(())
            }
            Kind::Object(Shape::Record(r)) => {
                let l = records::layout(r).ok_or_else(|| format!("keys of type `{r}`"))?;
                if l.fields.is_empty() {
                    return Err("these keys".into());
                }
                for f in &l.fields {
                    self.kind(c, &f.kind, off + f.offset, depth)?;
                }
                Ok(())
            }
            Kind::Object(Shape::Array(e, dims)) if dims.len() == 1 => {
                let n = dims[0].ok_or("keys holding arrays of unknown length")?;
                let size = elem_size(e).expect("an element");
                if !matches!(Kind::of_elem(e), Kind::Scalar(_)) {
                    return Err("keys holding arrays of records".into());
                }
                for k in 0..n as u32 {
                    self.scalar(c, e, off + 8 + k * size, depth)?;
                }
                Ok(())
            }
            Kind::NullObject(s) => {
                c.local_get(self.a);
                c.i32_load8_u(off);
                c.i64_extend_i32_u();
                c.local_set(self.x);
                c.local_get(self.b);
                c.i32_load8_u(off);
                c.i64_extend_i32_u();
                c.local_set(self.y);
                self.differ(c, depth, false);
                c.local_get(self.a);
                c.i32_load8_u(off);
                c.if_();
                self.kind(c, &Kind::Object(s.clone()), off + 8, depth + 1)?;
                c.end();
                Ok(())
            }
            _ => Err("these keys".into()),
        }
    }
}

impl super::gen::Gen<'_> {
    /// `search(collection, key) -> i32`: the key's position, or -1 - the
    /// position it would go to, by binary search (`Collection::search`).
    pub fn coll_search(&mut self, l: &Layout) -> Result<u32, String> {
        if let Some(&f) = self.searches.get(&*l.name) {
            return Ok(f);
        }
        use Val::{I32, I64};
        // Params 0 collection, 1 key. Locals: 2 low, 3 high, 4 middle,
        // 5 r, 6 a, 7 i, 8 la, 9 lb (i32), 10 x, 11 y (i64).
        let cmp = Cmp {
            a: 6,
            b: 1,
            r: 5,
            x: 10,
            y: 11,
            i: 7,
            la: 8,
            lb: 9,
        };
        let mut c = Code::default();
        c.local_get(0);
        c.i32_load(0);
        c.local_set(3);
        c.loop_();
        c.local_get(2);
        c.local_get(3);
        c.i32_ge_u();
        c.if_();
        c.i32_const(-1);
        c.local_get(2);
        c.i32_sub();
        c.return_();
        c.end();
        c.local_get(2);
        c.local_get(3);
        c.i32_add();
        c.i32_const(1);
        c.i32_shr_u();
        c.local_tee(4);
        c.i32_const(l.istride as i32);
        c.i32_mul();
        c.local_get(0);
        c.i32_add();
        c.i32_const(HEADER as i32);
        c.i32_add();
        c.local_set(6);
        c.i32_const(0);
        c.local_set(5);
        c.block();
        cmp.kind(&mut c, &l.item, 0, 0)?;
        c.end();
        c.local_get(5);
        c.i32_const(0);
        c.i32_lt_s();
        c.if_();
        c.local_get(4);
        c.i32_const(1);
        c.i32_add();
        c.local_set(2);
        c.br(1);
        c.end();
        c.local_get(5);
        c.i32_const(0);
        c.i32_gt_s();
        c.if_();
        c.local_get(4);
        c.local_set(3);
        c.br(1);
        c.end();
        c.local_get(4);
        c.return_();
        c.end();
        c.i32_const(0);
        c.end();
        let f = self.m.declare(&[I32, I32], &[I32], "collection_search");
        self.m.define(
            f,
            vec![I32, I32, I32, I32, I32, I32, I32, I32, I64, I64],
            c.bytes,
        );
        self.searches.insert(l.name.to_string(), f);
        Ok(f)
    }
}

impl FnGen<'_, '_> {
    fn coll_layout(&self, t: &Type, at: u32) -> G<Rc<Layout>> {
        match super::gen::plain(t) {
            Type::Collection(c) => layout(c).ok_or_else(|| {
                unsupported(
                    self.span(at),
                    if c.order.is_some() {
                        "sets with an order of their own".to_string()
                    } else if c.capacity.is_none() {
                        "collections whose capacity is known only when running".to_string()
                    } else {
                        format!("collections of {}", describe(&c.item))
                    },
                )
            }),
            t => Err(unsupported(self.span(at), describe(t))),
        }
    }

    /// Is `t` a collection?
    pub(super) fn is_coll(t: &Type) -> bool {
        matches!(super::gen::plain(t), Type::Collection(_))
    }

    /// Set aside a value of `kind` from the stack; a character where text
    /// is held becomes a text of one.
    fn coll_value(&mut self, kind: &Kind, src: &Type, key: u32, at: u32) -> G<Vec<u32>> {
        if let (Kind::Object(Shape::Text(_)), Type::Character) = (kind, super::gen::plain(src)) {
            self.no_objects_here(at, "a character where text is held")?;
            let one = self.static_object(&Shape::Text(Some(1)), self.span(at))?;
            let ch = self.temp(Val::I64, key + 1);
            self.code.local_set(ch);
            self.code.i32_const((one + 8) as i32);
            self.code.local_get(ch);
            self.code.i64_store8(0);
            self.code.i32_const(one as i32);
            self.code.i32_const(1);
            self.code.i32_store(0);
            self.code.i32_const(one as i32);
        }
        Ok(self.set_aside(kind, key))
    }

    /// The type a set-aside value is copied from (a character is a text
    /// of one by then).
    fn src_of(kind: &Kind, src: &Type) -> Type {
        match (kind, super::gen::plain(src)) {
            (Kind::Object(Shape::Text(_)), Type::Character) => Type::Text(Dim::Fixed(1)),
            (_, t) => t.clone(),
        }
    }

    /// Push the address of a key for `search`: an object's own, or a
    /// scalar written to a scratch place.
    fn key_address(&mut self, l: &Layout, key: &[u32], at: u32) -> G<()> {
        match &l.item {
            Kind::Object(Shape::Text(Some(cap))) => {
                // A key of a named text type is fitted to it first
                // (`collections::fit`): longer text stops.
                let n = self.temp(Val::I64, 371);
                self.code.local_get(key[0]);
                self.code.i64_load32_u(0);
                self.code.local_tee(n);
                self.code.i64_const(i64::from(*cap));
                self.code.i64_gt_s();
                let d = crate::value::rt(
                    "L1011",
                    self.span(at),
                    format!("text of \u{1}d0\u{1} characters doesn't fit in a text of {cap}"),
                )
                .with_help("text longer than where it is stored is never cut (LN-232)");
                self.stop_if(&d, &[n]);
                self.code.local_get(key[0]);
            }
            Kind::Object(_) => self.code.local_get(key[0]),
            Kind::Scalar(t) => {
                let scratch = self.g.key_scratch();
                self.code.i32_const(scratch as i32);
                self.code.local_get(key[0]);
                self.store_elem(t);
                self.code.i32_const(scratch as i32);
            }
            _ => return Err(unsupported(self.span(at), "these keys")),
        }
        Ok(())
    }

    /// Stop as the VM does when a collection is full (L1018).
    fn full_check(&mut self, c: u32, l: &Layout, at: u32) {
        let word = match l.kind {
            CollKind::Queue => "queue",
            CollKind::Set => "set",
            CollKind::Map => "map",
        };
        let cap = self.temp(Val::I64, 372);
        self.code.local_get(c);
        self.code.i64_load32_u(4);
        self.code.local_set(cap);
        self.code.local_get(c);
        self.code.i64_load32_u(0);
        self.code.local_get(cap);
        self.code.i64_ge_u();
        let d = crate::value::rt(
            "L1018",
            self.span(at),
            format!("the {word} is full: it holds at most \u{1}d0\u{1} items"),
        )
        .with_help(
            "the prover will rule this out at compile time; until then, declare a larger capacity",
        );
        self.stop_if(&d, &[cap]);
    }

    /// Refuse to make a collection whose capacity is known only when
    /// running.
    fn made(&self, l: &Layout, at: u32) -> G<()> {
        if l.cap == 0 {
            return Err(unsupported(
                self.span(at),
                "collections whose capacity is known only when running",
            ));
        }
        Ok(())
    }

    /// Push the address of item `k` (an i32 local) of the collection in
    /// local `c`; `values`: of its value.
    fn item_at(&mut self, c: u32, l: &Layout, k: u32, values: bool) {
        self.code.local_get(k);
        if values {
            self.code.i32_const(l.vstride as i32);
        } else {
            self.code.i32_const(l.istride as i32);
        }
        self.code.i32_mul();
        self.code.local_get(c);
        self.code.i32_add();
        if values {
            // After the items: the capacity's worth, to a multiple of 8.
            self.code.local_get(c);
            self.code.i32_load(4);
            self.code.i32_const(l.istride as i32);
            self.code.i32_mul();
            self.code.i32_const((HEADER + 7) as i32);
            self.code.i32_add();
            self.code.i32_const(-8);
            self.code.i32_and();
        } else {
            self.code.i32_const(HEADER as i32);
        }
        self.code.i32_add();
    }

    /// The slot of a queue's `k`th item (an i32 local): `(head + k) % cap`.
    fn ring(&mut self, c: u32, k: u32, out: u32) {
        self.code.local_get(c);
        self.code.i32_load(8);
        self.code.local_get(k);
        self.code.i32_add();
        self.code.local_get(c);
        self.code.i32_load(4);
        self.code.i32_rem_u();
        self.code.local_set(out);
    }

    /// Move items (and values) `from..count` one place up (`up`) or the
    /// items `from + 1..count` one place down.
    fn move_items(&mut self, c: u32, l: &Layout, from: u32, up: bool) {
        let n = self.temp(Val::I32, 330);
        let one = self.temp(Val::I32, 331);
        self.code.local_get(c);
        self.code.i32_load(0);
        self.code.local_get(from);
        self.code.i32_sub();
        if !up {
            self.code.i32_const(1);
            self.code.i32_sub();
        }
        self.code.local_set(n);
        self.code.local_get(from);
        self.code.i32_const(1);
        self.code.i32_add();
        self.code.local_set(one);
        let parts: Vec<(bool, u32)> = std::iter::once((false, l.istride))
            .chain(l.value.as_ref().map(|_| (true, l.vstride)))
            .collect();
        for (values, stride) in parts {
            if up {
                self.item_at(c, l, one, values);
                self.item_at(c, l, from, values);
            } else {
                self.item_at(c, l, from, values);
                self.item_at(c, l, one, values);
            }
            self.code.local_get(n);
            self.code.i32_const(stride as i32);
            self.code.i32_mul();
            self.code.memory_copy();
        }
    }

    /// Add the item set aside in `value` to the collection in local `c`:
    /// at a queue's end, or in its place in a set (once).
    fn coll_add(&mut self, c: u32, l: &Layout, value: &[u32], src: &Type, at: u32) -> G<()> {
        let span = self.span(at);
        let k = self.temp(Val::I32, 332);
        let cur = self.temp(Val::I32, 333);
        match l.kind {
            CollKind::Queue => {
                self.full_check(c, l, at);
                let count = self.temp(Val::I32, 334);
                self.code.local_get(c);
                self.code.i32_load(0);
                self.code.local_set(count);
                self.ring(c, count, k);
                self.item_at(c, l, k, false);
                self.code.local_set(cur);
                self.put(cur, &l.item, value, src, at)?;
            }
            CollKind::Set => {
                let f = self.g.coll_search(l).map_err(|w| unsupported(span, w))?;
                self.code.local_get(c);
                self.key_address(l, value, at)?;
                self.code.call(f);
                self.code.local_tee(k);
                self.code.i32_const(0);
                self.code.i32_lt_s();
                self.code.if_();
                self.full_check(c, l, at);
                self.code.i32_const(-1);
                self.code.local_get(k);
                self.code.i32_sub();
                self.code.local_set(k);
                self.move_items(c, l, k, true);
                self.item_at(c, l, k, false);
                self.code.local_set(cur);
                self.put(cur, &l.item, value, src, at)?;
                self.code.local_get(c);
                self.code.local_get(c);
                self.code.i32_load(0);
                self.code.i32_const(1);
                self.code.i32_add();
                self.code.i32_store(0);
                self.code.end();
                return Ok(());
            }
            CollKind::Map => return Err(unsupported(span, "`add` on a map")),
        }
        self.code.local_get(c);
        self.code.local_get(c);
        self.code.i32_load(0);
        self.code.i32_const(1);
        self.code.i32_add();
        self.code.i32_store(0);
        Ok(())
    }

    /// `MakeCollection(spec, n)`: a new collection of the instruction's
    /// own, holding the `n` items on the stack (above its capacity).
    pub(super) fn make_collection(&mut self, n: u32, at: u32) -> G<()> {
        let span = self.span(at);
        let l = self.coll_layout(&self.ty(at).clone(), at)?;
        self.made(&l, at)?;
        self.no_objects_here(at, "collections")?;
        let mut items = Vec::new();
        for k in (0..n).rev() {
            let src = self.ty(self.operand(at, 1 + k as usize)).clone();
            let v = self.coll_value(&l.item, &src, 400 + 4 * k, at)?;
            items.push((v, Self::src_of(&l.item, &src)));
        }
        items.reverse();
        self.code.drop();
        let buf = self.static_object(&Shape::Record(l.name.clone()), span)?;
        let c = self.temp(Val::I32, 335);
        self.code.i32_const(buf as i32);
        self.code.local_tee(c);
        self.code.i32_const(0);
        self.code.i32_store(0);
        self.code.local_get(c);
        self.code.i32_const(0);
        self.code.i32_store(8);
        for (v, src) in items {
            self.coll_add(c, &l, &v, &src, at)?;
        }
        self.code.i32_const(buf as i32);
        Ok(())
    }

    /// `CopyCollection(spec)`: a new collection of the result's capacity
    /// holding the items of the one on the stack (`Collection::assign`).
    pub(super) fn copy_collection(&mut self, at: u32) -> G<()> {
        let span = self.span(at);
        let l = self.coll_layout(&self.ty(at).clone(), at)?;
        let from = self.coll_layout(&self.ty(self.operand(at, 1)).clone(), at)?;
        if from.kind != l.kind
            || from.item != l.item
            || from.istride != l.istride
            || from.vstride != l.vstride
        {
            return Err(unsupported(span, "copying a collection of another kind"));
        }
        self.made(&l, at)?;
        self.no_objects_here(at, "collections")?;
        let src = self.temp(Val::I32, 336);
        self.code.local_set(src);
        self.code.drop();
        let buf = self.static_object(&Shape::Record(l.name.clone()), span)?;
        let c = self.temp(Val::I32, 335);
        self.code.i32_const(buf as i32);
        self.code.local_set(c);
        self.copy_items(c, &l, src, &from, at);
        self.code.i32_const(buf as i32);
        Ok(())
    }

    /// Copy the items (and values) of the collection in local `src`, laid
    /// out as `from`, into the one in local `c`, laid out as `l`, which
    /// keeps its capacity; one holding more than `l` can stops, as the
    /// VM's `Collection::assign` does.
    fn copy_items(&mut self, c: u32, l: &Layout, src: u32, from: &Layout, at: u32) {
        self.full_check_of(src, l, at);
        // The items in order, from the start.
        let k = self.temp(Val::I32, 337);
        let r = self.temp(Val::I32, 338);
        self.code.i32_const(0);
        self.code.local_set(k);
        self.code.block();
        self.code.loop_();
        self.code.local_get(k);
        self.code.local_get(src);
        self.code.i32_load(0);
        self.code.i32_ge_u();
        self.code.br_if(1);
        if l.kind == CollKind::Queue {
            self.ring(src, k, r);
        } else {
            self.code.local_get(k);
            self.code.local_set(r);
        }
        let parts: Vec<(bool, u32)> = std::iter::once((false, l.istride))
            .chain(l.value.as_ref().map(|_| (true, l.vstride)))
            .collect();
        for (values, stride) in parts {
            self.item_at(c, l, k, values);
            self.item_at(src, from, r, values);
            self.code.i32_const(stride as i32);
            self.code.memory_copy();
        }
        self.code.local_get(k);
        self.code.i32_const(1);
        self.code.i32_add();
        self.code.local_set(k);
        self.code.br(0);
        self.code.end();
        self.code.end();
        self.code.local_get(c);
        self.code.local_get(src);
        self.code.i32_load(0);
        self.code.i32_store(0);
        self.code.local_get(c);
        self.code.i32_const(0);
        self.code.i32_store(8);
    }

    /// `copy_object` into a collection: the items, whatever the two
    /// capacities (the target keeps its own).
    pub(super) fn copy_collection_object(
        &mut self,
        d: u32,
        dest: &str,
        src: u32,
        src_ty: &Type,
        at: u32,
    ) -> G<()> {
        let span = self.span(at);
        let (Some(l), Type::Collection(c)) = (by_name(dest), super::gen::plain(src_ty)) else {
            return Err(unsupported(span, describe(src_ty)));
        };
        let from = layout(c).ok_or_else(|| unsupported(span, describe(src_ty)))?;
        if from.kind != l.kind
            || from.item != l.item
            || from.istride != l.istride
            || from.vstride != l.vstride
        {
            return Err(unsupported(span, "copying a collection of another kind"));
        }
        self.made(&l, at)?;
        // `q := q;` leaves it as it is.
        self.code.local_get(d);
        self.code.local_get(src);
        self.code.i32_ne();
        self.code.if_();
        self.copy_items(d, &l, src, &from, at);
        self.code.end();
        Ok(())
    }

    /// Stop if the collection in `src` holds more than `l` can.
    fn full_check_of(&mut self, src: u32, l: &Layout, at: u32) {
        let word = match l.kind {
            CollKind::Queue => "queue",
            CollKind::Set => "set",
            CollKind::Map => "map",
        };
        self.code.local_get(src);
        self.code.i32_load(0);
        self.code.i32_const(l.cap as i32);
        self.code.i32_gt_u();
        let d = crate::value::rt(
            "L1018",
            self.span(at),
            format!("the {word} is full: it holds at most {} items", l.cap),
        )
        .with_help(
            "the prover will rule this out at compile time; until then, declare a larger capacity",
        );
        self.stop_if(&d, &[]);
    }

    /// `MethodInPlace(slot, m, argc)`: `q := q.add(x);`,
    /// `q := q.without_first();`, `q := q.without_last();`.
    pub(super) fn coll_in_place(&mut self, slot: Slot, m: Method, at: u32) -> G<()> {
        let span = self.span(at);
        let l = self.coll_layout(&self.slot_type(slot).clone(), at)?;
        let c = self.temp(Val::I32, 339);
        match m {
            Method::Add => {
                let src = self.ty(self.operand(at, 0)).clone();
                let v = self.coll_value(&l.item, &src, 340, at)?;
                self.load(slot, at)?;
                self.code.local_set(c);
                self.coll_add(c, &l, &v, &Self::src_of(&l.item, &src), at)
            }
            Method::WithoutFirst | Method::WithoutLast => {
                self.load(slot, at)?;
                self.code.local_set(c);
                self.code.local_get(c);
                self.code.i32_load(0);
                self.code.if_();
                if m == Method::WithoutFirst {
                    if l.kind == CollKind::Queue {
                        let one = self.temp(Val::I32, 341);
                        self.code.i32_const(1);
                        self.code.local_set(one);
                        let h = self.temp(Val::I32, 342);
                        self.ring(c, one, h);
                        self.code.local_get(c);
                        self.code.local_get(h);
                        self.code.i32_store(8);
                    } else {
                        let zero = self.temp(Val::I32, 341);
                        self.code.i32_const(0);
                        self.code.local_set(zero);
                        self.move_items(c, &l, zero, false);
                    }
                }
                self.code.local_get(c);
                self.code.local_get(c);
                self.code.i32_load(0);
                self.code.i32_const(1);
                self.code.i32_sub();
                self.code.i32_store(0);
                self.code.end();
                Ok(())
            }
            _ => Err(unsupported(span, format!("the method `{}`", m.name()))),
        }
    }

    /// Push the item (a map: the value) at position `k` (an i32 local)
    /// in the collection in local `c`: a scalar, or an object's address.
    fn push_at(&mut self, c: u32, l: &Layout, k: u32, value: bool) {
        self.item_at(c, l, k, value);
        let kind = if value {
            &l.value.as_ref().expect("a map").0
        } else {
            &l.item
        };
        if let Kind::Scalar(t) = kind {
            let t = t.clone();
            self.load_elem(&t);
        }
    }

    /// A zero of the value of `kind`, for a null.
    fn zero(&mut self, kind: &Kind) {
        match kind {
            Kind::Scalar(t) => match val_of(t).expect("a scalar") {
                Val::I32 => self.code.i32_const(0),
                Val::I64 => self.code.i64_const(0),
                Val::F64 => self.code.f64_const(0.0),
                Val::F32 => self.code.f32_const(0.0),
            },
            _ => self.code.i32_const(0),
        }
    }

    /// `MethodAt(slot, m, argc)` / `MethodTop(m, argc)` on a collection:
    /// `first`, `last`, `index_of`, `contains`.
    pub(super) fn coll_method(&mut self, slot: Option<Slot>, m: Method, at: u32) -> G<()> {
        let span = self.span(at);
        let receiver = match slot {
            Some(s) => self.slot_type(s).clone(),
            None => self.ty(self.operand(at, 0)).clone(),
        };
        let l = self.coll_layout(&receiver, at)?;
        let c = self.temp(Val::I32, 343);
        let k = self.temp(Val::I32, 344);
        match m {
            Method::First | Method::Last => {
                if let Some(s) = slot {
                    self.load(s, at)?;
                }
                self.code.local_set(c);
                let map = l.value.is_some();
                let kind = if map {
                    l.value.as_ref().expect("a map").0.clone()
                } else {
                    l.item.clone()
                };
                let v = self.set_aside_kind_slot(&kind, 345);
                let p = self.temp(Val::I32, 347);
                self.code.local_get(c);
                self.code.i32_load(0);
                self.code.local_tee(p);
                self.code.if_();
                // Its position: a queue's oldest or newest, a set's or
                // map's smallest or largest.
                match (l.kind, m == Method::Last) {
                    (CollKind::Queue, false) => {
                        self.code.local_get(c);
                        self.code.i32_load(8);
                        self.code.local_set(k);
                    }
                    (CollKind::Queue, true) => {
                        let last = self.temp(Val::I32, 348);
                        self.code.local_get(p);
                        self.code.i32_const(1);
                        self.code.i32_sub();
                        self.code.local_set(last);
                        self.ring(c, last, k);
                    }
                    (_, false) => {
                        self.code.i32_const(0);
                        self.code.local_set(k);
                    }
                    (_, true) => {
                        self.code.local_get(p);
                        self.code.i32_const(1);
                        self.code.i32_sub();
                        self.code.local_set(k);
                    }
                }
                self.push_at(c, &l, k, map);
                self.code.local_set(v);
                self.code.i32_const(1);
                self.code.local_set(p);
                self.code.else_();
                self.zero(&kind);
                self.code.local_set(v);
                self.code.end();
                self.code.local_get(v);
                self.code.local_get(p);
                Ok(())
            }
            Method::IndexOf | Method::Contains => {
                if l.kind == CollKind::Queue {
                    return Err(unsupported(span, format!("`{}` on a queue", m.name())));
                }
                let k_at = usize::from(slot.is_none());
                let src = self.ty(self.operand(at, k_at)).clone();
                let key = self.coll_value(&l.item, &src, 349, at)?;
                if let Some(s) = slot {
                    self.load(s, at)?;
                }
                self.code.local_set(c);
                let f = self.g.coll_search(&l).map_err(|w| unsupported(span, w))?;
                self.code.local_get(c);
                self.key_address(&l, &key, at)?;
                self.code.call(f);
                self.code.local_tee(k);
                if m == Method::Contains {
                    self.code.i32_const(0);
                    self.code.i32_ge_s();
                    return Ok(());
                }
                // The position and whether there is one.
                self.code.i64_extend_i32_s();
                self.code.i64_const(0);
                self.code.local_get(k);
                self.code.i32_const(0);
                self.code.i32_ge_s();
                self.code.select();
                self.code.local_get(k);
                self.code.i32_const(0);
                self.code.i32_ge_s();
                Ok(())
            }
            _ => Err(unsupported(span, format!("the method `{}`", m.name()))),
        }
    }

    /// A local for a value of `kind`.
    fn set_aside_kind_slot(&mut self, kind: &Kind, key: u32) -> u32 {
        match kind {
            Kind::Scalar(t) => self.temp(val_of(t).expect("a scalar"), key),
            _ => self.temp(Val::I32, key),
        }
    }

    /// `MapLoad(slot)`: the value for the key on the stack, or null.
    pub(super) fn map_load(&mut self, slot: Slot, at: u32) -> G<()> {
        let span = self.span(at);
        let l = self.coll_layout(&self.slot_type(slot).clone(), at)?;
        let Some((vkind, _)) = l.value.clone() else {
            return Err(unsupported(span, "this map"));
        };
        let src = self.ty(self.operand(at, 0)).clone();
        let key = self.coll_value(&l.item, &src, 350, at)?;
        let c = self.temp(Val::I32, 352);
        let k = self.temp(Val::I32, 353);
        self.load(slot, at)?;
        self.code.local_set(c);
        let f = self.g.coll_search(&l).map_err(|w| unsupported(span, w))?;
        self.code.local_get(c);
        self.key_address(&l, &key, at)?;
        self.code.call(f);
        self.code.local_set(k);
        let v = self.set_aside_kind_slot(&vkind, 354);
        self.code.local_get(k);
        self.code.i32_const(0);
        self.code.i32_ge_s();
        self.code.if_();
        self.push_at(c, &l, k, true);
        self.code.local_set(v);
        self.code.else_();
        self.zero(&vkind);
        self.code.local_set(v);
        self.code.end();
        self.code.local_get(v);
        self.code.local_get(k);
        self.code.i32_const(0);
        self.code.i32_ge_s();
        Ok(())
    }

    /// `MapStore(slot)`: `m[key] := value;`, the key updated or added.
    pub(super) fn map_store(&mut self, slot: Slot, at: u32) -> G<()> {
        let span = self.span(at);
        let l = self.coll_layout(&self.slot_type(slot).clone(), at)?;
        let Some((vkind, _)) = l.value.clone() else {
            return Err(unsupported(span, "this map"));
        };
        let ksrc = self.ty(self.operand(at, 1)).clone();
        let vsrc = self.ty(self.operand(at, 0)).clone();
        let key = self.coll_value(&l.item, &ksrc, 356, at)?;
        let value = self.coll_value(&vkind, &vsrc, 360, at)?;
        let (ksrc, vsrc) = (Self::src_of(&l.item, &ksrc), Self::src_of(&vkind, &vsrc));
        let c = self.temp(Val::I32, 364);
        let k = self.temp(Val::I32, 365);
        let cur = self.temp(Val::I32, 366);
        self.load(slot, at)?;
        self.code.local_set(c);
        let f = self.g.coll_search(&l).map_err(|w| unsupported(span, w))?;
        self.code.local_get(c);
        self.key_address(&l, &key, at)?;
        self.code.call(f);
        self.code.local_tee(k);
        self.code.i32_const(0);
        self.code.i32_lt_s();
        self.code.if_();
        // A new key: in its place.
        self.full_check(c, &l, at);
        self.code.i32_const(-1);
        self.code.local_get(k);
        self.code.i32_sub();
        self.code.local_set(k);
        self.move_items(c, &l, k, true);
        self.item_at(c, &l, k, false);
        self.code.local_set(cur);
        self.put(cur, &l.item, &key, &ksrc, at)?;
        self.code.local_get(c);
        self.code.local_get(c);
        self.code.i32_load(0);
        self.code.i32_const(1);
        self.code.i32_add();
        self.code.i32_store(0);
        self.code.end();
        self.item_at(c, &l, k, true);
        self.code.local_set(cur);
        self.put(cur, &vkind, &value, &vsrc, at)
    }

    /// `EachStart` over a collection: the collection itself, or a copy
    /// taken now when the body may change it.
    pub(super) fn coll_each_start(&mut self, slot: u32, copy: bool, at: u32) -> G<()> {
        let span = self.span(at);
        let t = self.ty(self.operand(at, 0)).clone();
        let l = self.coll_layout(&t, at)?;
        self.coll_items.insert(slot, t);
        if copy {
            self.made(&l, at)?;
            self.no_objects_here(at, "for-each over a collection")?;
            let buf = self.static_object(&Shape::Record(l.name.clone()), span)?;
            let p = self.temp(Val::I32, 367);
            self.code.local_set(p);
            self.code.i32_const(buf as i32);
            self.code.local_get(p);
            self.code.i32_const(l.size as i32);
            self.code.memory_copy();
            self.code.i32_const(buf as i32);
        }
        let l = self.slot_local(Slot::Local(slot), at)?;
        self.code.local_set(l);
        Ok(())
    }

    /// `EachItem` over a collection: item `counter` in order (a map: its
    /// key).
    pub(super) fn coll_each_item(&mut self, items: u32, counter: u32, item: u32, at: u32) -> G<()> {
        let t = self.coll_items[&items].clone();
        let l = self.coll_layout(&t, at)?;
        let n = self.slot_local(Slot::Local(counter), at)?;
        let c = self.temp(Val::I32, 368);
        let k = self.temp(Val::I32, 369);
        let r = self.temp(Val::I32, 370);
        let p = self.slot_local(Slot::Local(items), at)?;
        self.code.local_get(p);
        self.code.local_set(c);
        self.code.local_get(n);
        self.code.i32_wrap_i64();
        self.code.local_set(k);
        if l.kind == CollKind::Queue {
            self.ring(c, k, r);
        } else {
            self.code.local_get(k);
            self.code.local_set(r);
        }
        self.push_at(c, &l, r, false);
        self.store(Slot::Local(item), at)
    }

    /// `.used()` / `.capacity()` of a collection.
    pub(super) fn coll_length(&mut self, t: &Type, used: bool, at: u32) -> G<()> {
        self.coll_layout(t, at)?;
        self.code.i64_load32_u(if used { 0 } else { 4 });
        Ok(())
    }
}
