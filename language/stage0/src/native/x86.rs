//! A small x86-64 instruction encoder.
//!
//! This is an assembler API, not a text parser: each method appends the
//! bytes of exactly one instruction. Encodings are fixed and predictable
//! (the same call always produces the same bytes, and jumps always use
//! 32-bit displacements), so generated code stays reviewable against the
//! templates that produced it.
//!
//! Two kinds of target are resolved after emission:
//! - [`Label`]s are positions inside this code buffer. Forward and
//!   backward references are patched by [`Asm::finish`].
//! - [`Symbol`]s live outside the code (data, imports). The encoder only
//!   records a [`Reloc`]; the image writer patches it once the section
//!   layout is known.

/// An SSE2 register, `xmm0` to `xmm15`, by number: floats (R116) are held
/// and computed only in these, with scalar double-precision instructions;
/// the x87 stack and FMA are never used, so every operation rounds once,
/// to nearest even, as the VM's does.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Xmm(pub u8);

/// The SSE2 scalar double-precision arithmetic (`F2 0F op`).
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Sse {
    Add = 0x58,
    Mul = 0x59,
    /// `sqrtsd`: the correctly rounded square root of the source.
    Sqrt = 0x51,
    Sub = 0x5C,
    Div = 0x5E,
}

/// A general-purpose register. The discriminant is the hardware number.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Reg {
    Rax = 0,
    Rcx = 1,
    Rdx = 2,
    Rbx = 3,
    Rsp = 4,
    Rbp = 5,
    Rsi = 6,
    Rdi = 7,
    R8 = 8,
    R9 = 9,
    R10 = 10,
    R11 = 11,
    R12 = 12,
    R13 = 13,
    R14 = 14,
    R15 = 15,
}

impl Reg {
    fn num(self) -> u8 {
        self as u8
    }

    fn low(self) -> u8 {
        self as u8 & 7
    }

    /// As a byte register, `spl`, `bpl`, `sil`, and `dil` need a REX
    /// prefix; without one the same numbers mean `ah`, `ch`, `dh`, `bh`.
    fn byte_needs_rex(self) -> bool {
        (4..8).contains(&self.num())
    }
}

/// Operand size for instructions that come in 32- and 64-bit forms.
/// 32-bit operations zero the upper half of the destination register.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Width {
    W32,
    W64,
}

impl Width {
    fn rex_w(self) -> bool {
        self == Width::W64
    }
}

/// Condition codes, numbered as in the `Jcc`/`SETcc` opcodes.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Cond {
    O = 0x0,
    No = 0x1,
    /// Unsigned below (carry).
    B = 0x2,
    /// Unsigned above or equal (no carry).
    Ae = 0x3,
    E = 0x4,
    Ne = 0x5,
    /// Unsigned below or equal.
    Be = 0x6,
    /// Unsigned above.
    A = 0x7,
    S = 0x8,
    Ns = 0x9,
    P = 0xA,
    Np = 0xB,
    /// Signed less.
    L = 0xC,
    /// Signed greater or equal.
    Ge = 0xD,
    /// Signed less or equal.
    Le = 0xE,
    /// Signed greater.
    G = 0xF,
}

/// Two-operand integer arithmetic. The discriminant is the `/digit` used
/// by the immediate forms (`81 /n`, `83 /n`); the register forms use
/// opcode `n * 8 + 1` (r/m, reg) and `n * 8 + 3` (reg, r/m).
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Alu {
    Add = 0,
    Or = 1,
    Adc = 2,
    /// Subtract with borrow (128-bit numbers, LN-1403).
    Sbb = 3,
    And = 4,
    Sub = 5,
    Xor = 6,
    Cmp = 7,
}

/// Shifts and rotations. The discriminant is the `/digit` of `C1`/`D3`.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Shift {
    Rol = 0,
    Ror = 1,
    Shl = 4,
    Shr = 5,
    Sar = 7,
}

/// A position in the code buffer, bound with [`Asm::bind`].
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Label(u32);

/// Something outside the code buffer (static data, an import slot).
/// The image writer hands these out and resolves them.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Symbol(pub u32);

/// A memory operand.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Mem {
    /// `[base + disp]`.
    Base(Reg, i32),
    /// `[rip + disp]` reaching a label in this code buffer.
    Label(Label),
    /// `[rip + disp]` reaching `symbol + addend`, patched by the image writer.
    Symbol(Symbol, i32),
    /// `[base + index * scale + disp]`: scale 1, 2, 4 or 8; the index is
    /// never rsp (array indexing, design notes 13.1a rule 5).
    Index(Reg, Reg, u8, i32),
}

/// A RIP-relative reference to a symbol, for the image writer to patch.
/// The 32-bit field at `at` must become
/// `address(symbol) + addend - address(next_ip)`, where `next_ip` is the
/// offset of the end of the instruction (RIP is relative to that).
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Reloc {
    pub at: usize,
    pub next_ip: usize,
    pub symbol: Symbol,
    pub addend: i32,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum AsmError {
    UnboundLabel(Label),
    LabelBoundTwice(Label),
    /// A displacement does not fit in 32 bits (code larger than 2 GiB).
    OutOfRange(Label),
}

impl std::fmt::Display for AsmError {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        match self {
            AsmError::UnboundLabel(l) => write!(f, "label {} is used but never bound", l.0),
            AsmError::LabelBoundTwice(l) => write!(f, "label {} is bound twice", l.0),
            AsmError::OutOfRange(l) => write!(f, "label {} is out of 32-bit range", l.0),
        }
    }
}

/// Finished machine code: label references are patched, symbol
/// references are listed in `relocs`.
#[derive(Debug)]
pub struct Assembled {
    pub code: Vec<u8>,
    pub relocs: Vec<Reloc>,
    label_offsets: Vec<usize>,
    /// Where each instruction starts, in order, with the attribution tag
    /// that was current when it was emitted (see [`Asm::set_tag`]).
    pub marks: Vec<Mark>,
    /// Labels given a name with [`Asm::name_label`], by offset, in the
    /// order they were named.
    pub names: Vec<(usize, String)>,
}

/// The start of one instruction (or of raw bytes written with
/// [`Asm::bytes`]) and the tag that was current when it was emitted. The
/// listing (`listing.rs`) uses these to cut the code into instructions and
/// trace each one to its source; they don't change the code.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Mark {
    pub at: usize,
    pub tag: u32,
    /// Raw bytes from [`Asm::bytes`]: an instruction the encoder has no
    /// method for, or data placed in the code.
    pub raw: bool,
}

impl Assembled {
    /// The offset of a label inside `code`.
    pub fn label_offset(&self, label: Label) -> usize {
        self.label_offsets[label.0 as usize]
    }
}

#[derive(Clone, Copy)]
enum RipTarget {
    Label(Label),
    Symbol(Symbol, i32),
}

#[derive(Clone, Copy)]
struct Fixup {
    at: usize,
    next_ip: usize,
    label: Label,
}

/// A position in the encoder's lists: an offset in the code, and how
/// many instruction starts, label references, symbol references and bound
/// labels come before it.
#[derive(Clone, Copy)]
struct Place {
    code: usize,
    marks: usize,
    fixups: usize,
    relocs: usize,
    bound: usize,
}

/// A routine begun and not yet ended (`Asm::begin_routine`): where it
/// starts, the routines compiled inside it included, and where its own
/// code starts, after them.
#[derive(Clone, Copy)]
struct Region {
    start: Place,
    own: Place,
}

