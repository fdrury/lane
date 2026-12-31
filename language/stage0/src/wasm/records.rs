//! Records in linear memory (R79), and the paths into them.
//!
//! A record is an object as an array is (`arrays.rs`): its value is the
//! address of its bytes, an i32. The layout is native code's
//! (`../native/README.md`, "Records, choices, and nullable values"), so a
//! record reads the same in both: the fields in declaration order, each at
//! the next offset that is a multiple of its alignment, the size rounded
//! up to the largest alignment. A whole number takes 8 bytes, a choice 4,
//! a flag or a character 1, a bit pattern its width; a nullable scalar is
//! the value and then a presence byte (1 present, 0 null), padded to the
//! value's alignment (`_i_n` is 16 bytes); an array or a text field is an
//! array or text object in place, header and all (aligned to 8), and a
//! record field the record in place.
//!
//! A path (`a[i].b.c[j]`) is followed address by address: an index is
//! checked and scaled as `arrays.rs` does, a field adds its offset. What
//! is at the end is loaded (a scalar, or a nullable scalar's value and
//! presence), stored, or for an object, its address is the value.

use std::cell::RefCell;
use std::collections::HashMap;
use std::rc::Rc;

use super::arrays::{elem_size, Shape};
use super::encode::Val;
use super::gen::{unsupported, val_of, FnGen, G};
use crate::ir::{PStep, Program as Ir, Slot};
use crate::types::{Dim, Type};

/// What a field, or the end of a path, holds.
#[derive(Clone, Debug, PartialEq)]
pub enum Kind {
    /// A scalar of this type, in `elem_size` bytes.
    Scalar(Type),
    /// A nullable scalar: the value, then a presence byte.
    Nullable(Type),
    /// An array, a text, or a record, in place.
    Object(Shape),
    /// A nullable array, text or record (LN-2038): a presence byte, then
    /// the object, in place, from offset 8.
    NullObject(Shape),
}

impl Kind {
    pub fn size(&self) -> u32 {
        match self {
            Kind::Scalar(t) => elem_size(t).expect("a scalar"),
            Kind::Nullable(t) => 2 * elem_size(t).expect("a scalar"),
            Kind::Object(s) => s.bytes().expect("a known size") as u32,
            Kind::NullObject(s) => 8 + s.bytes().expect("a known size") as u32,
        }
    }

    pub fn align(&self) -> u32 {
        match self {
            Kind::Scalar(t) | Kind::Nullable(t) => elem_size(t).expect("a scalar"),
            Kind::Object(Shape::Record(r)) => layout(r).map_or(8, |l| l.align),
            Kind::Object(_) | Kind::NullObject(_) => 8,
        }
    }

    /// The kind of an element of an array of `elem`.
    pub fn of_elem(elem: &Type) -> Kind {
        match elem {
            Type::Record(r) => Kind::Object(Shape::Record(r.clone())),
            Type::Wide(_) => Kind::Object(Shape::Record(Rc::from(WIDE))),
            t => Kind::Scalar(t.clone()),
        }
    }
}

/// One field: its lowercased name, offset, and kind.
#[derive(Clone, Debug)]
pub struct Field {
    pub norm: String,
    pub offset: u32,
    pub kind: Kind,
}

#[derive(Clone, Debug)]
pub struct Layout {
    pub size: u32,
    pub align: u32,
    pub fields: Vec<Field>,
}

thread_local! {
    /// Each record type's layout, or why the back end can't lay it out:
    /// set from the program being compiled (`set_program`), so that a
    /// type's size is known wherever only its type is.
    static LAYOUTS: RefCell<HashMap<String, Result<Rc<Layout>, String>>> =
        RefCell::new(HashMap::new());
}

/// The layout name of a 128-bit whole number, held as a record of 16
/// bytes with no fields (`wide.rs`).
pub const WIDE: &str = "#wide";

/// Hold a layout of `size` bytes with no fields under `name` (a
/// collection type, `colls.rs`).
pub fn register(name: &str, size: u32) {
    LAYOUTS.with(|l| {
        l.borrow_mut().insert(
            name.to_string(),
            Ok(Rc::new(Layout {
                size,
                align: 8,
                fields: Vec::new(),
            })),
        );
    });
}

