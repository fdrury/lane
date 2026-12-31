//! Writes a design as synthesizable VHDL-2008 (design notes 13.12,
//! LN-1804), the same graph `verilog.rs` writes, asked with `--vhdl`.
//!
//! Every node is one signal, named `node` and its number (not `n`, the
//! names GHDL's synthesis gives its own wires): a flag is a
//! `std_logic`, a number a `signed` at its exact width. VHDL sizes
//! nothing for itself, so each operation says its widths: `ext` takes a
//! value to a width as Verilog's assignment does (sign-extended, or its
//! low bits), and `low` keeps a value's low bits. A division by zero is
//! 0, as a guard against the simulator stopping on a path the fault
//! multiplexer throws away. Ports are `unsigned` where the range starts
//! at 0 or above, `signed` otherwise, `std_logic` for a flag. A Lane name
//! has `__` in it, which a VHDL basic identifier can't, so it is written
//! as an extended identifier, `\speed__metres_i\`, the name kept exactly
//! (LN-2060).

use std::fmt::Write;

use super::exec::{Machine, Seg};
use super::graph::{Cmp, Kind, Op, N};
use super::{ArrayPort, Design, Port};

/// A value's VHDL type.
#[derive(Clone, Copy, PartialEq)]
pub enum Ty {
    Flag,
    S(u32),
    U(u32),
}

impl Ty {
    pub fn text(self) -> String {
        match self {
            Ty::Flag => "std_logic".to_string(),
            Ty::S(w) => format!("signed({} downto 0)", w - 1),
            Ty::U(w) => format!("unsigned({} downto 0)", w - 1),
        }
    }

    pub fn zero(self) -> &'static str {
        match self {
            Ty::Flag => "'0'",
            _ => "(others => '0')",
        }
    }
}

/// A port's type: unsigned when its range starts at 0 or above.
pub fn port_ty(kind: Kind) -> Ty {
    match kind {
        Kind::Flag => Ty::Flag,
        Kind::Num(lo, hi) if lo >= 0 => Ty::U(super::graph::unsigned_width(hi)),
        k => Ty::S(k.width()),
    }
}

/// A node's type.
fn node_ty(kind: Kind) -> Ty {
    match kind {
        Kind::Flag => Ty::Flag,
        k => Ty::S(k.width()),
    }
}

const RESERVED: &[&str] = &[
    "abs",
    "access",
    "after",
    "alias",
    "all",
    "and",
    "architecture",
    "array",
    "assert",
    "assume",
    "attribute",
    "begin",
    "block",
    "body",
    "buffer",
    "bus",
    "case",
    "component",
    "configuration",
    "constant",
    "context",
    "cover",
    "default",
    "disconnect",
    "downto",
    "else",
    "elsif",
    "end",
    "entity",
    "exit",
    "fairness",
    "file",
    "for",
    "force",
    "function",
    "generate",
    "generic",
    "group",
    "guarded",
    "if",
    "impure",
    "in",
    "inertial",
    "inout",
    "is",
    "label",
    "library",
    "linkage",
    "literal",
    "loop",
    "map",
    "mod",
    "nand",
    "new",
    "next",
    "nor",
    "not",
    "null",
    "of",
    "on",
    "open",
    "or",
    "others",
    "out",
    "package",
    "parameter",
    "port",
    "postponed",
    "procedure",
    "process",
    "property",
    "protected",
    "pure",
    "range",
    "record",
    "register",
    "reject",
    "release",
    "rem",
    "report",
    "restrict",
    "return",
    "rol",
    "ror",
    "select",
    "sequence",
    "severity",
    "shared",
    "signal",
    "sla",
    "sll",
    "sra",
    "srl",
    "strong",
    "subtype",
    "then",
    "to",
    "transport",
    "type",
    "unaffected",
    "units",
    "until",
    "use",
    "variable",
    "vmode",
    "vprop",
    "vunit",
    "wait",
    "when",
    "while",
    "with",
    "xnor",
    "xor",
];

/// A name as a VHDL identifier: as it is when it is a basic identifier
/// (a letter, then letters and digits with single underscores between,
/// not a reserved word), otherwise an extended identifier.
pub fn id(name: &str) -> String {
    let basic = name.starts_with(|c: char| c.is_ascii_alphabetic())
        && name.chars().all(|c| c.is_ascii_alphanumeric() || c == '_')
        && !name.contains("__")
        && !name.ends_with('_')
        && !RESERVED.contains(&name.to_ascii_lowercase().as_str());
    if basic {
        name.to_string()
    } else {
        format!("\\{}\\", name.replace('\\', "\\\\"))
    }
}

/// A value of `ty` as a bit-string literal of `w` bits.
pub fn bits(v: i128, w: u32) -> String {
    let mut s = String::with_capacity(w as usize + 2);
    s.push('"');
    for k in (0..w).rev() {
        let bit = if k >= 127 { v < 0 } else { (v >> k) & 1 == 1 };
        s.push(if bit { '1' } else { '0' });
    }
    s.push('"');
    s
}