/// A routine's code moved to just before the code of the routine it was
/// compiled inside (`Asm::end_routine`): the outer routine's code from
/// `outer` to `inner` now follows the inner routine's, which was from
/// `inner` to `end`.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Moved {
    outer: usize,
    inner: usize,
    end: usize,
}

impl Moved {
    /// Where an offset the outer routine recorded is now: its code
    /// follows the inner routine's.
    pub fn outer(&self, at: usize) -> usize {
        if at >= self.outer {
            at + (self.end - self.inner)
        } else {
            at
        }
    }

    /// Where an offset the inner routine recorded is now: its code starts
    /// where the outer routine's did.
    pub fn inner(&self, at: usize) -> usize {
        at - (self.inner - self.outer)
    }
}

/// The encoder. Emit instructions, bind labels, then call [`Asm::finish`].
#[derive(Default)]
pub struct Asm {
    code: Vec<u8>,
    labels: Vec<Option<usize>>,
    fixups: Vec<Fixup>,
    relocs: Vec<Reloc>,
    /// A RIP-relative field of the instruction being emitted. Its value
    /// depends on where the instruction ends, so it is recorded only once
    /// any trailing immediate has been written (see `seal`).
    pending: Option<(usize, RipTarget)>,
    error: Option<AsmError>,
    marks: Vec<Mark>,
    tag: u32,
    names: Vec<(Label, String)>,
    /// Each label bound, in the order bound (so by offset).
    bound: Vec<Label>,
    /// The routines begun and not yet ended, outermost first.
    regions: Vec<Region>,
    /// `lane taste --native --object` (LN-2392): each `jcc` counts the
    /// two ways it goes. `None` in every other build.
    branches: Option<Branches>,
}

/// Object-code branch counting (`Asm::count_branches`): each conditional
/// jump emitted while it is on counts, in two words of `block` from
/// `base`, how often it was taken and how often not.
pub struct Branches {
    pub block: Symbol,
    pub base: i32,
    /// The most branches counted; later ones are not.
    pub capacity: u32,
    /// Each branch counted: the tag current when it was emitted, and a
    /// label bound at it.
    pub sites: Vec<(u32, Label)>,
    /// Whether counting is paused (the counting code's own jumps).
    pub paused: bool,
}

fn fits_i8(v: i32) -> bool {
    (i8::MIN as i32..=i8::MAX as i32).contains(&v)
}

impl Asm {
    pub fn new() -> Asm {
        Asm::default()
    }

    /// The current offset: where the next instruction will start.
    pub fn offset(&self) -> usize {
        self.code.len()
    }

    pub fn new_label(&mut self) -> Label {
        self.labels.push(None);
        Label((self.labels.len() - 1) as u32)
    }

    /// Bind `label` to the current offset.
    pub fn bind(&mut self, label: Label) {
        let slot = &mut self.labels[label.0 as usize];
        if slot.is_some() {
            self.error.get_or_insert(AsmError::LabelBoundTwice(label));
        } else {
            *slot = Some(self.code.len());
            self.bound.push(label);
        }
    }

    /// A routine's code starts here (and goes on to `end_routine`).
    pub fn begin_routine(&mut self) {
        let here = Place {
            code: self.code.len(),
            marks: self.marks.len(),
            fixups: self.fixups.len(),
            relocs: self.relocs.len(),
            bound: self.bound.len(),
        };
        self.regions.push(Region {
            start: here,
            own: here,
        });
    }

    /// The routine begun last ends here. When it was begun inside another
    /// routine (one compiled at a call, in the middle of its caller's
    /// code), its code moves to just before the outer routine's, so each
    /// routine's code is one stretch, callees before callers; the
    /// instructions are the same, their label and symbol references
    /// follow them. Returns the move, for the offsets recorded outside
    /// the encoder (`Moved::outer`, `Moved::inner`); `None` for a routine
    /// begun inside none, which stays where it is.
    pub fn end_routine(&mut self) -> Option<Moved> {
        let inner = self.regions.pop().expect("a routine begun").start;
        let outer = &mut self.regions.last_mut()?.own;
        debug_assert!(
            self.pending.is_none(),
            "a routine ends between instructions"
        );
        let moved = Moved {
            outer: outer.code,
            inner: inner.code,
            end: self.code.len(),
        };
        self.code[moved.outer..moved.end].rotate_left(moved.inner - moved.outer);
        // Each list from the outer routine's own start: its entries, then
        // the inner routine's, which go first.
        fn follow<T>(
            list: &mut [T],
            from: usize,
            split: usize,
            m: &Moved,
            mut at: impl FnMut(&mut T, &dyn Fn(usize) -> usize),
        ) -> usize {
            for x in &mut list[from..split] {
                at(x, &|p| m.outer(p));
            }
            for x in &mut list[split..] {
                at(x, &|p| m.inner(p));
            }
            list[from..].rotate_left(split - from);
            list.len() - split
        }
        outer.marks += follow(&mut self.marks, outer.marks, inner.marks, &moved, |x, f| {
            x.at = f(x.at)
        });
        outer.fixups += follow(
            &mut self.fixups,
            outer.fixups,
            inner.fixups,
            &moved,
            |x, f| {
                x.at = f(x.at);
                x.next_ip = f(x.next_ip);
            },
        );
        outer.relocs += follow(
            &mut self.relocs,
            outer.relocs,
            inner.relocs,
            &moved,
            |x, f| {
                x.at = f(x.at);
                x.next_ip = f(x.next_ip);
            },
        );
        let labels = &mut self.labels;
        outer.bound += follow(&mut self.bound, outer.bound, inner.bound, &moved, |l, f| {
            let p = labels[l.0 as usize].as_mut().expect("a bound label");
            *p = f(*p);
        });
        outer.code += moved.end - moved.inner;
        Some(moved)
    }

    /// Overwrite a 32-bit field written earlier (for example the frame
    /// size returned by [`Asm::sub_rsp_imm32`]).
    pub fn patch_u32(&mut self, at: usize, value: u32) {
        self.code[at..at + 4].copy_from_slice(&value.to_le_bytes());
    }

    /// Append raw bytes (an instruction with no method here, or data
    /// embedded in code). The listing decodes them if it can.
    pub fn bytes(&mut self, b: &[u8]) {
        self.begin(true);
        self.put(b);
    }

    /// The attribution tag of the instructions emitted from now on;
    /// returns the previous one. Tags are numbers the caller gives
    /// meaning to (`codegen.rs` numbers its table of source lines and
    /// inserted code); they never change the code.
    pub fn set_tag(&mut self, tag: u32) -> u32 {
        std::mem::replace(&mut self.tag, tag)
    }

    /// The current attribution tag.
    pub fn tag(&self) -> u32 {
        self.tag
    }

    /// Give `label` a name for the listing (a routine's entry, a stub).
    pub fn name_label(&mut self, label: Label, name: &str) {
        self.names.push((label, name.to_string()));
    }

    /// Record that an instruction starts here. An instruction emitted by
    /// one method through another (`cmp_rr` through `alu_rr`) starts
    /// once: a second mark at the same offset replaces the first.
    fn begin(&mut self, raw: bool) {
        let mark = Mark {
            at: self.code.len(),
            tag: self.tag,
            raw,
        };
        match self.marks.last_mut() {
            Some(m) if m.at == mark.at => *m = mark,
            _ => self.marks.push(mark),
        }
    }