/// Lay out every record type of the program.
pub fn set_program(ir: &Ir) {
    super::colls::clear();
    LAYOUTS.with(|l| {
        let mut l = l.borrow_mut();
        l.clear();
        l.insert(
            WIDE.to_string(),
            Ok(Rc::new(Layout {
                size: 16,
                align: 8,
                fields: Vec::new(),
            })),
        );
    });
    for r in &ir.record_types {
        let _ = lay_out(ir, &r.name.norm, &mut Vec::new());
    }
}

/// A record type's layout, if the back end has one.
pub fn layout(norm: &str) -> Option<Rc<Layout>> {
    LAYOUTS.with(|l| l.borrow().get(norm).and_then(|r| r.as_ref().ok().cloned()))
}

/// Why a record type has no layout.
pub fn refusal(norm: &str) -> Option<String> {
    LAYOUTS.with(|l| l.borrow().get(norm).and_then(|r| r.as_ref().err().cloned()))
}

fn lay_out(ir: &Ir, norm: &str, within: &mut Vec<String>) -> Result<Rc<Layout>, String> {
    if let Some(r) = LAYOUTS.with(|l| l.borrow().get(norm).cloned()) {
        return r;
    }
    let r = (|| {
        if within.iter().any(|n| n == norm) {
            return Err(format!("records that contain themselves (`{norm}`)"));
        }
        let Some(decl) = ir.record_types.iter().find(|r| r.name.norm == norm) else {
            return Err(format!("records of type `{norm}`"));
        };
        within.push(norm.to_string());
        let mut fields = Vec::new();
        let (mut offset, mut align) = (0u32, 1u32);
        for (k, (name, dims)) in decl.fields.iter().enumerate() {
            let what = |why: &str| format!("records with {why} (field `{}`)", name.text);
            let unit = crate::names::unit(&name.norm).ok_or_else(|| what("this field"))?;
            let t = unit_type(ir, unit).ok_or_else(|| what("this kind of field"))?;
            // A field whose range goes beyond 64 bits (LN-1403).
            let t = match t {
                Type::Whole if decl.wide.get(k).copied().flatten().is_some() => {
                    Type::Wide(crate::types::Width::W128)
                }
                t if decl.wide.get(k).copied().flatten().is_some() => {
                    return Err(what(&format!("128-bit {}", super::gen::describe(&t))))
                }
                t => t,
            };
            let kind = field_kind(ir, t, dims, within).map_err(|w| what(&w))?;
            let a = kind.align();
            offset = offset.div_ceil(a) * a;
            fields.push(Field {
                norm: name.norm.clone(),
                offset,
                kind: kind.clone(),
            });
            offset = offset
                .checked_add(kind.size())
                .filter(|&o| o < 0x1000_0000)
                .ok_or_else(|| what("a size this large"))?;
            align = align.max(a);
        }
        within.pop();
        Ok(Rc::new(Layout {
            size: offset.div_ceil(align).max(1) * align,
            align,
            fields,
        }))
    })();
    LAYOUTS.with(|l| l.borrow_mut().insert(norm.to_string(), r.clone()));
    r
}

/// The type a field's unit gives it (`typed.rs`'s `unit_type`, for the
/// kinds of field the back end lays out).
fn unit_type(ir: &Ir, unit: &str) -> Option<Type> {
    if ir.record_types.iter().any(|r| r.name.norm == unit) {
        return Some(Type::Record(unit.into()));
    }
    if ir.choices.iter().any(|(n, _)| n.norm == unit) {
        return Some(Type::Choice(unit.into()));
    }
    // A named text type (R95): text of its length.
    if let Some((_, n)) = ir.text_types.iter().find(|(n, _)| n.norm == unit) {
        return Some(Type::Text(Dim::Fixed(u64::from(*n))));
    }
    if crate::names::collection(unit).is_some() || crate::names::connection(unit).is_some() {
        return None;
    }
    if let Some(base) = crate::names::nullable_base(unit) {
        return Some(Type::Nullable(Box::new(unit_type(ir, &base)?)));
    }
    Some(match unit {
        "flag" => Type::Flag,
        "character" => Type::Character,
        "text" => Type::Text(Dim::Dynamic),
        "bits8" => Type::Bits(8),
        "bits16" => Type::Bits(16),
        "bits32" => Type::Bits(32),
        "bits64" => Type::Bits(64),
        "byte" => Type::Byte,
        u if u.ends_with("_i") || u.ends_with("_q") => Type::Whole,
        u => match ir.widths.of_unit(u)? {
            crate::floats::Width::B64 => Type::Float,
            crate::floats::Width::B32 => Type::Float32,
        },
    })
}

