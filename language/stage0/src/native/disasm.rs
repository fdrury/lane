//! A small x86-64 decoder, for the listing (`listing.rs`).
//!
//! It decodes the instruction forms the back end emits (see `x86.rs` for
//! the encoder) and nothing else: an unknown opcode is `None`, so a
//! listing can never show a guess. It is written from the processor
//! manual's tables and shares no code with the encoder, so a listing
//! made with it is a second reading of the bytes, not an echo of what the
//! encoder meant to write (certification.md 4.4).
//!
//! Syntax is Intel's, lowercase: `mov qword [rbp-0x18], rax`. Branch,
//! call and RIP-relative operands are shown as absolute addresses.

/// One decoded instruction.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Insn {
    /// Its length in bytes.
    pub len: usize,
    /// Mnemonic and operands.
    pub text: String,
    /// The absolute address a `jmp`, `jcc` or `call rel32` goes to.
    pub branch: Option<u64>,
    /// Whether it is a conditional jump.
    pub conditional: bool,
    /// The absolute address a RIP-relative memory operand reaches.
    pub rip: Option<u64>,
}

const R64: [&str; 16] = [
    "rax", "rcx", "rdx", "rbx", "rsp", "rbp", "rsi", "rdi", "r8", "r9", "r10", "r11", "r12", "r13",
    "r14", "r15",
];
const R32: [&str; 16] = [
    "eax", "ecx", "edx", "ebx", "esp", "ebp", "esi", "edi", "r8d", "r9d", "r10d", "r11d", "r12d",
    "r13d", "r14d", "r15d",
];
const R16: [&str; 16] = [
    "ax", "cx", "dx", "bx", "sp", "bp", "si", "di", "r8w", "r9w", "r10w", "r11w", "r12w", "r13w",
    "r14w", "r15w",
];
/// Byte registers when a REX prefix is present (4..7 are spl..dil).
const R8_REX: [&str; 16] = [
    "al", "cl", "dl", "bl", "spl", "bpl", "sil", "dil", "r8b", "r9b", "r10b", "r11b", "r12b",
    "r13b", "r14b", "r15b",
];
/// Byte registers without a REX prefix (4..7 are ah..bh).
const R8_LEGACY: [&str; 8] = ["al", "cl", "dl", "bl", "ah", "ch", "dh", "bh"];

/// Condition-code suffixes, numbered as in `0F 8x` and `0F 9x`.
const CC: [&str; 16] = [
    "o", "no", "b", "ae", "e", "ne", "be", "a", "s", "ns", "p", "np", "l", "ge", "le", "g",
];

/// The arithmetic group, numbered by the ModRM `reg` digit of `81`/`83`
/// and by bits 3-5 of the register forms.
const ALU: [&str; 8] = ["add", "or", "adc", "sbb", "and", "sub", "xor", "cmp"];

/// The shift group (`C1`, `D3`), by the ModRM `reg` digit.
const SHIFT: [&str; 8] = ["rol", "ror", "rcl", "rcr", "shl", "shr", "sal", "sar"];

#[derive(Clone, Copy, PartialEq, Eq)]
enum Size {
    B8,
    B16,
    B32,
    B64,
}

impl Size {
    fn ptr(self) -> &'static str {
        match self {
            Size::B8 => "byte",
            Size::B16 => "word",
            Size::B32 => "dword",
            Size::B64 => "qword",
        }
    }
}

/// Reading position and prefixes of one instruction.
struct Cursor<'a> {
    code: &'a [u8],
    p: usize,
    rex: u8,
    rex_present: bool,
    opsize16: bool,
}

/// A decoded ModRM operand pair.
struct ModRm {
    /// The `reg` field, with REX.R.
    reg: u8,
    /// The `r/m` operand: a register number (with REX.B) or memory.
    rm: Rm,
}

enum Rm {
    Reg(u8),
    /// Text of the address without a size, `[rbp-0x18]`, and whether it is
    /// RIP-relative (its displacement, to be made absolute once the
    /// instruction's length is known).
    Mem(String, Option<i32>),
}