    fn start(&mut self) {
        self.begin(false);
    }

    /// Resolve every label reference.
    pub fn finish(self) -> Result<Assembled, AsmError> {
        if let Some(e) = self.error {
            return Err(e);
        }
        let mut code = self.code;
        let label_offsets: Vec<usize> = self
            .labels
            .iter()
            .map(|l| l.unwrap_or(usize::MAX))
            .collect();
        let names = self
            .names
            .into_iter()
            .map(|(l, n)| (label_offsets[l.0 as usize], n))
            .collect();
        for f in &self.fixups {
            let Some(target) = self.labels[f.label.0 as usize] else {
                return Err(AsmError::UnboundLabel(f.label));
            };
            let rel = target as i64 - f.next_ip as i64;
            let Ok(rel) = i32::try_from(rel) else {
                return Err(AsmError::OutOfRange(f.label));
            };
            code[f.at..f.at + 4].copy_from_slice(&rel.to_le_bytes());
        }
        Ok(Assembled {
            code,
            relocs: self.relocs,
            label_offsets,
            marks: self.marks,
            names,
        })
    }

    // ----- encoding helpers -----

    fn put(&mut self, b: &[u8]) {
        self.code.extend_from_slice(b);
    }

    fn u8(&mut self, b: u8) {
        self.code.push(b);
    }

    fn i32(&mut self, v: i32) {
        self.code.extend_from_slice(&v.to_le_bytes());
    }

    /// REX = 0100WRXB. `reg` and `base` are full register numbers; only
    /// bit 3 goes into the prefix. Emitted only when needed (or forced for
    /// the byte registers `spl`..`dil`).
    fn rex(&mut self, w: bool, reg: u8, base: u8, force: bool) {
        let v = 0x40 | (w as u8) << 3 | (reg >> 3 & 1) << 2 | (base >> 3 & 1);
        if v != 0x40 || force {
            self.u8(v);
        }
    }

    fn modrm(&mut self, md: u8, reg: u8, rm: u8) {
        self.u8(md << 6 | (reg & 7) << 3 | (rm & 7));
    }

    /// `opcode` with a register-direct ModRM: `reg` field and `rm` register.
    fn op_rr(&mut self, w: bool, opcode: &[u8], reg: u8, rm: u8, force_rex: bool) {
        self.rex(w, reg, rm, force_rex);
        self.put(opcode);
        self.modrm(0b11, reg, rm);
    }

    /// `opcode` with a memory ModRM. A RIP-relative operand leaves its
    /// displacement pending; the caller must call `seal` once the whole
    /// instruction (including any immediate) has been emitted.
    fn op_rm(&mut self, w: bool, opcode: &[u8], reg: u8, mem: Mem, force_rex: bool) {
        match mem {
            Mem::Base(base, disp) => {
                self.rex(w, reg, base.num(), force_rex);
                self.put(opcode);
                // rbp and r13 as base with mod 00 would mean RIP/disp32,
                // so they always carry a displacement.
                let md = if disp == 0 && base.low() != 5 {
                    0b00
                } else if fits_i8(disp) {
                    0b01
                } else {
                    0b10
                };
                self.modrm(md, reg, base.low());
                // rsp and r12 as base need a SIB byte: no index, base = rm.
                if base.low() == 4 {
                    self.u8(0x24);
                }
                match md {
                    0b01 => self.u8(disp as i8 as u8),
                    0b10 => self.i32(disp),
                    _ => {}
                }
            }
            Mem::Index(base, index, scale, disp) => {
                assert!(index != Reg::Rsp, "rsp can't be an index");
                let ss = match scale {
                    1 => 0,
                    2 => 1,
                    4 => 2,
                    8 => 3,
                    _ => panic!("scale {scale}"),
                };
                // REX.X extends the index.
                let v = 0x40
                    | (w as u8) << 3
                    | (reg >> 3 & 1) << 2
                    | (index.num() >> 3 & 1) << 1
                    | (base.num() >> 3 & 1);
                if v != 0x40 || force_rex {
                    self.u8(v);
                }
                self.put(opcode);
                let md = if disp == 0 && base.low() != 5 {
                    0b00
                } else if fits_i8(disp) {
                    0b01
                } else {
                    0b10
                };
                self.modrm(md, reg, 0b100);
                self.u8(ss << 6 | index.low() << 3 | base.low());
                match md {
                    0b01 => self.u8(disp as i8 as u8),
                    0b10 => self.i32(disp),
                    _ => {}
                }
            }
            Mem::Label(_) | Mem::Symbol(..) => {
                self.rex(w, reg, 0, force_rex);
                self.put(opcode);
                self.modrm(0b00, reg, 0b101);
                let target = match mem {
                    Mem::Label(l) => RipTarget::Label(l),
                    Mem::Symbol(s, a) => RipTarget::Symbol(s, a),
                    Mem::Base(..) | Mem::Index(..) => unreachable!(),
                };
                self.pending = Some((self.code.len(), target));
                self.i32(0);
            }
        }
    }

    /// Record the pending RIP-relative field now that the instruction ends.
    fn seal(&mut self) {
        if let Some((at, target)) = self.pending.take() {
            let next_ip = self.code.len();
            match target {
                RipTarget::Label(label) => self.fixups.push(Fixup { at, next_ip, label }),
                RipTarget::Symbol(symbol, addend) => self.relocs.push(Reloc {
                    at,
                    next_ip,
                    symbol,
                    addend,
                }),
            }
        }
    }

    fn rel32_to(&mut self, label: Label) {
        let at = self.code.len();
        self.i32(0);
        self.fixups.push(Fixup {
            at,
            next_ip: at + 4,
            label,
        });
    }

    // ----- data movement -----

    /// `mov dst, src`.
    pub fn mov_rr(&mut self, w: Width, dst: Reg, src: Reg) {
        self.start();
        self.op_rr(w.rex_w(), &[0x89], src.num(), dst.num(), false);
    }

    /// `mov dst, imm32`. With `W64` the immediate is sign-extended
    /// (`REX.W C7 /0`); with `W32` it is zero-extended (`B8+r`).
    pub fn mov_ri(&mut self, w: Width, dst: Reg, imm: i32) {
        self.start();
        match w {
            Width::W32 => {
                self.rex(false, 0, dst.num(), false);
                self.u8(0xB8 + dst.low());
                self.i32(imm);
            }
            Width::W64 => {
                self.op_rr(true, &[0xC7], 0, dst.num(), false);
                self.i32(imm);
            }
        }
    }

    /// `mov dst, imm64` (always the 10-byte `REX.W B8+r` form).
    pub fn mov_ri64(&mut self, dst: Reg, imm: i64) {
        self.start();
        self.rex(true, 0, dst.num(), false);
        self.u8(0xB8 + dst.low());
        self.put(&imm.to_le_bytes());
    }

    /// `mov dst, [mem]`.
    pub fn load(&mut self, w: Width, dst: Reg, mem: Mem) {
        self.start();
        self.op_rm(w.rex_w(), &[0x8B], dst.num(), mem, false);
        self.seal();
    }

    /// `mov [mem], src`.
    pub fn store(&mut self, w: Width, mem: Mem, src: Reg) {
        self.start();
        self.op_rm(w.rex_w(), &[0x89], src.num(), mem, false);
        self.seal();
    }