fn field_kind(
    ir: &Ir,
    t: Type,
    dims: &[Option<u64>],
    within: &mut Vec<String>,
) -> Result<Kind, String> {
    let record = |r: &str, within: &mut Vec<String>| lay_out(ir, r, within).map(|_| ());
    if dims.iter().any(|d| d.is_none()) {
        return Err("sizes known only when running".into());
    }
    let dims_given = dims;
    let dims: Vec<u64> = dims.iter().map(|d| d.unwrap()).collect();
    match t {
        Type::Text(d) => match dims.as_slice() {
            [cap] => Ok(Kind::Object(Shape::Text(Some(*cap as u32)))),
            [] => match d {
                Dim::Fixed(n) => Ok(Kind::Object(Shape::Text(Some(n as u32)))),
                Dim::Dynamic => Err("text of unknown capacity".into()),
            },
            _ => Err("arrays of text".into()),
        },
        Type::Nullable(inner) if dims.is_empty() && elem_size(&inner).is_some() => {
            Ok(Kind::Nullable(*inner))
        }
        Type::Nullable(inner) => match field_kind(ir, *inner, dims_given, within)? {
            Kind::Object(s) => Ok(Kind::NullObject(s)),
            _ => Err("nullable records, text or arrays".into()),
        },
        Type::Wide(_) => {
            let r: Rc<str> = Rc::from(WIDE);
            if dims.is_empty() {
                Ok(Kind::Object(Shape::Record(r)))
            } else {
                Ok(Kind::Object(Shape::Array(
                    Type::Wide(crate::types::Width::W128),
                    dims.into_iter().map(Some).collect(),
                )))
            }
        }
        Type::Record(r) => {
            record(&r, within)?;
            if dims.is_empty() {
                Ok(Kind::Object(Shape::Record(r)))
            } else {
                Ok(Kind::Object(Shape::Array(
                    Type::Record(r),
                    dims.into_iter().map(Some).collect(),
                )))
            }
        }
        t if elem_size(&t).is_some() => {
            if dims.is_empty() {
                Ok(Kind::Scalar(t))
            } else {
                Ok(Kind::Object(Shape::Array(
                    t,
                    dims.into_iter().map(Some).collect(),
                )))
            }
        }
        _ => Err("this kind of field".into()),
    }
}

/// Write the headers an object of `shape` starts with (and those of the
/// objects inside it) into `image` at `at`.
pub fn write_headers(image: &mut [u8], at: usize, shape: &Shape) {
    let word = |image: &mut [u8], at: usize, v: u32| {
        image[at..at + 4].copy_from_slice(&v.to_le_bytes());
    };
    match shape {
        Shape::Text(cap) => word(image, at + 4, cap.unwrap_or(0)),
        Shape::Array(e, dims) => {
            let dims: Vec<u64> = dims.iter().map(|d| d.unwrap_or(0)).collect();
            for (k, d) in dims.iter().enumerate() {
                word(image, at + 4 * k, *d as u32);
            }
            if let Type::Record(r) = e {
                let inner = Shape::Record(r.clone());
                let size = elem_size(e).unwrap_or(0) as usize;
                let count: u64 = dims.iter().product();
                let data = at + shape.header() as usize;
                for k in 0..count as usize {
                    write_headers(image, data + k * size, &inner);
                }
            }
        }
        Shape::Record(r) if super::colls::by_name(r).is_some() => {
            // A collection: each item's and value's headers.
            let c = super::colls::by_name(r).expect("a collection");
            image[at + 4..at + 8].copy_from_slice(&c.cap.to_le_bytes());
            for k in 0..c.cap as usize {
                if let Kind::Object(s) = &c.item {
                    write_headers(image, at + 16 + k * c.istride as usize, s);
                }
                if let Some((Kind::Object(s), _)) = &c.value {
                    write_headers(
                        image,
                        at + (c.values_at as usize) + k * c.vstride as usize,
                        s,
                    );
                }
            }
        }
        Shape::Record(r) => {
            if let Some(l) = layout(r) {
                for f in &l.fields {
                    match &f.kind {
                        Kind::Object(s) => write_headers(image, at + f.offset as usize, s),
                        Kind::NullObject(s) => write_headers(image, at + f.offset as usize + 8, s),
                        _ => {}
                    }
                }
            }
        }
    }
}