impl<'a> Cursor<'a> {
    fn byte(&mut self) -> Option<u8> {
        let b = *self.code.get(self.p)?;
        self.p += 1;
        Some(b)
    }

    fn i8(&mut self) -> Option<i8> {
        self.byte().map(|b| b as i8)
    }

    fn i32(&mut self) -> Option<i32> {
        let b = self.code.get(self.p..self.p + 4)?;
        self.p += 4;
        Some(i32::from_le_bytes([b[0], b[1], b[2], b[3]]))
    }

    fn i64(&mut self) -> Option<i64> {
        let b = self.code.get(self.p..self.p + 8)?;
        self.p += 8;
        let mut a = [0u8; 8];
        a.copy_from_slice(b);
        Some(i64::from_le_bytes(a))
    }

    fn w(&self) -> bool {
        self.rex & 8 != 0
    }

    fn r(&self) -> u8 {
        (self.rex >> 2 & 1) << 3
    }

    fn x(&self) -> u8 {
        (self.rex >> 1 & 1) << 3
    }

    fn b(&self) -> u8 {
        (self.rex & 1) << 3
    }

    /// The operand size of an instruction with 16/32/64-bit forms.
    fn size(&self) -> Size {
        if self.w() {
            Size::B64
        } else if self.opsize16 {
            Size::B16
        } else {
            Size::B32
        }
    }

    fn modrm(&mut self) -> Option<ModRm> {
        let m = self.byte()?;
        let (md, reg, rm) = (m >> 6, (m >> 3 & 7) | self.r(), m & 7);
        if md == 3 {
            return Some(ModRm {
                reg,
                rm: Rm::Reg(rm | self.b()),
            });
        }
        let mut parts: Vec<String> = Vec::new();
        let mut rip = None;
        let mut no_base_disp32 = false;
        if rm == 4 {
            let sib = self.byte()?;
            let (scale, index, base) = (sib >> 6, (sib >> 3 & 7) | self.x(), sib & 7);
            if base == 5 && md == 0 {
                no_base_disp32 = true;
            } else {
                parts.push(R64[(base | self.b()) as usize].to_string());
            }
            if index != 4 {
                parts.push(format!("{}*{}", R64[index as usize], 1 << scale));
            }
        } else if rm == 5 && md == 0 {
            rip = Some(self.i32()?);
        } else {
            parts.push(R64[(rm | self.b()) as usize].to_string());
        }
        let disp = match md {
            1 => self.i8()? as i32,
            2 => self.i32()?,
            _ if no_base_disp32 => self.i32()?,
            _ => 0,
        };
        if rip.is_some() {
            return Some(ModRm {
                reg,
                rm: Rm::Mem(String::new(), rip),
            });
        }
        let mut text = parts.join("+");
        if disp != 0 || md != 0 || parts.is_empty() {
            text.push_str(&signed_hex(disp as i64, !parts.is_empty()));
        }
        Some(ModRm {
            reg,
            rm: Rm::Mem(format!("[{text}]"), None),
        })
    }

    fn reg_name(&self, n: u8, size: Size) -> &'static str {
        match size {
            Size::B64 => R64[n as usize],
            Size::B32 => R32[n as usize],
            Size::B16 => R16[n as usize],
            Size::B8 if self.rex_present => R8_REX[n as usize],
            Size::B8 => R8_LEGACY[(n & 7) as usize],
        }
    }
}

/// `+0x18`, `-0x18`, or (`joined` false, the only part) `0x18`.
fn signed_hex(v: i64, joined: bool) -> String {
    match (v < 0, joined) {
        (true, _) => format!("-0x{:x}", v.unsigned_abs()),
        (false, true) => format!("+0x{v:x}"),
        (false, false) => format!("0x{v:x}"),
    }
}