    /// `mov [mem], imm32` (sign-extended to 64 bits with `W64`).
    pub fn store_imm(&mut self, w: Width, mem: Mem, imm: i32) {
        self.start();
        self.op_rm(w.rex_w(), &[0xC7], 0, mem, false);
        self.i32(imm);
        self.seal();
    }

    /// `add [mem], imm8` (sign-extended): a coverage counter's step
    /// (`codegen/cover.rs`, emitted only for `lane taste --native`).
    pub fn add_mem_imm8(&mut self, w: Width, mem: Mem, imm: i8) {
        self.start();
        self.op_rm(w.rex_w(), &[0x83], 0, mem, false);
        self.u8(imm as u8);
        self.seal();
    }

    /// `mov byte [mem], src8` (the low byte of `src`).
    pub fn store8(&mut self, mem: Mem, src: Reg) {
        self.start();
        self.op_rm(false, &[0x88], src.num(), mem, src.byte_needs_rex());
        self.seal();
    }

    /// `mov word [mem], src16` (the low 16 bits of `src`).
    pub fn store16(&mut self, mem: Mem, src: Reg) {
        self.start();
        self.u8(0x66);
        self.op_rm(false, &[0x89], src.num(), mem, false);
        self.seal();
    }

    /// `rep movsb`: copy `rcx` bytes from `[rsi]` to `[rdi]`, upwards.
    pub fn rep_movsb(&mut self) {
        self.start();
        self.put(&[0xF3, 0xA4]);
    }

    /// `rep movsq`: copy `rcx` 8-byte words from `[rsi]` to `[rdi]`
    /// (downwards after [`Asm::std`]).
    pub fn rep_movsq(&mut self) {
        self.start();
        self.put(&[0xF3, 0x48, 0xA5]);
    }

    /// `rep stos`: store `rcx` copies of the low `bytes` (1, 2, 4, or 8)
    /// bytes of `rax` at `[rdi]`, upwards.
    pub fn rep_stos(&mut self, bytes: u32) {
        self.start();
        match bytes {
            1 => self.put(&[0xF3, 0xAA]),
            2 => self.put(&[0x66, 0xF3, 0xAB]),
            4 => self.put(&[0xF3, 0xAB]),
            _ => self.put(&[0xF3, 0x48, 0xAB]),
        }
    }

    /// `std`: string instructions go downwards (for an overlapping copy
    /// to a higher address). Always undone with [`Asm::cld`] at once.
    pub fn std(&mut self) {
        self.start();
        self.put(&[0xFD]);
    }

    /// `cld`: string instructions go upwards (the state Windows expects).
    pub fn cld(&mut self) {
        self.start();
        self.put(&[0xFC]);
    }

    /// `repe cmpsb`: compare `[rsi]` with `[rdi]` byte by byte while equal,
    /// for at most `rcx` bytes. ZF is left unchanged when `rcx` is 0.
    pub fn repe_cmpsb(&mut self) {
        self.start();
        self.put(&[0xF3, 0xA6]);
    }

    /// `movzx dst32, byte [mem]`; the upper 32 bits are zeroed too.
    pub fn load_u8(&mut self, dst: Reg, mem: Mem) {
        self.start();
        self.op_rm(false, &[0x0F, 0xB6], dst.num(), mem, false);
        self.seal();
    }

    /// `movzx dst32, word [mem]`; the upper 32 bits are zeroed too.
    pub fn load_u16(&mut self, dst: Reg, mem: Mem) {
        self.start();
        self.op_rm(false, &[0x0F, 0xB7], dst.num(), mem, false);
        self.seal();
    }

    /// `movzx dst, src8` (the low byte of `src`).
    pub fn movzx_r8(&mut self, w: Width, dst: Reg, src: Reg) {
        self.start();
        self.op_rr(
            w.rex_w(),
            &[0x0F, 0xB6],
            dst.num(),
            src.num(),
            src.byte_needs_rex(),
        );
    }

    /// `lea dst, [mem]`.
    pub fn lea(&mut self, dst: Reg, mem: Mem) {
        self.start();
        self.op_rm(true, &[0x8D], dst.num(), mem, false);
        self.seal();
    }

    pub fn push(&mut self, r: Reg) {
        self.start();
        self.rex(false, 0, r.num(), false);
        self.u8(0x50 + r.low());
    }

    pub fn pop(&mut self, r: Reg) {
        self.start();
        self.rex(false, 0, r.num(), false);
        self.u8(0x58 + r.low());
    }

    // ----- arithmetic and logic -----

    /// `op dst, src` for add, or, adc, and, sub, xor, cmp.
    pub fn alu_rr(&mut self, op: Alu, w: Width, dst: Reg, src: Reg) {
        self.start();
        self.op_rr(
            w.rex_w(),
            &[(op as u8) << 3 | 1],
            src.num(),
            dst.num(),
            false,
        );
    }

    /// `op dst, imm` (imm8 form when it fits, else imm32; sign-extended).
    pub fn alu_ri(&mut self, op: Alu, w: Width, dst: Reg, imm: i32) {
        self.start();
        if fits_i8(imm) {
            self.op_rr(w.rex_w(), &[0x83], op as u8, dst.num(), false);
            self.u8(imm as i8 as u8);
        } else {
            self.op_rr(w.rex_w(), &[0x81], op as u8, dst.num(), false);
            self.i32(imm);
        }
    }

    /// `op dst, [mem]`.
    pub fn alu_rm(&mut self, op: Alu, w: Width, dst: Reg, mem: Mem) {
        self.start();
        self.op_rm(w.rex_w(), &[(op as u8) << 3 | 3], dst.num(), mem, false);
        self.seal();
    }

    /// `sub rsp, imm32`, always in the 4-byte immediate form so a frame
    /// size can be patched later. Returns the offset of the immediate.
    pub fn sub_rsp_imm32(&mut self, imm: u32) -> usize {
        self.start();
        self.op_rr(true, &[0x81], Alu::Sub as u8, Reg::Rsp.num(), false);
        let at = self.code.len();
        self.i32(imm as i32);
        at
    }

    /// `add rsp, imm32` (4-byte immediate form). Returns the offset of the
    /// immediate.
    pub fn add_rsp_imm32(&mut self, imm: u32) -> usize {
        self.start();
        self.op_rr(true, &[0x81], Alu::Add as u8, Reg::Rsp.num(), false);
        let at = self.code.len();
        self.i32(imm as i32);
        at
    }

    /// `imul dst, src` (signed multiply, low half kept).
    pub fn imul_rr(&mut self, w: Width, dst: Reg, src: Reg) {
        self.start();
        self.op_rr(w.rex_w(), &[0x0F, 0xAF], dst.num(), src.num(), false);
    }

    /// `bsr dst, src`: the number of `src`'s highest bit that is set
    /// (`src` must not be 0; 128-bit numbers, LN-1575).
    pub fn bsr(&mut self, w: Width, dst: Reg, src: Reg) {
        self.start();
        self.op_rr(w.rex_w(), &[0x0F, 0xBD], dst.num(), src.num(), false);
    }