/// Where a path starts.
#[derive(Clone, Copy)]
pub enum Base {
    Slot(Slot),
    /// The value under the path's indices.
    Top,
}

impl FnGen<'_, '_> {
    /// The shape a path starts from.
    fn base_shape(&self, base: Base, at: u32) -> G<Shape> {
        match base {
            Base::Slot(slot) => self.slot_shape_or(slot, at),
            Base::Top => self.shape_at(self.operand(at, 0)),
        }
    }

    /// What is at the end of path `path` from `base`, worked out from the
    /// types alone.
    pub(super) fn path_kind(&self, base: Base, path: u32, at: u32) -> G<Kind> {
        let span = self.span(at);
        let mut kind = Kind::Object(self.base_shape(base, at)?);
        for step in &self.ir().paths[path as usize] {
            kind = match (step, &kind) {
                (PStep::Index(n), Kind::Object(shape @ (Shape::Array(..) | Shape::Text(_)))) => {
                    if *n != shape.rank() {
                        return Err(unsupported(span, "a row of an array as a value of its own"));
                    }
                    match shape {
                        Shape::Text(_) => Kind::Scalar(Type::Character),
                        Shape::Array(e, _) => Kind::of_elem(e),
                        Shape::Record(_) => unreachable!(),
                    }
                }
                (PStep::Field(f, pos), Kind::Object(Shape::Record(r))) => {
                    self.field(r, f, *pos, at)?.kind
                }
                // Past a nullable field the checker has proved present.
                (step, Kind::NullObject(s)) => {
                    let inner = Kind::Object(s.clone());
                    match (step, &inner) {
                        (PStep::Field(f, pos), Kind::Object(Shape::Record(r))) => {
                            self.field(r, f, *pos, at)?.kind
                        }
                        (
                            PStep::Index(n),
                            Kind::Object(shape @ (Shape::Array(..) | Shape::Text(_))),
                        ) if *n == shape.rank() => match shape {
                            Shape::Text(_) => Kind::Scalar(Type::Character),
                            Shape::Array(e, _) => Kind::of_elem(e),
                            Shape::Record(_) => unreachable!(),
                        },
                        _ => return Err(unsupported(span, "this path")),
                    }
                }
                _ => return Err(unsupported(span, "this path")),
            };
        }
        Ok(kind)
    }

    fn field(&self, r: &str, f: &str, pos: Option<u32>, at: u32) -> G<Field> {
        let span = self.span(at);
        let l = layout(r).ok_or_else(|| {
            unsupported(
                span,
                refusal(r).unwrap_or_else(|| format!("records (`{r}`)")),
            )
        })?;
        let found = match pos {
            Some(k) => l.fields.get(k as usize).filter(|x| x.norm == f),
            None => l.fields.iter().find(|x| x.norm == f),
        };
        found
            .cloned()
            .ok_or_else(|| unsupported(span, "a field of a record of another type"))
    }