/// An expression of type `from` as a `signed`, and its width.
fn as_signed(e: &str, from: Ty) -> (String, u32) {
    match from {
        Ty::Flag => (format!("signed'('0' & {e})"), 2),
        Ty::S(w) => (e.to_string(), w),
        Ty::U(w) => (format!("signed('0' & {e})"), w + 1),
    }
}

/// An expression of type `from` as one of type `to`: a number
/// sign-extended or cut to its low bits, as Verilog assigns it.
pub fn cast(e: &str, from: Ty, to: Ty) -> String {
    if from == to {
        return e.to_string();
    }
    if from == Ty::Flag && to == Ty::Flag {
        return e.to_string();
    }
    let (s, _) = as_signed(e, from);
    match to {
        Ty::Flag => format!("bit0({s})"),
        Ty::S(w) => format!("ext({s}, {w})"),
        Ty::U(w) => format!("unsigned(ext({s}, {w}))"),
    }
}

fn kind_of(m: &Machine, n: N) -> Ty {
    node_ty(m.graph.kind(n))
}

/// Node `n` as type `to`.
fn node_as(m: &Machine, n: N, to: Ty) -> String {
    cast(&format!("node{n}"), kind_of(m, n), to)
}

/// Node `n` as a `signed` of `w` bits.
fn num(m: &Machine, n: N, w: u32) -> String {
    node_as(m, n, Ty::S(w))
}

fn width(m: &Machine, n: N) -> u32 {
    m.graph.kind(n).width()
}

/// A block RAM's name: a parameter's memory is named after the
/// parameter.
fn mem_name(d: &Design, k: u32) -> String {
    let mem = &d.machine.mems[k as usize];
    match mem.param {
        Some(p) => format!("{}__memory", d.arrays[p as usize].name),
        None => mem.name.clone(),
    }
}

/// The node's value: the right side of its concurrent assignment.
fn expr(d: &Design, m: &Machine, n: N) -> String {
    let g = &m.graph;
    let node = &g.nodes[n as usize];
    let ty = node_ty(node.kind);
    let w = node.kind.width();
    let both = |a: N, b: N, op: &str| format!("{} {op} {}", num(m, a, w), num(m, b, w));
    match node.op {
        Op::Const(v) => match node.kind {
            Kind::Flag => format!("'{}'", v & 1),
            _ => format!("signed'({})", bits(v, w)),
        },
        Op::Input(k) => {
            let p = &d.inputs[k as usize];
            cast(&id(&p.name), port_ty(p.kind), ty)
        }
        Op::InElem(a, e) => {
            let p = &d.arrays[a as usize];
            cast(
                &format!("{}({e})", id(&format!("{}__memory", p.name))),
                port_ty(p.kind),
                ty,
            )
        }
        Op::Reg(r) => {
            let reg = &m.regs[r as usize];
            cast(&id(&reg.name), node_ty(reg.kind), ty)
        }
        Op::MemData(k) => {
            let mem = &m.mems[k as usize];
            cast(&id(&format!("{}_q", mem_name(d, k))), port_ty(mem.kind), ty)
        }
        Op::Add(a, b) => both(a, b, "+"),
        Op::Sub(a, b) => both(a, b, "-"),
        Op::Mul(a, b) => format!(
            "ext({} * {}, {w})",
            num(m, a, width(m, a)),
            num(m, b, width(m, b))
        ),
        Op::Quot(a, b) | Op::Rem(a, b) => {
            let wide = width(m, a).max(width(m, b)).max(w);
            let f = if matches!(node.op, Op::Quot(..)) {
                "quot"
            } else {
                "remainder"
            };
            format!("{f}({}, {}, {w})", num(m, a, wide), num(m, b, wide))
        }
        Op::Shr(a, k) => {
            let wide = width(m, a).max(w);
            format!("ext(shift_right({}, {k}), {w})", num(m, a, wide))
        }
        Op::Low(a, k) | Op::Wrap(a, k) => format!("low({}, {k}, {w})", num(m, a, width(m, a))),
        Op::Cmp(c, a, b) => {
            let sym = match c {
                Cmp::Eq => "=",
                Cmp::Ne => "/=",
                Cmp::Lt => "<",
                Cmp::Le => "<=",
                Cmp::Gt => ">",
                Cmp::Ge => ">=",
            };
            let (ta, tb) = (kind_of(m, a), kind_of(m, b));
            if ta == Ty::Flag && tb == Ty::Flag {
                format!("'1' when node{a} {sym} node{b} else '0'")
            } else {
                let wa = width(m, a).max(2);
                let wb = width(m, b).max(2);
                format!(
                    "'1' when {} {sym} {} else '0'",
                    num(m, a, wa),
                    num(m, b, wb)
                )
            }
        }
        Op::And(a, b) => format!(
            "{} and {}",
            node_as(m, a, Ty::Flag),
            node_as(m, b, Ty::Flag)
        ),
        Op::Or(a, b) => format!("{} or {}", node_as(m, a, Ty::Flag), node_as(m, b, Ty::Flag)),
        Op::Xor(a, b) => format!(
            "{} xor {}",
            node_as(m, a, Ty::Flag),
            node_as(m, b, Ty::Flag)
        ),
        Op::Not(a) => format!("not {}", node_as(m, a, Ty::Flag)),
        Op::Mux(c, a, b) => format!(
            "{} when {} = '1' else {}",
            node_as(m, a, ty),
            node_as(m, c, Ty::Flag),
            node_as(m, b, ty)
        ),
        Op::Narrow(a) => node_as(m, a, ty),
        Op::BitAnd(a, b) => both(a, b, "and"),
        Op::BitOr(a, b) => both(a, b, "or"),
        Op::BitXor(a, b) => both(a, b, "xor"),
        Op::BitNot(a, k) => format!("low(not {}, {k}, {w})", num(m, a, width(m, a))),
        Op::Shl(a, s, k) => {
            let wide = width(m, a).max(k + 1).max(w);
            format!("low(shift_left({}, {s}), {k}, {w})", num(m, a, wide))
        }
    }
}