    /// `imul dst, src, imm`.
    pub fn imul_rri(&mut self, w: Width, dst: Reg, src: Reg, imm: i32) {
        self.start();
        if fits_i8(imm) {
            self.op_rr(w.rex_w(), &[0x6B], dst.num(), src.num(), false);
            self.u8(imm as i8 as u8);
        } else {
            self.op_rr(w.rex_w(), &[0x69], dst.num(), src.num(), false);
            self.i32(imm);
        }
    }

    fn group3(&mut self, w: Width, digit: u8, r: Reg) {
        self.start();
        self.op_rr(w.rex_w(), &[0xF7], digit, r.num(), false);
    }

    /// `not r` (bitwise complement).
    pub fn not(&mut self, w: Width, r: Reg) {
        self.group3(w, 2, r);
    }

    /// `neg r` (two's complement negation).
    pub fn neg(&mut self, w: Width, r: Reg) {
        self.group3(w, 3, r);
    }

    /// `mul r`: unsigned multiply rax by `r` into the 128-bit rdx:rax.
    pub fn mul(&mut self, w: Width, r: Reg) {
        self.group3(w, 4, r);
    }

    /// `imul r`: signed multiply rax by `r` into the 128-bit rdx:rax.
    pub fn imul_wide(&mut self, w: Width, r: Reg) {
        self.group3(w, 5, r);
    }

    /// `div r`: unsigned divide rdx:rax (edx:eax) by `r`.
    pub fn div(&mut self, w: Width, r: Reg) {
        self.group3(w, 6, r);
    }

    /// `idiv r`: signed divide rdx:rax (edx:eax) by `r`. Quotient in rax,
    /// remainder in rdx, both truncated toward zero.
    pub fn idiv(&mut self, w: Width, r: Reg) {
        self.group3(w, 7, r);
    }

    /// `cqo`: sign-extend rax into rdx:rax (before a 64-bit `idiv`).
    pub fn cqo(&mut self) {
        self.start();
        self.put(&[0x48, 0x99]);
    }

    /// `cdq`: sign-extend eax into edx:eax (before a 32-bit `idiv`).
    pub fn cdq(&mut self) {
        self.start();
        self.u8(0x99);
    }

    /// Shift or rotate `r` by `cl`.
    pub fn shift_cl(&mut self, op: Shift, w: Width, r: Reg) {
        self.start();
        self.op_rr(w.rex_w(), &[0xD3], op as u8, r.num(), false);
    }

    /// Shift or rotate `r` by an immediate count.
    pub fn shift_ri(&mut self, op: Shift, w: Width, r: Reg, count: u8) {
        self.start();
        self.op_rr(w.rex_w(), &[0xC1], op as u8, r.num(), false);
        self.u8(count);
    }

    /// `cmp a, b`.
    pub fn cmp_rr(&mut self, w: Width, a: Reg, b: Reg) {
        self.start();
        self.alu_rr(Alu::Cmp, w, a, b);
    }

    /// `cmp a, imm`.
    pub fn cmp_ri(&mut self, w: Width, a: Reg, imm: i32) {
        self.start();
        self.alu_ri(Alu::Cmp, w, a, imm);
    }

    /// `test a, b`.
    pub fn test_rr(&mut self, w: Width, a: Reg, b: Reg) {
        self.start();
        self.op_rr(w.rex_w(), &[0x85], b.num(), a.num(), false);
    }

    /// `test r, imm32`.
    pub fn test_ri(&mut self, w: Width, r: Reg, imm: i32) {
        self.start();
        self.op_rr(w.rex_w(), &[0xF7], 0, r.num(), false);
        self.i32(imm);
    }

    /// `setcc r8`: the low byte of `r` becomes 1 or 0.
    pub fn setcc(&mut self, cond: Cond, r: Reg) {
        self.start();
        self.op_rr(
            false,
            &[0x0F, 0x90 + cond as u8],
            0,
            r.num(),
            r.byte_needs_rex(),
        );
    }

    // ----- control flow -----

    /// `jmp label` (rel32).
    pub fn jmp(&mut self, label: Label) {
        self.start();
        self.u8(0xE9);
        self.rel32_to(label);
    }

    /// `jcc label` (rel32). While branches are counted
    /// (`count_branches`), the jump counts its two ways first: `j!cond
    /// over; pushf; add [taken], 1; popf; jmp label; over: pushf; add
    /// [not taken], 1; popf`, which keeps every register and flag.
    pub fn jcc(&mut self, cond: Cond, label: Label) {
        let counter = match &mut self.branches {
            Some(b) if !b.paused && (b.sites.len() as u32) < b.capacity => {
                let at = b.base + 16 * b.sites.len() as i32;
                Some((b.block, at))
            }
            _ => None,
        };
        let Some((block, at)) = counter else {
            self.start();
            self.put(&[0x0F, 0x80 + cond as u8]);
            self.rel32_to(label);
            return;
        };
        let (site, over) = (self.new_label(), self.new_label());
        self.bind(site);
        let tag = self.tag;
        if let Some(b) = &mut self.branches {
            b.sites.push((tag, site));
        }
        self.start();
        self.put(&[0x0F, 0x80 + (cond as u8 ^ 1)]);
        self.rel32_to(over);
        self.bytes(&[0x9C]);
        self.add_mem_imm8(Width::W64, Mem::Symbol(block, at), 1);
        self.bytes(&[0x9D]);
        self.jmp(label);
        self.bind(over);
        self.bytes(&[0x9C]);
        self.add_mem_imm8(Width::W64, Mem::Symbol(block, at + 8), 1);
        self.bytes(&[0x9D]);
    }

    /// Count each conditional jump emitted from now on (`jcc`), in pairs
    /// of words at `block + base`, at most `capacity` of them.
    pub fn count_branches(&mut self, block: Symbol, base: i32, capacity: u32) {
        self.branches = Some(Branches {
            block,
            base,
            capacity,
            sites: Vec::new(),
            paused: false,
        });
    }

    /// Pause or resume counting branches (for code that is not the
    /// program's: the counting itself). Returns whether it was paused.
    pub fn pause_branches(&mut self, paused: bool) -> bool {
        match &mut self.branches {
            Some(b) => std::mem::replace(&mut b.paused, paused),
            None => false,
        }
    }

    /// How many branches are counted so far.
    pub fn branches_counted(&self) -> usize {
        self.branches.as_ref().map_or(0, |b| b.sites.len())
    }

    /// Stop counting branches, and give what was counted.
    pub fn take_branches(&mut self) -> Option<Branches> {
        self.branches.take()
    }

    /// `call label` (rel32).
    pub fn call(&mut self, label: Label) {
        self.start();
        self.u8(0xE8);
        self.rel32_to(label);
    }

    /// `call [mem]`, for example `call [rip + import_slot]`.
    pub fn call_mem(&mut self, mem: Mem) {
        self.start();
        self.op_rm(false, &[0xFF], 2, mem, false);
        self.seal();
    }

    /// `call r`.
    pub fn call_r(&mut self, r: Reg) {
        self.start();
        self.op_rr(false, &[0xFF], 2, r.num(), false);
    }

    pub fn ret(&mut self) {
        self.start();
        self.u8(0xC3);
    }

    pub fn int3(&mut self) {
        self.start();
        self.u8(0xCC);
    }

    pub fn nop(&mut self) {
        self.start();
        self.u8(0x90);
    }

    // ----- SSE2 scalar doubles (floats, R116) -----