/// The text of an r/m operand; a RIP-relative one is left as `[rip]` and
/// its displacement put in `rip`.
fn rm_text(c: &Cursor, rm: &Rm, size: Option<Size>, rip: &mut Option<i32>) -> String {
    match rm {
        Rm::Reg(n) => c.reg_name(*n, size.unwrap_or(Size::B64)).to_string(),
        Rm::Mem(t, r) => {
            let addr = match r {
                Some(d) => {
                    *rip = Some(*d);
                    "[rip]".to_string()
                }
                None => t.clone(),
            };
            match size {
                Some(s) => format!("{} {addr}", s.ptr()),
                None => addr,
            }
        }
    }
}

fn imm_text(v: i64) -> String {
    signed_hex(v, false)
}

/// Decode the instruction at `code[at..]`, which is at `address` in
/// memory. `None` if the bytes are not a form the back end emits.
pub fn decode(code: &[u8], at: usize, address: u64) -> Option<Insn> {
    let mut c = Cursor {
        code,
        p: at,
        rex: 0,
        rex_present: false,
        opsize16: false,
    };
    let mut rep = false;
    // `F2`: the scalar double-precision prefix of the SSE2 forms (floats).
    let mut sd = false;
    let mut b = c.byte()?;
    loop {
        match b {
            0x66 => c.opsize16 = true,
            0xF3 => rep = true,
            0xF2 => sd = true,
            _ => break,
        }
        b = c.byte()?;
    }
    if (0x40..=0x4F).contains(&b) {
        c.rex = b;
        c.rex_present = true;
        b = c.byte()?;
    }
    // `F3 0F`: the scalar single-precision forms (binary32, LN-620), which
    // share `rep`'s prefix; `F3 0F 5A` widens one.
    let ss = rep
        && b == 0x0F
        && matches!(
            c.code.get(c.p),
            Some(0x58 | 0x59 | 0x5C | 0x5E | 0x51 | 0x5A | 0x2A)
        );
    if ss {
        rep = false;
    }
    // Text, a pending RIP displacement, and a branch displacement.
    let mut rip: Option<i32> = None;
    let mut branch: Option<i32> = None;
    let mut conditional = false;
    let text = match b {
        0x0F if ss => {
            let op = c.byte()?;
            let m = c.modrm()?;
            let Rm::Reg(rm) = m.rm else {
                return None;
            };
            let xmm = |n: u8| format!("xmm{n}");
            match (op, c.w()) {
                (0x58, false) => format!("addss {}, {}", xmm(m.reg), xmm(rm)),
                (0x59, false) => format!("mulss {}, {}", xmm(m.reg), xmm(rm)),
                (0x5C, false) => format!("subss {}, {}", xmm(m.reg), xmm(rm)),
                (0x5E, false) => format!("divss {}, {}", xmm(m.reg), xmm(rm)),
                (0x51, false) => format!("sqrtss {}, {}", xmm(m.reg), xmm(rm)),
                (0x5A, false) => format!("cvtss2sd {}, {}", xmm(m.reg), xmm(rm)),
                (0x2A, true) => format!("cvtsi2ss {}, {}", xmm(m.reg), R64[rm as usize]),
                _ => return None,
            }
        }
        // SSE2 scalar doubles (floats, R116): only register forms.
        0x0F if sd || (c.opsize16 && matches!(c.code.get(c.p), Some(0x6E | 0x7E | 0x2E))) => {
            let op = c.byte()?;
            let m = c.modrm()?;
            let Rm::Reg(rm) = m.rm else {
                return None;
            };
            let xmm = |n: u8| format!("xmm{n}");
            let text = match (sd, c.opsize16, op, c.w()) {
                (true, false, 0x58, false) => format!("addsd {}, {}", xmm(m.reg), xmm(rm)),
                (true, false, 0x59, false) => format!("mulsd {}, {}", xmm(m.reg), xmm(rm)),
                (true, false, 0x5C, false) => format!("subsd {}, {}", xmm(m.reg), xmm(rm)),
                (true, false, 0x5E, false) => format!("divsd {}, {}", xmm(m.reg), xmm(rm)),
                (true, false, 0x51, false) => format!("sqrtsd {}, {}", xmm(m.reg), xmm(rm)),
                (true, false, 0x5A, false) => format!("cvtsd2ss {}, {}", xmm(m.reg), xmm(rm)),
                (true, false, 0x2A, true) => {
                    format!("cvtsi2sd {}, {}", xmm(m.reg), R64[rm as usize])
                }
                (true, false, 0x2C, true) => {
                    format!("cvttsd2si {}, {}", R64[m.reg as usize], xmm(rm))
                }
                (false, true, 0x6E, true) => format!("movq {}, {}", xmm(m.reg), R64[rm as usize]),
                (false, true, 0x7E, true) => format!("movq {}, {}", R64[rm as usize], xmm(m.reg)),
                (false, true, 0x2E, false) => format!("ucomisd {}, {}", xmm(m.reg), xmm(rm)),
                _ => return None,
            };
            sd = false;
            c.opsize16 = false;
            text
        }
        0x0F => {
            let op = c.byte()?;
            match op {
                0x05 => "syscall".to_string(),
                0x80..=0x8F => {
                    branch = Some(c.i32()?);
                    conditional = true;
                    format!("j{}", CC[(op & 15) as usize])
                }
                0x90..=0x9F => {
                    let m = c.modrm()?;
                    let rm = rm_text(&c, &m.rm, Some(Size::B8), &mut rip);
                    format!("set{} {rm}", CC[(op & 15) as usize])
                }
                0xAF => {
                    let m = c.modrm()?;
                    let s = c.size();
                    let rm = rm_text(&c, &m.rm, Some(s), &mut rip);
                    format!("imul {}, {rm}", c.reg_name(m.reg, s))
                }
                0xB6 | 0xB7 => {
                    let m = c.modrm()?;
                    let src = if op == 0xB6 { Size::B8 } else { Size::B16 };
                    let rm = rm_text(&c, &m.rm, Some(src), &mut rip);
                    format!("movzx {}, {rm}", c.reg_name(m.reg, c.size()))
                }
                _ => return None,
            }
        }
        0x00..=0x3F if b & 7 == 1 || b & 7 == 3 => {
            let name = ALU[(b >> 3) as usize];
            let m = c.modrm()?;
            let s = c.size();
            let rm = rm_text(&c, &m.rm, Some(s), &mut rip);
            let reg = c.reg_name(m.reg, s);
            if b & 7 == 1 {
                format!("{name} {rm}, {reg}")
            } else {
                format!("{name} {reg}, {rm}")
            }
        }
        0x50..=0x57 => format!("push {}", R64[((b - 0x50) | c.b()) as usize]),
        0x58..=0x5F => format!("pop {}", R64[((b - 0x58) | c.b()) as usize]),
        0x69 | 0x6B => {
            let m = c.modrm()?;
            let s = c.size();
            let rm = rm_text(&c, &m.rm, Some(s), &mut rip);
            let imm = if b == 0x6B {
                c.i8()? as i64
            } else {
                c.i32()? as i64
            };
            format!("imul {}, {rm}, {}", c.reg_name(m.reg, s), imm_text(imm))
        }
        0x81 | 0x83 => {
            let m = c.modrm()?;
            let s = c.size();
            let rm = rm_text(&c, &m.rm, Some(s), &mut rip);
            let imm = if b == 0x83 {
                c.i8()? as i64
            } else {
                c.i32()? as i64
            };
            format!("{} {rm}, {}", ALU[(m.reg & 7) as usize], imm_text(imm))
        }
        0x85 => {
            let m = c.modrm()?;
            let s = c.size();
            let rm = rm_text(&c, &m.rm, Some(s), &mut rip);
            format!("test {rm}, {}", c.reg_name(m.reg, s))
        }
        0x88 => {
            let m = c.modrm()?;
            let rm = rm_text(&c, &m.rm, Some(Size::B8), &mut rip);
            format!("mov {rm}, {}", c.reg_name(m.reg, Size::B8))
        }
        0x89 | 0x8B => {
            let m = c.modrm()?;
            let s = c.size();
            let rm = rm_text(&c, &m.rm, Some(s), &mut rip);
            let reg = c.reg_name(m.reg, s);
            if b == 0x89 {
                format!("mov {rm}, {reg}")
            } else {
                format!("mov {reg}, {rm}")
            }
        }
        0x8D => {
            let m = c.modrm()?;
            if let Rm::Reg(_) = m.rm {
                return None;
            }
            let rm = rm_text(&c, &m.rm, None, &mut rip);
            format!("lea {}, {rm}", c.reg_name(m.reg, c.size()))
        }
        0x90 if !c.rex_present => "nop".to_string(),
        0x99 => if c.w() { "cqo" } else { "cdq" }.to_string(),
        0xA4 if rep => "rep movsb".to_string(),
        0xA5 if rep => format!("rep movs{}", if c.w() { "q" } else { "d" }),
        0xA6 if rep => "repe cmpsb".to_string(),
        0xAA if rep => "rep stosb".to_string(),
        0xAB if rep => format!(
            "rep stos{}",
            match c.size() {
                Size::B64 => "q",
                Size::B16 => "w",
                _ => "d",
            }
        ),
        0xB8..=0xBF => {
            let n = (b - 0xB8) | c.b();
            if c.w() {
                let v = c.i64()?;
                format!("mov {}, {}", R64[n as usize], imm_text(v))
            } else {
                let v = c.i32()?;
                format!("mov {}, {}", R32[n as usize], imm_text(v as u32 as i64))
            }
        }
        0xC1 | 0xD3 => {
            let m = c.modrm()?;
            let s = c.size();
            let rm = rm_text(&c, &m.rm, Some(s), &mut rip);
            let name = SHIFT[(m.reg & 7) as usize];
            if b == 0xC1 {
                let n = c.byte()?;
                format!("{name} {rm}, {n}")
            } else {
                format!("{name} {rm}, cl")
            }
        }
        0xC3 => "ret".to_string(),
        0xC7 => {
            let m = c.modrm()?;
            if m.reg & 7 != 0 {
                return None;
            }
            let s = c.size();
            let rm = rm_text(&c, &m.rm, Some(s), &mut rip);
            let imm = c.i32()? as i64;
            format!("mov {rm}, {}", imm_text(imm))
        }
        0xCC => "int3".to_string(),
        0xE8 => {
            branch = Some(c.i32()?);
            "call".to_string()
        }
        0xE9 => {
            branch = Some(c.i32()?);
            "jmp".to_string()
        }
        0xF7 => {
            let m = c.modrm()?;
            let s = c.size();
            let rm = rm_text(&c, &m.rm, Some(s), &mut rip);
            match m.reg & 7 {
                0 => {
                    let imm = c.i32()? as i64;
                    format!("test {rm}, {}", imm_text(imm))
                }
                2 => format!("not {rm}"),
                3 => format!("neg {rm}"),
                4 => format!("mul {rm}"),
                5 => format!("imul {rm}"),
                6 => format!("div {rm}"),
                7 => format!("idiv {rm}"),
                _ => return None,
            }
        }
        0xFC => "cld".to_string(),
        0xFD => "std".to_string(),
        0xFF => {
            let m = c.modrm()?;
            if m.reg & 7 != 2 {
                return None;
            }
            // `call r/m` is always 64-bit.
            let rm = match &m.rm {
                Rm::Reg(n) => R64[*n as usize].to_string(),
                other => rm_text(&c, other, Some(Size::B64), &mut rip),
            };
            format!("call {rm}")
        }
        _ => return None,
    };
    // A REX prefix, 0x66 or rep that the form doesn't use would make the
    // bytes mean something else to a reader: refuse them.
    if (rep && !text.starts_with("rep")) || sd {
        return None;
    }
    let len = c.p - at;
    let next = address.wrapping_add(len as u64);
    let mut text = text;
    let rip = rip.map(|d| next.wrapping_add(d as i64 as u64));
    if let Some(r) = rip {
        text = text.replace("[rip]", &format!("[0x{r:x}]"));
    }
    let branch = branch.map(|d| next.wrapping_add(d as i64 as u64));
    if let Some(t) = branch {
        text = format!("{text} 0x{t:x}");
    }
    Some(Insn {
        len,
        text,
        branch,
        conditional,
        rip,
    })
}