    /// Follow a path: with its indices on the stack (and under them the
    /// base, for `Base::Top`), leave the address of what it ends at in an
    /// i32 local, and its kind.
    /// `all`: check every index (a view's brackets share the
    /// instruction's proofs, so none are taken as the path's).
    pub(super) fn follow(&mut self, base: Base, path: u32, at: u32, all: bool) -> G<(u32, Kind)> {
        let steps = self.ir().paths[path as usize].clone();
        let count: usize = steps
            .iter()
            .map(|s| match s {
                PStep::Index(n) => *n,
                PStep::Field(..) => 0,
            })
            .sum();
        let idx: Vec<u32> = (0..count)
            .map(|k| self.temp(Val::I64, 60 + k as u32))
            .collect();
        for &l in idx.iter().rev() {
            self.code.local_set(l);
        }
        let cur = self.temp(Val::I32, 50);
        let mut kind = Kind::Object(self.base_shape(base, at)?);
        match base {
            Base::Slot(slot) => self.load(slot, at)?,
            Base::Top => {}
        }
        self.code.local_set(cur);
        let proofs = if all {
            Vec::new()
        } else {
            self.index_proofs(at)
        };
        let mut k = 0;
        for step in &steps {
            // Past a nullable field the checker has proved present: its
            // object.
            if let Kind::NullObject(s) = kind.clone() {
                self.code.local_get(cur);
                self.code.i32_const(8);
                self.code.i32_add();
                self.code.local_set(cur);
                kind = Kind::Object(s);
            }
            match step {
                PStep::Index(n) => {
                    let Kind::Object(shape) = kind.clone() else {
                        return Err(unsupported(self.span(at), "this path"));
                    };
                    self.element_address_of(
                        cur,
                        &shape,
                        &idx[k..k + n],
                        &proofs[k.min(proofs.len())..],
                        at,
                    )?;
                    self.code.local_set(cur);
                    k += n;
                    kind = match &shape {
                        Shape::Text(_) => Kind::Scalar(Type::Character),
                        Shape::Array(e, _) => Kind::of_elem(e),
                        Shape::Record(_) => return Err(unsupported(self.span(at), "this path")),
                    };
                }
                PStep::Field(f, pos) => {
                    let Kind::Object(Shape::Record(r)) = kind.clone() else {
                        return Err(unsupported(self.span(at), "this path"));
                    };
                    let field = self.field(&r, f, *pos, at)?;
                    if field.offset != 0 {
                        self.code.local_get(cur);
                        self.code.i32_const(field.offset as i32);
                        self.code.i32_add();
                        self.code.local_set(cur);
                    }
                    kind = field.kind;
                }
            }
        }
        Ok((cur, kind))
    }

    /// `LoadPath`/`PathTop`: push what the path ends at.
    pub(super) fn load_path(&mut self, base: Base, path: u32, at: u32) -> G<()> {
        let (cur, kind) = self.follow(base, path, at, false)?;
        self.code.local_get(cur);
        match &kind {
            Kind::Scalar(t) => self.load_elem(t),
            Kind::Nullable(t) => {
                self.load_elem(t);
                self.code.local_get(cur);
                self.code.i32_load8_u(elem_size(t).expect("a scalar"));
            }
            Kind::Object(_) => {}
            Kind::NullObject(_) => {
                self.code.i32_const(8);
                self.code.i32_add();
                self.code.local_get(cur);
                self.code.i32_load8_u(0);
            }
        }
        Ok(())
    }

    /// `StorePath`: store the value under the indices where the path ends.
    pub(super) fn store_path(&mut self, slot: Slot, path: u32, at: u32) -> G<()> {
        let kind = self.path_kind(Base::Slot(slot), path, at)?;
        // The indices are on top: keep them while the value is set aside.
        let steps = &self.ir().paths[path as usize];
        let count: usize = steps
            .iter()
            .map(|s| match s {
                PStep::Index(n) => *n,
                PStep::Field(..) => 0,
            })
            .sum();
        let idx: Vec<u32> = (0..count)
            .map(|k| self.temp(Val::I64, 70 + k as u32))
            .collect();
        for &l in idx.iter().rev() {
            self.code.local_set(l);
        }
        let value = self.set_aside(&kind, 80);
        for &l in &idx {
            self.code.local_get(l);
        }
        let (cur, kind) = self.follow(Base::Slot(slot), path, at, false)?;
        let src_ty = self.ty(self.operand(at, 0)).clone();
        self.put(cur, &kind, &value, &src_ty, at)
    }