/// The helpers every module uses, in its architecture.
pub const HELPERS: &str =
    "    -- A value at w bits, as Verilog assigns it: sign-extended, or its low bits.
    function ext(x : signed; w : natural) return signed is
        variable t : signed(x'length - 1 downto 0) := x;
        variable r : signed(w - 1 downto 0);
    begin
        for i in 0 to w - 1 loop
            if i < x'length then
                r(i) := t(i);
            else
                r(i) := t(x'length - 1);
            end if;
        end loop;
        return r;
    end function;
    -- The low k bits of x (sign-extended past its width), as a value of w bits.
    function low(x : signed; k : natural; w : natural) return signed is
        variable t : signed(x'length - 1 downto 0) := x;
        variable r : signed(w - 1 downto 0) := (others => '0');
    begin
        for i in 0 to w - 1 loop
            if i < k then
                if i < x'length then
                    r(i) := t(i);
                else
                    r(i) := t(x'length - 1);
                end if;
            end if;
        end loop;
        return r;
    end function;
    -- Division rounding toward zero; 0 for a divisor of 0, a path the fault throws away.
    function quot(a : signed; b : signed; w : natural) return signed is
    begin
        if b = 0 then
            return ext(signed'(\"0\"), w);
        end if;
        return ext(a / b, w);
    end function;
    -- The remainder, with the dividend's sign; 0 for a divisor of 0.
    function remainder(a : signed; b : signed; w : natural) return signed is
    begin
        if b = 0 then
            return ext(signed'(\"0\"), w);
        end if;
        return ext(a rem b, w);
    end function;
    function bit0(x : signed) return std_logic is
        variable t : signed(x'length - 1 downto 0) := x;
    begin
        return t(0);
    end function;
";

fn needed(d: &Design, roots: &[N]) -> Vec<bool> {
    let g = &d.machine.graph;
    let mut need = vec![false; g.nodes.len()];
    let mut stack: Vec<N> = roots.to_vec();
    while let Some(n) = stack.pop() {
        if need[n as usize] {
            continue;
        }
        need[n as usize] = true;
        let ops: Vec<N> = match g.op(n) {
            Op::Const(_) | Op::Input(_) | Op::Reg(_) | Op::InElem(..) | Op::MemData(_) => vec![],
            Op::Add(a, b)
            | Op::Sub(a, b)
            | Op::Mul(a, b)
            | Op::Quot(a, b)
            | Op::Rem(a, b)
            | Op::Cmp(_, a, b)
            | Op::And(a, b)
            | Op::Or(a, b)
            | Op::Xor(a, b)
            | Op::BitAnd(a, b)
            | Op::BitOr(a, b)
            | Op::BitXor(a, b) => vec![a, b],
            Op::Shr(a, _)
            | Op::Low(a, _)
            | Op::Not(a)
            | Op::Narrow(a)
            | Op::BitNot(a, _)
            | Op::Shl(a, _, _)
            | Op::Wrap(a, _) => vec![a],
            Op::Mux(c, a, b) => vec![c, a, b],
        };
        stack.extend(ops);
    }
    need
}

fn seg_roots(s: &Seg, out: &mut Vec<N>) {
    out.extend(s.next.iter().map(|(c, _)| *c));
    out.extend(s.updates.iter().map(|(_, n)| *n));
    out.extend([s.done, s.fault]);
    out.extend(s.result.iter());
    out.extend(s.reads.iter().map(|(_, a)| *a));
    for (_, we, a, d) in &s.mem_writes {
        out.extend([*we, *a, *d]);
    }
    for (_, en, d) in &s.events {
        out.extend([*en, *d]);
    }
}

/// A task step's outputs for its publications and sends (design notes
/// 13.12): each flag set in the cycle the job makes one, with its value.
fn events(d: &Design, v: &mut String) {
    let m = &d.machine;
    if m.events.is_empty() {
        return;
    }
    let names: Vec<(String, String, Ty)> = m
        .events
        .iter()
        .map(|e| {
            let (f, data) = super::system::event_names(&d.conn_names[e.conn as usize], e);
            (id(&f), id(&data), port_ty(e.kind))
        })
        .collect();
    let seg_events = |s: &Seg, indent: &str| -> String {
        let mut t = String::new();
        for (port, en, data) in &s.events {
            let (f, dn, ty) = &names[*port as usize];
            let _ = writeln!(t, "{indent}{f} <= {};", node_as(m, *en, Ty::Flag));
            let _ = writeln!(t, "{indent}{dn} <= {};", node_as(m, *data, *ty));
        }
        t
    };
    let _ = writeln!(v, "    process (all) begin");
    for (f, dn, ty) in &names {
        let _ = writeln!(v, "        {f} <= '0';");
        let _ = writeln!(v, "        {dn} <= {};", ty.zero());
    }
    if d.sequential() {
        let _ = writeln!(v, "        case state is");
        let _ = writeln!(v, "            when STATE_IDLE =>");
        let _ = writeln!(v, "                if {} = '1' then", id("start__flag"));
        let _ = write!(v, "{}", seg_events(&m.entry, "                    "));
        let _ = writeln!(v, "                end if;");
        for (sname, s) in &m.states {
            let text = seg_events(s, "                ");
            if !text.is_empty() {
                let _ = writeln!(v, "            when {} =>", id(sname));
                let _ = write!(v, "{text}");
            }
        }
        let _ = writeln!(v, "            when others => null;");
        let _ = writeln!(v, "        end case;");
    } else {
        let _ = write!(v, "{}", seg_events(&m.entry, "        "));
    }
    let _ = writeln!(v, "    end process;");
}

/// The result's single values: the outputs, or an array result's
/// registers, one an element.
fn result_ports(d: &Design) -> Vec<Port> {
    match &d.result_array {
        Some(a) if a.ram => Vec::new(),
        Some(a) => (0..a.len())
            .map(|k| Port {
                name: format!("{}__result_e{k}", a.name),
                kind: a.kind,
            })
            .collect(),
        None => d.outputs.clone(),
    }
}

/// An array port's memory type and signal declarations.
fn memory_decl(v: &mut String, name: &str, elem: Ty, len: usize) {
    let _ = writeln!(
        v,
        "    type {} is array (0 to {}) of {};",
        id(&format!("{name}_type")),
        len - 1,
        elem.text()
    );
    let _ = writeln!(
        v,
        "    signal {} : {};",
        id(name),
        id(&format!("{name}_type"))
    );
}

/// Each block RAM's ports, driven by the state's segment (or, while
/// idle, by the parameter's load port and the result's read address),
/// and its process: a synchronous write and a registered read, so a
/// synthesis tool infers block RAM.
fn memories(d: &Design, v: &mut String) {
    let m = &d.machine;
    let seq = d.sequential();
    for (k, mem) in m.mems.iter().enumerate() {
        let k = k as u32;
        let name = mem_name(d, k);
        let elem = port_ty(mem.kind);
        let a = mem.address_width();
        let (we, waddr, raddr, wdata, q) = (
            id(&format!("{name}_we")),
            id(&format!("{name}_waddr")),
            id(&format!("{name}_raddr")),
            id(&format!("{name}_wdata")),
            id(&format!("{name}_q")),
        );
        let seg_ports = |s: &Seg, indent: &str| -> String {
            let mut t = String::new();
            for (mm, addr) in &s.reads {
                if *mm == k {
                    let _ = writeln!(t, "{indent}{raddr} <= {};", node_as(m, *addr, Ty::U(a)));
                }
            }
            for (mm, en, addr, data) in &s.mem_writes {
                if *mm == k {
                    let _ = writeln!(t, "{indent}{we} <= {};", node_as(m, *en, Ty::Flag));
                    let _ = writeln!(t, "{indent}{waddr} <= {};", node_as(m, *addr, Ty::U(a)));
                    let _ = writeln!(t, "{indent}{wdata} <= {};", node_as(m, *data, elem));
                }
            }
            t
        };
        let mut idle = String::new();
        if let Some(pi) = mem.param {
            let pn = &d.arrays[pi as usize].name;
            let _ = writeln!(idle, "{we} <= {};", id(&format!("{pn}__write__flag")));
            let _ = writeln!(idle, "{waddr} <= {};", id(&format!("{pn}__address")));
            let _ = writeln!(idle, "{wdata} <= {};", id(&format!("{pn}__data")));
        }
        if m.result_mem == Some(k) {
            if let Some(r) = &d.result_array {
                let _ = writeln!(idle, "{raddr} <= {};", id(&format!("{}__address", r.name)));
            }
        }
        let indent =
            |t: &str, by: &str| -> String { t.lines().map(|l| format!("{by}{l}\n")).collect() };
        let _ = writeln!(v, "    process (all) begin");
        let _ = writeln!(v, "        {we} <= '0';");
        let _ = writeln!(v, "        {waddr} <= (others => '0');");
        let _ = writeln!(v, "        {raddr} <= (others => '0');");
        let _ = writeln!(v, "        {wdata} <= {};", elem.zero());
        if seq {
            let _ = writeln!(v, "        case state is");
            let _ = writeln!(v, "            when STATE_IDLE =>");
            let _ = writeln!(v, "                if {} = '1' then", id("start__flag"));
            let _ = write!(v, "{}", seg_ports(&m.entry, "                    "));
            let _ = writeln!(v, "                else");
            let _ = write!(v, "{}", indent(&idle, "                    "));
            let _ = writeln!(v, "                end if;");
            for (sname, s) in &m.states {
                let text = seg_ports(s, "                ");
                if !text.is_empty() {
                    let _ = writeln!(v, "            when {} =>", id(sname));
                    let _ = write!(v, "{text}");
                }
            }
            let _ = writeln!(v, "            when others => null;");
            let _ = writeln!(v, "        end case;");
        } else {
            let _ = write!(v, "{}", indent(&idle, "        "));
        }
        let _ = writeln!(v, "    end process;");
        let _ = writeln!(v, "    process (clock) begin");
        let _ = writeln!(v, "        if rising_edge(clock) then");
        let _ = writeln!(
            v,
            "            if {we} = '1' and to_integer({waddr}) < {} then",
            mem.len()
        );
        let _ = writeln!(
            v,
            "                {}(to_integer({waddr})) <= {wdata};",
            id(&name)
        );
        let _ = writeln!(v, "            end if;");
        let _ = writeln!(v, "            if to_integer({raddr}) < {} then", mem.len());
        let _ = writeln!(
            v,
            "                {q} <= {}(to_integer({raddr}));",
            id(&name)
        );
        let _ = writeln!(v, "            end if;");
        let _ = writeln!(v, "        end if;");
        let _ = writeln!(v, "    end process;");
    }
}

pub fn write(d: &Design) -> String {
    let m = &d.machine;
    let g = &m.graph;
    let seq = d.sequential();
    let clocked = d.clocked();
    let has_fault = !m.checks.is_empty();
    let results = result_ports(d);
    let mut v = String::new();
    let _ = writeln!(
        v,
        "-- Generated by `lane fpga --vhdl` from `{}`, function `{}` (design notes 13.12).",
        d.file, d.top
    );
    let _ = writeln!(
        v,
        "-- VHDL-2008, synthesizable. Do not edit. Lane's names are extended identifiers (LN-2060)."
    );
    if seq {
        let _ = writeln!(
            v,
            "-- Sequential: set `start__flag` for one cycle with the inputs; `done__flag` is set for one"
        );
        let _ = writeln!(
            v,
            "-- cycle when the result is ready, and the result holds until the next `done__flag`."
        );
        let _ = writeln!(
            v,
            "-- {} state(s) besides idle: one clock cycle for each pass of a loop.",
            m.states.len()
        );
    } else {
        let _ = writeln!(v, "-- Combinational: the result follows the inputs.");
    }
    for a in &d.arrays {
        let _ = writeln!(
            v,
            "-- Array parameter `{0}`, {1} element(s): load it before `start__flag`, one element a",
            a.name,
            a.len()
        );
        let _ = writeln!(
            v,
            "-- clock cycle: `{0}__address`, `{0}__data`, and `{0}__write__flag` set (ignored while busy).",
            a.name
        );
    }
    if let Some(a) = &d.result_array {
        if a.ram {
            let _ = writeln!(
                v,
                "-- Array result `{0}`, {1} element(s), in block RAM: set `{0}__address`, and `{0}__data` gives",
                a.name,
                a.len()
            );
            let _ = writeln!(v, "-- that element one clock cycle later (while idle).");
        } else {
            let _ = writeln!(
                v,
                "-- Array result `{0}`, {1} element(s): set `{0}__address`, read `{0}__data` (it follows the address).",
                a.name,
                a.len()
            );
        }
    }
    for (k, mem) in m.mems.iter().enumerate() {
        let _ = writeln!(
            v,
            "-- Block RAM `{}`: {} element(s) (arrays of {} or more are block RAM; a read takes a cycle).",
            mem_name(d, k as u32),
            mem.len(),
            d.ram_from
        );
    }
    for u in &m.unrolled {
        let _ = writeln!(v, "-- Unrolled (asked with --unroll): {u}.");
    }
    for s in &m.serial {
        let _ = writeln!(
            v,
            "-- Divider of one bit a cycle (asked with --divider serial): {s}."
        );
    }
    let _ = writeln!(v, "-- {}", d.estimate());
    for t in &d.timing {
        let _ = writeln!(v, "-- {t}");
    }
    if has_fault {
        let _ = writeln!(
            v,
            "-- `fault__flag` is set when a kept run-time check fails{}; the result is then 0.",
            if seq {
                " (and stays set until reset; the computation stops)"
            } else {
                ""
            }
        );
        for c in &m.checks {
            let _ = writeln!(v, "--   checked: {c}");
        }
    } else {
        let _ = writeln!(
            v,
            "-- No run-time check remains, so the module has no fault output."
        );
    }
    let _ = writeln!(v, "library ieee;");
    let _ = writeln!(v, "use ieee.std_logic_1164.all;");
    let _ = writeln!(v, "use ieee.numeric_std.all;");
    let top = id(&d.top);
    let _ = writeln!(v, "entity {top} is");
    let _ = writeln!(v, "    port (");
    let mut ports = Vec::new();
    if clocked {
        ports.push("        clock : in std_logic".to_string());
    }
    if seq {
        ports.push(format!("        {} : in std_logic", id("reset__flag")));
        ports.push(format!("        {} : in std_logic", id("start__flag")));
    }
    for p in &d.inputs {
        ports.push(format!(
            "        {} : in {}",
            id(&p.name),
            port_ty(p.kind).text()
        ));
    }
    for a in &d.arrays {
        ports.push(format!(
            "        {} : in {}",
            id(&format!("{}__address", a.name)),
            Ty::U(a.address_width()).text()
        ));
        ports.push(format!(
            "        {} : in {}",
            id(&format!("{}__data", a.name)),
            port_ty(a.kind).text()
        ));
        ports.push(format!(
            "        {} : in std_logic",
            id(&format!("{}__write__flag", a.name))
        ));
    }
    if let Some(a) = &d.result_array {
        ports.push(format!(
            "        {} : in {}",
            id(&format!("{}__address", a.name)),
            Ty::U(a.address_width()).text()
        ));
        ports.push(format!(
            "        {} : out {}",
            id(&format!("{}__data", a.name)),
            port_ty(a.kind).text()
        ));
    }
    for o in &d.outputs {
        ports.push(format!(
            "        {} : out {}",
            id(&o.name),
            port_ty(o.kind).text()
        ));
    }
    for e in &m.events {
        let (f, data) = super::system::event_names(&d.conn_names[e.conn as usize], e);
        ports.push(format!("        {} : out std_logic", id(&f)));
        ports.push(format!(
            "        {} : out {}",
            id(&data),
            port_ty(e.kind).text()
        ));
    }
    if seq {
        ports.push(format!("        {} : out std_logic", id("busy__flag")));
        ports.push(format!("        {} : out std_logic", id("done__flag")));
    }
    if has_fault {
        ports.push(format!("        {} : out std_logic", id("fault__flag")));
    }
    let _ = writeln!(v, "{}\n    );", ports.join(";\n"));
    let _ = writeln!(v, "end entity;");
    let _ = writeln!(v, "architecture rtl of {top} is");
    let _ = write!(v, "{HELPERS}");
    if seq {
        let names: Vec<String> = std::iter::once("STATE_IDLE")
            .chain(m.states.iter().map(|(n, _)| n.as_str()))
            .map(id)
            .collect();
        let _ = writeln!(v, "    type state_type is ({});", names.join(", "));
        let _ = writeln!(v, "    signal state : state_type;");
        // The flags the module would read back from its own ports.
        let _ = writeln!(v, "    signal done_reg : std_logic;");
        if has_fault {
            let _ = writeln!(v, "    signal fault_reg : std_logic;");
        }
    }
    for a in d.arrays.iter().filter(|a| !a.ram) {
        memory_decl(
            &mut v,
            &format!("{}__memory", a.name),
            port_ty(a.kind),
            a.len(),
        );
    }
    for (k, mem) in m.mems.iter().enumerate() {
        let name = mem_name(d, k as u32);
        let elem = port_ty(mem.kind);
        let a = mem.address_width();
        memory_decl(&mut v, &name, elem, mem.len());
        let _ = writeln!(
            v,
            "    signal {} : {};",
            id(&format!("{name}_q")),
            elem.text()
        );
        let _ = writeln!(v, "    signal {} : std_logic;", id(&format!("{name}_we")));
        let _ = writeln!(
            v,
            "    signal {} : {};",
            id(&format!("{name}_waddr")),
            Ty::U(a).text()
        );
        let _ = writeln!(
            v,
            "    signal {} : {};",
            id(&format!("{name}_raddr")),
            Ty::U(a).text()
        );
        let _ = writeln!(
            v,
            "    signal {} : {};",
            id(&format!("{name}_wdata")),
            elem.text()
        );
    }
    let mut roots = Vec::new();
    if seq {
        seg_roots(&m.entry, &mut roots);
    } else {
        roots.extend(m.entry.result.iter());
        if has_fault {
            roots.push(m.entry.fault);
        }
        for (_, en, data) in &m.entry.events {
            roots.extend([*en, *data]);
        }
    }
    for (_, s) in &m.states {
        seg_roots(s, &mut roots);
    }
    let need = needed(d, &roots);
    let mut used_regs = vec![false; m.regs.len()];
    for (k, node) in g.nodes.iter().enumerate() {
        if let (true, Op::Reg(r)) = (need[k], node.op) {
            used_regs[r as usize] = true;
        }
    }
    for s in std::iter::once(&m.entry).chain(m.states.iter().map(|(_, s)| s)) {
        for (r, _) in &s.updates {
            used_regs[*r as usize] = true;
        }
    }
    for (k, r) in m.regs.iter().enumerate() {
        if used_regs[k] {
            let _ = writeln!(
                v,
                "    signal {} : {};",
                id(&r.name),
                node_ty(r.kind).text()
            );
        }
    }
    if seq {
        if let Some(a) = d.result_array.as_ref().filter(|a| !a.ram) {
            for p in &results {
                let _ = writeln!(
                    v,
                    "    signal {} : {};",
                    id(&p.name),
                    port_ty(a.kind).text()
                );
            }
        }
    }
    for (k, node) in g.nodes.iter().enumerate() {
        if need[k] {
            let _ = writeln!(v, "    signal node{k} : {};", node_ty(node.kind).text());
        }
    }
    let _ = writeln!(v, "begin");
    for (k, _) in g.nodes.iter().enumerate() {
        if need[k] {
            let _ = writeln!(v, "    node{k} <= {};", expr(d, m, k as N));
        }
    }
    // Each array parameter's memory, loaded through its port while idle.
    for a in d.arrays.iter().filter(|a| !a.ram) {
        let mem = id(&format!("{}__memory", a.name));
        let addr = id(&format!("{}__address", a.name));
        let idle = if seq { " and state = STATE_IDLE" } else { "" };
        let _ = writeln!(v, "    process (clock) begin");
        let _ = writeln!(v, "        if rising_edge(clock) then");
        let _ = writeln!(
            v,
            "            if {} = '1'{idle} and to_integer({addr}) < {} then",
            id(&format!("{}__write__flag", a.name)),
            a.len()
        );
        let _ = writeln!(
            v,
            "                {mem}(to_integer({addr})) <= {};",
            id(&format!("{}__data", a.name))
        );
        let _ = writeln!(v, "            end if;");
        let _ = writeln!(v, "        end if;");
        let _ = writeln!(v, "    end process;");
    }
    memories(d, &mut v);
    events(d, &mut v);
    if let (Some(a), Some(k)) = (&d.result_array, m.result_mem) {
        let mem = &m.mems[k as usize];
        let to = port_ty(a.kind);
        let q = cast(&id(&format!("{}_q", mem_name(d, k))), port_ty(mem.kind), to);
        if has_fault {
            let fault = if seq {
                "fault_reg".to_string()
            } else {
                format!("node{}", m.entry.fault)
            };
            let _ = writeln!(
                v,
                "    {} <= {} when {fault} = '1' else {q};",
                id(&format!("{}__data", a.name)),
                to.zero()
            );
        } else {
            let _ = writeln!(v, "    {} <= {q};", id(&format!("{}__data", a.name)));
        }
    }
    // Reads an array result: each address's statements, given the data
    // port's name.
    let array_read = |v: &mut String, a: &ArrayPort, value: &dyn Fn(usize, &str) -> String| {
        let data = id(&format!("{}__data", a.name));
        let _ = writeln!(v, "    process (all) begin");
        let _ = writeln!(
            v,
            "        case to_integer({}) is",
            id(&format!("{}__address", a.name))
        );
        for k in 0..a.len() {
            let _ = writeln!(v, "            when {k} => {}", value(k, &data));
        }
        let _ = writeln!(
            v,
            "            when others => {data} <= {};",
            port_ty(a.kind).zero()
        );
        let _ = writeln!(v, "        end case;");
        let _ = writeln!(v, "    end process;");
    };
    if !seq {
        let s = &m.entry;
        let bits = |k: usize| -> String {
            let to = port_ty(results[k].kind);
            match s.result.get(k) {
                Some(n) => node_as(m, *n, to),
                None => to.zero().to_string(),
            }
        };
        let value = |k: usize| -> String {
            if has_fault {
                let zero = port_ty(results[k].kind).zero();
                format!("{zero} when node{} = '1' else {}", s.fault, bits(k))
            } else {
                bits(k)
            }
        };
        if has_fault {
            let _ = writeln!(v, "    {} <= node{};", id("fault__flag"), s.fault);
        }
        match &d.result_array {
            Some(a) => array_read(&mut v, a, &|k, data| {
                if has_fault {
                    format!(
                        "if node{} = '1' then {data} <= {}; else {data} <= {}; end if;",
                        s.fault,
                        port_ty(a.kind).zero(),
                        bits(k)
                    )
                } else {
                    format!("{data} <= {};", bits(k))
                }
            }),
            None => {
                for (k, o) in d.outputs.iter().enumerate() {
                    let _ = writeln!(v, "    {} <= {};", id(&o.name), value(k));
                }
            }
        }
        let _ = writeln!(v, "end architecture;");
        return v;
    }
    let _ = writeln!(
        v,
        "    {} <= '1' when state /= STATE_IDLE else '0';",
        id("busy__flag")
    );
    let _ = writeln!(v, "    {} <= done_reg;", id("done__flag"));
    if has_fault {
        let _ = writeln!(v, "    {} <= fault_reg;", id("fault__flag"));
    }
    if let Some(a) = d.result_array.as_ref().filter(|a| !a.ram) {
        array_read(&mut v, a, &|k, data| {
            format!("{data} <= {};", id(&results[k].name))
        });
    }
    let zeros = |indent: &str| -> String {
        let mut t = String::new();
        for p in &results {
            let _ = writeln!(t, "{indent}{} <= {};", id(&p.name), port_ty(p.kind).zero());
        }
        t
    };
    let _ = writeln!(v, "    process (clock) begin");
    let _ = writeln!(v, "        if rising_edge(clock) then");
    let _ = writeln!(v, "            if {} = '1' then", id("reset__flag"));
    let _ = writeln!(v, "                state <= STATE_IDLE;");
    let _ = writeln!(v, "                done_reg <= '0';");
    if has_fault {
        let _ = writeln!(v, "                fault_reg <= '0';");
    }
    let _ = write!(v, "{}", zeros("                "));
    let _ = writeln!(v, "            else");
    let _ = writeln!(v, "                done_reg <= '0';");
    let _ = writeln!(v, "                case state is");
    let seg_text = |s: &Seg, indent: &str| -> String {
        // Each branch: its condition (none for the last) and its body.
        let mut branches: Vec<(Option<N>, String)> = Vec::new();
        let inner = format!("{indent}    ");
        if has_fault && g.konst(s.fault) != Some(0) {
            let mut b = String::new();
            let _ = writeln!(b, "{inner}state <= STATE_IDLE;");
            let _ = writeln!(b, "{inner}done_reg <= '1';");
            let _ = writeln!(b, "{inner}fault_reg <= '1';");
            b.push_str(&zeros(&inner));
            branches.push((Some(s.fault), b));
        }
        let has_next = !s.next.is_empty();
        if g.konst(s.done) != Some(0) {
            let cond = if has_next || g.konst(s.done) != Some(1) {
                Some(s.done)
            } else {
                None
            };
            let mut b = String::new();
            let _ = writeln!(b, "{inner}state <= STATE_IDLE;");
            let _ = writeln!(b, "{inner}done_reg <= '1';");
            for (k, p) in results.iter().enumerate() {
                let to = port_ty(p.kind);
                let value = match s.result.get(k) {
                    Some(n) => node_as(m, *n, to),
                    None => to.zero().to_string(),
                };
                let _ = writeln!(b, "{inner}{} <= {value};", id(&p.name));
            }
            branches.push((cond, b));
        }
        if has_next {
            let mut b = String::new();
            let (last, rest) = s.next.split_last().unwrap();
            if rest.is_empty() {
                let _ = writeln!(b, "{inner}state <= {};", id(&m.states[last.1].0));
            } else {
                for (j, (c, k)) in rest.iter().enumerate() {
                    let kw = if j == 0 { "if" } else { "elsif" };
                    let _ = writeln!(b, "{inner}{kw} node{c} = '1' then");
                    let _ = writeln!(b, "{inner}    state <= {};", id(&m.states[*k].0));
                }
                let _ = writeln!(b, "{inner}else");
                let _ = writeln!(b, "{inner}    state <= {};", id(&m.states[last.1].0));
                let _ = writeln!(b, "{inner}end if;");
            }
            for (r, n) in &s.updates {
                let reg = &m.regs[*r as usize];
                let _ = writeln!(
                    b,
                    "{inner}{} <= {};",
                    id(&reg.name),
                    node_as(m, *n, node_ty(reg.kind))
                );
            }
            branches.push((None, b));
        } else if branches.is_empty() {
            branches.push((None, format!("{inner}state <= STATE_IDLE;\n")));
        }
        let mut t = String::new();
        let mut opened = false;
        for (cond, body) in branches {
            match cond {
                Some(c) => {
                    let kw = if opened { "elsif" } else { "if" };
                    let _ = writeln!(t, "{indent}{kw} node{c} = '1' then");
                    t.push_str(&body);
                    opened = true;
                }
                None => {
                    if opened {
                        let _ = writeln!(t, "{indent}else");
                        t.push_str(&body);
                    } else {
                        // Not inside an `if`: the body's own indent is one too deep.
                        for l in body.lines() {
                            let _ = writeln!(t, "{}", l.strip_prefix("    ").unwrap_or(l));
                        }
                    }
                    break;
                }
            }
        }
        if opened {
            let _ = writeln!(t, "{indent}end if;");
        }
        t
    };
    let _ = writeln!(v, "                    when STATE_IDLE =>");
    let _ = writeln!(
        v,
        "                        if {} = '1' then",
        id("start__flag")
    );
    let _ = write!(v, "{}", seg_text(&m.entry, "                            "));
    let _ = writeln!(v, "                        end if;");
    for (name, s) in &m.states {
        let _ = writeln!(v, "                    when {} =>", id(name));
        let _ = write!(v, "{}", seg_text(s, "                        "));
    }
    let _ = writeln!(v, "                end case;");
    let _ = writeln!(v, "            end if;");
    let _ = writeln!(v, "        end if;");
    let _ = writeln!(v, "    end process;");
    let _ = writeln!(v, "end architecture;");
    v
}