    /// A mandatory prefix, then REX, `0F op`, and a register ModRM.
    fn sse_rr(&mut self, prefix: u8, w: bool, op: u8, reg: u8, rm: u8) {
        self.start();
        self.u8(prefix);
        self.rex(w, reg, rm, false);
        self.put(&[0x0F, op]);
        self.modrm(0b11, reg, rm);
    }

    /// `movq dst, src`: a float's 64 bits into an SSE register.
    pub fn movq_to_xmm(&mut self, dst: Xmm, src: Reg) {
        self.sse_rr(0x66, true, 0x6E, dst.0, src.num());
    }

    /// `movq dst, src`: a float's 64 bits out of an SSE register.
    pub fn movq_from_xmm(&mut self, dst: Reg, src: Xmm) {
        self.sse_rr(0x66, true, 0x7E, src.0, dst.num());
    }

    /// `addsd`, `subsd`, `mulsd`, `divsd`: `dst := dst op src`, rounded to
    /// nearest even (the default control word).
    pub fn sse(&mut self, op: Sse, dst: Xmm, src: Xmm) {
        self.sse_rr(0xF2, false, op as u8, dst.0, src.0);
    }

    /// `addss`, `subss`, `mulss`, `divss`, `sqrtss` (`F3 0F op`): the
    /// single-precision forms (binary32, LN-620), rounded to nearest even
    /// at 24 bits.
    pub fn sse_single(&mut self, op: Sse, dst: Xmm, src: Xmm) {
        self.sse_rr(0xF3, false, op as u8, dst.0, src.0);
    }

    /// `cvtsd2ss dst, src`: a binary64 value rounded to the nearest
    /// binary32 (exact for a binary32 value).
    pub fn cvtsd2ss(&mut self, dst: Xmm, src: Xmm) {
        self.sse_rr(0xF2, false, 0x5A, dst.0, src.0);
    }

    /// `cvtss2sd dst, src`: a binary32 value widened to binary64, exactly.
    pub fn cvtss2sd(&mut self, dst: Xmm, src: Xmm) {
        self.sse_rr(0xF3, false, 0x5A, dst.0, src.0);
    }

    /// `cvtsi2ss dst, src`: a 64-bit whole number as the nearest binary32.
    pub fn cvtsi2ss(&mut self, dst: Xmm, src: Reg) {
        self.sse_rr(0xF3, true, 0x2A, dst.0, src.num());
    }

    /// `ucomisd a, b`: ZF for equal, CF for below, neither for above (PF
    /// only for a NaN, which is never a value).
    pub fn ucomisd(&mut self, a: Xmm, b: Xmm) {
        self.sse_rr(0x66, false, 0x2E, a.0, b.0);
    }

    /// `cvtsi2sd dst, src`: a 64-bit whole number as the nearest float.
    pub fn cvtsi2sd(&mut self, dst: Xmm, src: Reg) {
        self.sse_rr(0xF2, true, 0x2A, dst.0, src.num());
    }

    /// `cvttsd2si dst, src`: a float as a 64-bit whole number, toward
    /// zero (the caller checks it is in range first).
    pub fn cvttsd2si(&mut self, dst: Reg, src: Xmm) {
        self.sse_rr(0xF2, true, 0x2C, dst.num(), src.0);
    }
}

#[cfg(test)]
mod tests {
    use super::Reg::*;
    use super::Width::*;
    use super::*;

    /// Encode one instruction (no labels) and return its bytes.
    fn enc(f: impl FnOnce(&mut Asm)) -> Vec<u8> {
        let mut a = Asm::new();
        f(&mut a);
        a.finish().unwrap().code
    }

    fn hex(b: &[u8]) -> String {
        b.iter()
            .map(|x| format!("{x:02X}"))
            .collect::<Vec<_>>()
            .join(" ")
    }

    macro_rules! check {
        ($expected:expr, |$a:ident| $body:expr) => {{
            let got = enc(|$a| {
                $body;
            });
            assert_eq!(hex(&got), $expected, "{}", stringify!($body));
        }};
    }

    #[test]
    fn indexed_addresses() {
        check!("48 8D 04 D0", |a| a.lea(Rax, Mem::Index(Rax, Rdx, 8, 0)));
        check!("48 8D 84 D5 80 FE FF FF", |a| a
            .lea(Rax, Mem::Index(Rbp, Rdx, 8, -0x180)));
        check!("48 8D 44 15 F0", |a| a
            .lea(Rax, Mem::Index(Rbp, Rdx, 1, -0x10)));
        check!("4B 8D 04 64", |a| a.lea(Rax, Mem::Index(R12, R12, 2, 0)));
        check!("49 8D 44 95 00", |a| a.lea(Rax, Mem::Index(R13, Rdx, 4, 0)));
        check!("4A 8B 04 C8", |a| a.load(
            W64,
            Rax,
            Mem::Index(Rax, R9, 8, 0)
        ));
    }

    #[test]
    fn sse2_scalar_doubles() {
        check!("66 48 0F 6E C0", |a| a.movq_to_xmm(Xmm(0), Rax));
        check!("66 49 0F 6E C9", |a| a.movq_to_xmm(Xmm(1), R9));
        check!("66 48 0F 7E C8", |a| a.movq_from_xmm(Rax, Xmm(1)));
        check!("F2 0F 58 C1", |a| a.sse(Sse::Add, Xmm(0), Xmm(1)));
        check!("F2 0F 5C C1", |a| a.sse(Sse::Sub, Xmm(0), Xmm(1)));
        check!("F2 0F 59 C1", |a| a.sse(Sse::Mul, Xmm(0), Xmm(1)));
        check!("F2 0F 5E C1", |a| a.sse(Sse::Div, Xmm(0), Xmm(1)));
        check!("F3 0F 58 C1", |a| a.sse_single(Sse::Add, Xmm(0), Xmm(1)));
        check!("F3 0F 5C C1", |a| a.sse_single(Sse::Sub, Xmm(0), Xmm(1)));
        check!("F3 0F 59 C1", |a| a.sse_single(Sse::Mul, Xmm(0), Xmm(1)));
        check!("F3 0F 5E C1", |a| a.sse_single(Sse::Div, Xmm(0), Xmm(1)));
        check!("F3 0F 51 C0", |a| a.sse_single(Sse::Sqrt, Xmm(0), Xmm(0)));
        check!("F2 0F 5A C0", |a| a.cvtsd2ss(Xmm(0), Xmm(0)));
        check!("F3 0F 5A C1", |a| a.cvtss2sd(Xmm(0), Xmm(1)));
        check!("F3 48 0F 2A C0", |a| a.cvtsi2ss(Xmm(0), Rax));
        check!("66 0F 2E C1", |a| a.ucomisd(Xmm(0), Xmm(1)));
        check!("F2 48 0F 2A C8", |a| a.cvtsi2sd(Xmm(1), Rax));
        check!("F2 48 0F 2C C0", |a| a.cvttsd2si(Rax, Xmm(0)));
    }