#[cfg(test)]
mod tests {
    use super::*;

    fn hex(s: &str) -> Vec<u8> {
        s.split_whitespace()
            .map(|b| u8::from_str_radix(b, 16).unwrap())
            .collect()
    }

    /// Decode one instruction at address 0x1000 and check its text and
    /// that it uses every byte.
    fn check(bytes: &str, text: &str) {
        let b = hex(bytes);
        let i = decode(&b, 0, 0x1000).unwrap_or_else(|| panic!("{bytes} did not decode"));
        assert_eq!(i.text, text, "{bytes}");
        assert_eq!(i.len, b.len(), "{bytes}: length");
    }

    // The byte strings are the encoder's own golden tests (`x86.rs`).
    #[test]
    fn moves() {
        check("48 89 D8", "mov rax, rbx");
        check("49 89 C0", "mov r8, rax");
        check("89 D8", "mov eax, ebx");
        check("44 89 C1", "mov ecx, r8d");
        check("B8 01 00 00 00", "mov eax, 0x1");
        check("41 BA 05 00 00 00", "mov r10d, 0x5");
        check("48 C7 C0 FF FF FF FF", "mov rax, -0x1");
        check(
            "48 B8 88 77 66 55 44 33 22 11",
            "mov rax, 0x1122334455667788",
        );
        check("48 8B 03", "mov rax, qword [rbx]");
        check("48 8B 44 24 08", "mov rax, qword [rsp+0x8]");
        check("48 8B 45 F8", "mov rax, qword [rbp-0x8]");
        check("48 8B 45 00", "mov rax, qword [rbp+0x0]");
        check("49 8B 04 24", "mov rax, qword [r12]");
        check("4D 8B 4F 7F", "mov r9, qword [r15+0x7f]");
        check("8B 41 80", "mov eax, dword [rcx-0x80]");
        check("48 89 8C 24 00 01 00 00", "mov qword [rsp+0x100], rcx");
        check("48 C7 44 24 20 00 00 00 00", "mov qword [rsp+0x20], 0x0");
        check("88 01", "mov byte [rcx], al");
        check("40 88 31", "mov byte [rcx], sil");
        check("41 88 50 FF", "mov byte [r8-0x1], dl");
        check("0F B6 01", "movzx eax, byte [rcx]");
        check("0F B7 06", "movzx eax, word [rsi]");
        check("66 44 89 41 02", "mov word [rcx+0x2], r8w");
        check("48 8D 44 24 20", "lea rax, [rsp+0x20]");
        check("40 0F B6 C7", "movzx eax, dil");
        check("45 0F B6 C1", "movzx r8d, r9b");
    }