    /// Pop a value of `kind` into locals (keys from `key`): the value, and
    /// a nullable one's presence.
    pub(super) fn set_aside(&mut self, kind: &Kind, key: u32) -> Vec<u32> {
        match kind {
            Kind::Scalar(t) => {
                let v = self.temp(val_of(t).expect("a scalar"), key);
                self.code.local_set(v);
                vec![v]
            }
            Kind::Nullable(t) => {
                let p = self.temp(Val::I32, key + 1);
                let v = self.temp(val_of(t).expect("a scalar"), key);
                self.code.local_set(p);
                self.code.local_set(v);
                vec![v, p]
            }
            Kind::Object(_) => {
                let v = self.temp(Val::I32, key);
                self.code.local_set(v);
                vec![v]
            }
            Kind::NullObject(_) => {
                let p = self.temp(Val::I32, key + 1);
                let v = self.temp(Val::I32, key);
                self.code.local_set(p);
                self.code.local_set(v);
                vec![v, p]
            }
        }
    }

    /// Store the value in `value` (from `set_aside`) at the address in
    /// local `cur`, a place of `kind`.
    pub(super) fn put(
        &mut self,
        cur: u32,
        kind: &Kind,
        value: &[u32],
        src_ty: &Type,
        at: u32,
    ) -> G<()> {
        match kind {
            Kind::Scalar(t) => {
                self.code.local_get(cur);
                self.code.local_get(value[0]);
                self.store_elem(t);
            }
            Kind::Nullable(t) => {
                self.code.local_get(cur);
                self.code.local_get(value[0]);
                self.store_elem(t);
                self.code.local_get(cur);
                self.code.local_get(value[1]);
                self.code.i32_store8(elem_size(t).expect("a scalar"));
            }
            Kind::Object(shape) => {
                let d = self.temp(Val::I32, 44);
                self.code.local_get(cur);
                self.code.local_set(d);
                self.copy_object(d, shape, value[0], src_ty, None, false, at)?;
            }
            Kind::NullObject(shape) => {
                // The presence, and a present value's copy.
                self.code.local_get(cur);
                self.code.local_get(value[1]);
                self.code.i32_store8(0);
                self.code.local_get(value[1]);
                self.code.if_();
                let d = self.temp(Val::I32, 44);
                self.code.local_get(cur);
                self.code.i32_const(8);
                self.code.i32_add();
                self.code.local_set(d);
                self.copy_object(
                    d,
                    shape,
                    value[0],
                    super::gen::plain(src_ty),
                    None,
                    false,
                    at,
                )?;
                self.code.end();
            }
        }
        Ok(())
    }

    /// `MakeRecord(record, layout)`: a new record, its fields from the
    /// stack in the literal's order.
    pub(super) fn make_record(&mut self, layout_id: u32, at: u32) -> G<()> {
        let span = self.span(at);
        let shape = self.shape_at(at)?;
        let Shape::Record(r) = &shape else {
            return Err(unsupported(span, "this record"));
        };
        let l = layout(r).ok_or_else(|| {
            unsupported(
                span,
                refusal(r).unwrap_or_else(|| format!("records (`{r}`)")),
            )
        })?;
        let order = self.ir().layouts[layout_id as usize].clone();
        let mut values = Vec::new();
        for (k, &f) in order.iter().enumerate().rev() {
            let kind = l.fields[f].kind.clone();
            values.push((
                f,
                kind.clone(),
                self.set_aside(&kind, 100 + 2 * k as u32),
                k,
            ));
        }
        let addr = self.static_object(&shape, span)?;
        let cur = self.temp(Val::I32, 51);
        for (f, kind, value, k) in values.into_iter().rev() {
            self.code.i32_const((addr + l.fields[f].offset) as i32);
            self.code.local_set(cur);
            let src_ty = self.ty(self.operand(at, k)).clone();
            self.put(cur, &kind, &value, &src_ty, at)?;
        }
        self.code.i32_const(addr as i32);
        Ok(())
    }
}