    #[test]
    fn mov_register_and_immediate() {
        check!("48 89 D8", |a| a.mov_rr(W64, Rax, Rbx));
        check!("49 89 C0", |a| a.mov_rr(W64, R8, Rax));
        check!("4C 89 C0", |a| a.mov_rr(W64, Rax, R8));
        check!("4D 89 C8", |a| a.mov_rr(W64, R8, R9));
        check!("89 D8", |a| a.mov_rr(W32, Rax, Rbx));
        check!("44 89 C1", |a| a.mov_rr(W32, Rcx, R8));
        check!("B8 01 00 00 00", |a| a.mov_ri(W32, Rax, 1));
        check!("41 BA 05 00 00 00", |a| a.mov_ri(W32, R10, 5));
        check!("B9 F5 FF FF FF", |a| a.mov_ri(W32, Rcx, -11));
        check!("48 C7 C0 FF FF FF FF", |a| a.mov_ri(W64, Rax, -1));
        check!("49 C7 C7 00 01 00 00", |a| a.mov_ri(W64, R15, 256));
        check!("48 B8 88 77 66 55 44 33 22 11", |a| a
            .mov_ri64(Rax, 0x1122334455667788));
        check!("49 B9 FF FF FF FF FF FF FF FF", |a| a.mov_ri64(R9, -1));
    }

    #[test]
    fn mov_memory_addressing_forms() {
        check!("48 8B 03", |a| a.load(W64, Rax, Mem::Base(Rbx, 0)));
        check!("48 8B 44 24 08", |a| a.load(W64, Rax, Mem::Base(Rsp, 8)));
        check!("48 8B 45 F8", |a| a.load(W64, Rax, Mem::Base(Rbp, -8)));
        check!("48 8B 45 00", |a| a.load(W64, Rax, Mem::Base(Rbp, 0)));
        check!("49 8B 04 24", |a| a.load(W64, Rax, Mem::Base(R12, 0)));
        check!("49 8B 45 00", |a| a.load(W64, Rax, Mem::Base(R13, 0)));
        check!("4D 8B 4F 7F", |a| a.load(W64, R9, Mem::Base(R15, 127)));
        check!("48 8B 81 80 00 00 00", |a| a.load(
            W64,
            Rax,
            Mem::Base(Rcx, 128)
        ));
        check!("8B 41 80", |a| a.load(W32, Rax, Mem::Base(Rcx, -128)));
        check!("48 89 8C 24 00 01 00 00", |a| a.store(
            W64,
            Mem::Base(Rsp, 0x100),
            Rcx
        ));
        check!("44 89 07", |a| a.store(W32, Mem::Base(Rdi, 0), R8));
        check!("48 C7 44 24 20 00 00 00 00", |a| a.store_imm(
            W64,
            Mem::Base(Rsp, 0x20),
            0
        ));
        check!("88 01", |a| a.store8(Mem::Base(Rcx, 0), Rax));
        check!("40 88 31", |a| a.store8(Mem::Base(Rcx, 0), Rsi));
        check!("41 88 50 FF", |a| a.store8(Mem::Base(R8, -1), Rdx));
        check!("0F B6 01", |a| a.load_u8(Rax, Mem::Base(Rcx, 0)));
        check!("44 0F B6 42 03", |a| a.load_u8(R8, Mem::Base(Rdx, 3)));
        check!("0F B7 06", |a| a.load_u16(Rax, Mem::Base(Rsi, 0)));
        check!("66 89 01", |a| a.store16(Mem::Base(Rcx, 0), Rax));
        check!("66 44 89 41 02", |a| a.store16(Mem::Base(Rcx, 2), R8));
        check!("F3 A4", |a| a.rep_movsb());
        check!("F3 AA", |a| a.rep_stos(1));
        check!("66 F3 AB", |a| a.rep_stos(2));
        check!("F3 AB", |a| a.rep_stos(4));
        check!("F3 48 AB", |a| a.rep_stos(8));
        check!("F3 A6", |a| a.repe_cmpsb());
        check!("48 8D 44 24 20", |a| a.lea(Rax, Mem::Base(Rsp, 0x20)));
        check!("4C 8D 4C 24 28", |a| a.lea(R9, Mem::Base(Rsp, 0x28)));
    }

    #[test]
    fn alu_forms() {
        check!("48 01 D8", |a| a.alu_rr(Alu::Add, W64, Rax, Rbx));
        check!("48 11 CA", |a| a.alu_rr(Alu::Adc, W64, Rdx, Rcx));
        check!("48 83 D2 FF", |a| a.alu_ri(Alu::Adc, W64, Rdx, -1));
        check!("48 29 D8", |a| a.alu_rr(Alu::Sub, W64, Rax, Rbx));
        check!("48 21 D1", |a| a.alu_rr(Alu::And, W64, Rcx, Rdx));
        check!("48 09 C8", |a| a.alu_rr(Alu::Or, W64, Rax, Rcx));
        check!("31 C0", |a| a.alu_rr(Alu::Xor, W32, Rax, Rax));
        check!("45 31 C0", |a| a.alu_rr(Alu::Xor, W32, R8, R8));
        check!("48 39 D8", |a| a.cmp_rr(W64, Rax, Rbx));
        check!("4C 39 C1", |a| a.cmp_rr(W64, Rcx, R8));
        check!("48 83 EC 28", |a| a.alu_ri(Alu::Sub, W64, Rsp, 0x28));
        check!("48 83 F8 0A", |a| a.cmp_ri(W64, Rax, 10));
        check!("48 83 C0 FF", |a| a.alu_ri(Alu::Add, W64, Rax, -1));
        check!("48 81 C0 00 10 00 00", |a| a.alu_ri(
            Alu::Add,
            W64,
            Rax,
            0x1000
        ));
        check!("81 E1 FF 00 00 00", |a| a.alu_ri(Alu::And, W32, Rcx, 0xFF));
        check!("49 83 F0 01", |a| a.alu_ri(Alu::Xor, W64, R8, 1));
        check!("48 03 44 24 08", |a| a.alu_rm(
            Alu::Add,
            W64,
            Rax,
            Mem::Base(Rsp, 8)
        ));
        check!("48 81 EC 28 00 00 00", |a| {
            a.sub_rsp_imm32(0x28);
        });
        check!("48 81 C4 28 00 00 00", |a| {
            a.add_rsp_imm32(0x28);
        });
    }

    #[test]
    fn multiply_divide_unary() {
        check!("48 0F BD C1", |a| a.bsr(W64, Rax, Rcx));
        check!("4D 0F BD C1", |a| a.bsr(W64, R8, R9));
        check!("48 0F AF C3", |a| a.imul_rr(W64, Rax, Rbx));
        check!("4C 0F AF C1", |a| a.imul_rr(W64, R8, Rcx));
        check!("0F AF C3", |a| a.imul_rr(W32, Rax, Rbx));
        check!("48 6B C0 0A", |a| a.imul_rri(W64, Rax, Rax, 10));
        check!("48 69 C0 E8 03 00 00", |a| a.imul_rri(W64, Rax, Rax, 1000));
        check!("48 99", |a| a.cqo());
        check!("99", |a| a.cdq());
        check!("48 F7 F9", |a| a.idiv(W64, Rcx));
        check!("49 F7 F8", |a| a.idiv(W64, R8));
        check!("F7 F9", |a| a.idiv(W32, Rcx));
        check!("48 F7 F1", |a| a.div(W64, Rcx));
        check!("48 F7 E9", |a| a.imul_wide(W64, Rcx));
        check!("48 F7 D0", |a| a.not(W64, Rax));
        check!("48 F7 D8", |a| a.neg(W64, Rax));
        check!("41 F7 DB", |a| a.neg(W32, R11));
    }