    /// Array indexing (design notes 13.1a, rule 5).
    #[test]
    fn indexed_addresses() {
        check("48 8D 04 D0", "lea rax, [rax+rdx*8]");
        check("48 8D 84 D5 80 FE FF FF", "lea rax, [rbp+rdx*8-0x180]");
        check("48 8D 44 15 F0", "lea rax, [rbp+rdx*1-0x10]");
        check("4B 8D 04 64", "lea rax, [r12+r12*2]");
        check("49 8D 44 95 00", "lea rax, [r13+rdx*4+0x0]");
        check("4A 8B 04 C8", "mov rax, qword [rax+r9*8]");
    }

    #[test]
    fn arithmetic_and_strings() {
        check("48 01 D8", "add rax, rbx");
        check("48 83 D2 FF", "adc rdx, -0x1");
        check("31 C0", "xor eax, eax");
        check("4C 39 C1", "cmp rcx, r8");
        check("48 81 C0 00 10 00 00", "add rax, 0x1000");
        check("48 03 44 24 08", "add rax, qword [rsp+0x8]");
        check("48 81 EC 28 00 00 00", "sub rsp, 0x28");
        check("48 0F AF C3", "imul rax, rbx");
        check("48 69 C0 E8 03 00 00", "imul rax, rax, 0x3e8");
        check("48 99", "cqo");
        check("99", "cdq");
        check("48 F7 F9", "idiv rcx");
        check("48 F7 F1", "div rcx");
        check("48 F7 E9", "imul rcx");
        check("41 F7 DB", "neg r11d");
        check("48 D3 E0", "shl rax, cl");
        check("49 C1 C1 0D", "rol r9, 13");
        check("48 85 C0", "test rax, rax");
        check("48 F7 C1 01 00 00 00", "test rcx, 0x1");
        check("41 0F 9F C0", "setg r8b");
        check("F3 A4", "rep movsb");
        check("F3 48 A5", "rep movsq");
        check("66 F3 AB", "rep stosw");
        check("F3 48 AB", "rep stosq");
        check("F3 A6", "repe cmpsb");
        check("FD", "std");
        check("FC", "cld");
        check("0F 05", "syscall");
    }