    #[test]
    fn shifts_and_rotations() {
        check!("48 D3 E0", |a| a.shift_cl(Shift::Shl, W64, Rax));
        check!("48 D3 E8", |a| a.shift_cl(Shift::Shr, W64, Rax));
        check!("48 D3 F8", |a| a.shift_cl(Shift::Sar, W64, Rax));
        check!("48 D3 C0", |a| a.shift_cl(Shift::Rol, W64, Rax));
        check!("48 D3 C8", |a| a.shift_cl(Shift::Ror, W64, Rax));
        check!("D3 E2", |a| a.shift_cl(Shift::Shl, W32, Rdx));
        check!("48 C1 E0 04", |a| a.shift_ri(Shift::Shl, W64, Rax, 4));
        check!("C1 C8 07", |a| a.shift_ri(Shift::Ror, W32, Rax, 7));
        check!("49 C1 C1 0D", |a| a.shift_ri(Shift::Rol, W64, R9, 13));
        check!("48 C1 EA 3F", |a| a.shift_ri(Shift::Shr, W64, Rdx, 63));
    }

    #[test]
    fn compare_test_setcc_movzx() {
        check!("48 85 C0", |a| a.test_rr(W64, Rax, Rax));
        check!("85 C9", |a| a.test_rr(W32, Rcx, Rcx));
        check!("4D 85 C9", |a| a.test_rr(W64, R9, R9));
        check!("48 F7 C1 01 00 00 00", |a| a.test_ri(W64, Rcx, 1));
        check!("0F 94 C0", |a| a.setcc(Cond::E, Rax));
        check!("0F 95 C1", |a| a.setcc(Cond::Ne, Rcx));
        check!("40 0F 9C C6", |a| a.setcc(Cond::L, Rsi));
        check!("41 0F 9F C0", |a| a.setcc(Cond::G, R8));
        check!("0F 92 C3", |a| a.setcc(Cond::B, Rbx));
        check!("0F B6 C0", |a| a.movzx_r8(W32, Rax, Rax));
        check!("48 0F B6 C0", |a| a.movzx_r8(W64, Rax, Rax));
        check!("40 0F B6 C7", |a| a.movzx_r8(W32, Rax, Rdi));
        check!("45 0F B6 C1", |a| a.movzx_r8(W32, R8, R9));
    }

    #[test]
    fn stack_and_calls() {
        check!("55", |a| a.push(Rbp));
        check!("41 54", |a| a.push(R12));
        check!("5D", |a| a.pop(Rbp));
        check!("41 5F", |a| a.pop(R15));
        check!("C3", |a| a.ret());
        check!("FF D0", |a| a.call_r(Rax));
        check!("41 FF D3", |a| a.call_r(R11));
        check!("FF 54 24 08", |a| a.call_mem(Mem::Base(Rsp, 8)));
    }

    #[test]
    fn jumps_forward_and_backward() {
        // Backward: a jump to its own start is -5.
        let mut a = Asm::new();
        let top = a.new_label();
        a.bind(top);
        a.jmp(top);
        assert_eq!(hex(&a.finish().unwrap().code), "E9 FB FF FF FF");

        // Forward over one byte, then a backward conditional jump.
        let mut a = Asm::new();
        let top = a.new_label();
        let skip = a.new_label();
        a.bind(top);
        a.jcc(Cond::E, skip);
        a.nop();
        a.bind(skip);
        a.jcc(Cond::Ne, top);
        assert_eq!(
            hex(&a.finish().unwrap().code),
            "0F 84 01 00 00 00 90 0F 85 F3 FF FF FF"
        );

        // call rel32 to a label after it.
        let mut a = Asm::new();
        let f = a.new_label();
        a.call(f);
        a.ret();
        a.bind(f);
        a.ret();
        let done = a.finish().unwrap();
        assert_eq!(hex(&done.code), "E8 01 00 00 00 C3 C3");
        assert_eq!(done.label_offset(f), 6);
    }

    #[test]
    fn rip_relative_label_and_symbol() {
        // lea rcx, [rip + data]; data directly follows: displacement 0.
        let mut a = Asm::new();
        let data = a.new_label();
        a.lea(Rcx, Mem::Label(data));
        a.bind(data);
        assert_eq!(hex(&a.finish().unwrap().code), "48 8D 0D 00 00 00 00");

        // The displacement is relative to the end of the instruction,
        // after the trailing immediate.
        let mut a = Asm::new();
        let data = a.new_label();
        a.store_imm(W32, Mem::Label(data), 7);
        a.bind(data);
        assert_eq!(
            hex(&a.finish().unwrap().code),
            "C7 05 00 00 00 00 07 00 00 00"
        );

        // Symbols are left for the image writer.
        let mut a = Asm::new();
        a.nop();
        a.call_mem(Mem::Symbol(Symbol(3), 0));
        a.load(W64, Rax, Mem::Symbol(Symbol(4), 8));
        a.store_imm(W64, Mem::Symbol(Symbol(5), 0), -1);
        let done = a.finish().unwrap();
        assert_eq!(
            hex(&done.code),
            "90 FF 15 00 00 00 00 48 8B 05 00 00 00 00 \
             48 C7 05 00 00 00 00 FF FF FF FF"
        );
        assert_eq!(
            done.relocs,
            vec![
                Reloc {
                    at: 3,
                    next_ip: 7,
                    symbol: Symbol(3),
                    addend: 0
                },
                Reloc {
                    at: 10,
                    next_ip: 14,
                    symbol: Symbol(4),
                    addend: 8
                },
                Reloc {
                    at: 17,
                    next_ip: 25,
                    symbol: Symbol(5),
                    addend: 0
                },
            ]
        );
    }

    #[test]
    fn a_routine_begun_inside_another_moves_before_it() {
        // outer: nop; call inner; (inner: ret, compiled at the call);
        // jmp back to outer's start; lea of a symbol.
        let mut a = Asm::new();
        let (outer, inner) = (a.new_label(), a.new_label());
        a.begin_routine();
        a.bind(outer);
        a.nop();
        a.call(inner);
        let call_end = a.offset();
        a.begin_routine();
        a.bind(inner);
        a.int3();
        a.ret();
        let moved = a.end_routine().expect("moved before the outer routine");
        assert_eq!((moved.outer(call_end), moved.inner(call_end)), (8, 0));
        a.jmp(outer);
        a.lea(Rcx, Mem::Symbol(Symbol(1), 0));
        assert_eq!(a.end_routine(), None);
        let done = a.finish().unwrap();
        assert_eq!(
            hex(&done.code),
            "CC C3 90 E8 F8 FF FF FF E9 F5 FF FF FF 48 8D 0D 00 00 00 00"
        );
        assert_eq!((done.label_offset(inner), done.label_offset(outer)), (0, 2));
        let starts: Vec<usize> = done.marks.iter().map(|m| m.at).collect();
        assert_eq!(starts, vec![0, 1, 2, 3, 8, 13]);
        assert_eq!((done.relocs[0].at, done.relocs[0].next_ip), (16, 20));
    }

    #[test]
    fn label_errors() {
        let mut a = Asm::new();
        let l = a.new_label();
        a.jmp(l);
        assert_eq!(a.finish().unwrap_err(), AsmError::UnboundLabel(l));

        let mut a = Asm::new();
        let l = a.new_label();
        a.bind(l);
        a.bind(l);
        assert_eq!(a.finish().unwrap_err(), AsmError::LabelBoundTwice(l));
    }
}