    #[test]
    fn sse2_scalar_doubles() {
        check("66 48 0F 6E C0", "movq xmm0, rax");
        check("66 48 0F 7E C8", "movq rax, xmm1");
        check("F2 0F 58 C1", "addsd xmm0, xmm1");
        check("F2 0F 5C C1", "subsd xmm0, xmm1");
        check("F2 0F 59 C1", "mulsd xmm0, xmm1");
        check("F2 0F 51 C0", "sqrtsd xmm0, xmm0");
        check("F2 0F 5E C1", "divsd xmm0, xmm1");
        check("F3 0F 58 C1", "addss xmm0, xmm1");
        check("F3 0F 5C C1", "subss xmm0, xmm1");
        check("F3 0F 59 C1", "mulss xmm0, xmm1");
        check("F3 0F 5E C1", "divss xmm0, xmm1");
        check("F3 0F 51 C0", "sqrtss xmm0, xmm0");
        check("F2 0F 5A C0", "cvtsd2ss xmm0, xmm0");
        check("F3 0F 5A C1", "cvtss2sd xmm0, xmm1");
        check("F3 48 0F 2A C0", "cvtsi2ss xmm0, rax");
        check("66 0F 2E C1", "ucomisd xmm0, xmm1");
        check("F2 48 0F 2A C8", "cvtsi2sd xmm1, rax");
        check("F2 48 0F 2C C0", "cvttsd2si rax, xmm0");
        // No x87, no other prefixes, no memory forms.
        assert!(decode(&hex("F2 0F 58 00"), 0, 0).is_none());
        assert!(decode(&hex("F2 48 89 D8"), 0, 0).is_none());
        assert!(decode(&hex("D9 C0"), 0, 0).is_none());
    }

    #[test]
    fn control_flow_is_absolute() {
        check("E9 FB FF FF FF", "jmp 0x1000");
        check("0F 84 01 00 00 00", "je 0x1007");
        check("E8 00 00 00 00", "call 0x1005");
        check("FF 15 00 01 00 00", "call qword [0x1106]");
        check("41 FF D3", "call r11");
        check("48 8D 0D 10 00 00 00", "lea rcx, [0x1017]");
        check("C7 05 00 00 00 00 07 00 00 00", "mov dword [0x100a], 0x7");
        check("55", "push rbp");
        check("41 5F", "pop r15");
        check("C3", "ret");
        check("CC", "int3");
    }

    #[test]
    fn refuses_what_the_back_end_never_writes() {
        for bytes in ["0F 0B", "F4", "8F C0", "F3 90", "62 00 00 00"] {
            assert!(decode(&hex(bytes), 0, 0).is_none(), "{bytes}");
        }
    }
}
