//! Writes a design as synthesizable Verilog-2005 (design notes 13.12).
//!
//! Every node is one `wire`, named `n` and its number, signed at its
//! exact width, and declared after its operands; an expression's width
//! is its result's, so Verilog's rules (operands extended to the wider
//! of them and the result, signed when all are) compute the exact value.
//! Ports are at their exact widths: unsigned where the range starts at 0
//! or above (`range 0 .. 120` is `[6:0]`), signed otherwise.

use std::fmt::Write;

use super::exec::{Machine, Seg};
use super::graph::{Graph, Kind, Op, N};
use super::{ArrayPort, Design, Port};

/// A port's declaration: `[6:0] name` or `signed [7:0] name`.
fn port_range(p: &Port) -> String {
    match p.kind {
        Kind::Flag => String::new(),
        Kind::Num(lo, hi) => {
            if lo >= 0 {
                let w = super::graph::unsigned_width(hi);
                format!("[{}:0] ", w - 1)
            } else {
                format!("signed [{}:0] ", p.kind.width() - 1)
            }
        }
    }
}

fn port_width(p: &Port) -> u32 {
    match p.kind {
        Kind::Flag => 1,
        Kind::Num(lo, hi) if lo >= 0 => super::graph::unsigned_width(hi),
        k => k.width(),
    }
}

fn decl(kind: Kind) -> String {
    match kind {
        Kind::Flag => "wire".to_string(),
        k => format!("wire signed [{}:0]", k.width() - 1),
    }
}

fn literal(kind: Kind, v: i128) -> String {
    match kind {
        Kind::Flag => format!("1'b{}", v & 1),
        k => {
            let w = k.width();
            let bits = if w >= 128 {
                v as u128
            } else {
                (v as u128) & ((1u128 << w) - 1)
            };
            format!("$signed({w}'h{bits:x})")
        }
    }
}

fn mask(k: u32) -> String {
    format!("$signed({{1'b0, {{{k}{{1'b1}}}}}})")
}

/// The nodes the outputs need, in order (operands first).
fn needed(g: &Graph, roots: &[N]) -> Vec<bool> {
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

fn expr(d: &Design, m: &Machine, n: N) -> String {
    let g = &m.graph;
    let node = &g.nodes[n as usize];
    let w = node.kind.width();
    match node.op {
        Op::Const(v) => literal(node.kind, v),
        Op::Input(k) => {
            let p = &d.inputs[k as usize];
            match p.kind {
                Kind::Num(lo, _) if lo >= 0 => format!("$signed({{1'b0, {}}})", p.name),
                _ => p.name.clone(),
            }
        }
        Op::InElem(a, e) => {
            let p = &d.arrays[a as usize];
            match p.kind {
                Kind::Num(lo, _) if lo >= 0 => {
                    format!("$signed({{1'b0, {}__memory[{e}]}})", p.name)
                }
                _ => format!("{}__memory[{e}]", p.name),
            }
        }
        Op::Reg(r) => m.regs[r as usize].name.clone(),
        Op::MemData(k) => {
            let mem = &m.mems[k as usize];
            match mem.kind {
                Kind::Num(lo, _) if lo >= 0 => {
                    format!("$signed({{1'b0, {}_q}})", mem_name(d, k))
                }
                _ => format!("{}_q", mem_name(d, k)),
            }
        }
        Op::Add(a, b) => format!("n{a} + n{b}"),
        Op::Sub(a, b) => format!("n{a} - n{b}"),
        Op::Mul(a, b) => format!("n{a} * n{b}"),
        Op::Quot(a, b) => format!("n{a} / n{b}"),
        Op::Rem(a, b) => format!("n{a} % n{b}"),
        Op::Shr(a, k) => format!("n{a} >>> {k}"),
        Op::Low(a, k) => format!("n{a} & {}", mask(k)),
        Op::Cmp(c, a, b) => format!("n{a} {} n{b}", c.symbol()),
        Op::And(a, b) => format!("n{a} & n{b}"),
        Op::Or(a, b) => format!("n{a} | n{b}"),
        Op::Xor(a, b) => format!("n{a} ^ n{b}"),
        Op::Not(a) => format!("~n{a}"),
        Op::Mux(c, a, b) => format!("n{c} ? n{a} : n{b}"),
        Op::Narrow(a) => {
            if g.kind(a).width() > w {
                format!("n{a}[{}:0]", w - 1)
            } else {
                format!("n{a}")
            }
        }
        Op::BitAnd(a, b) => format!("n{a} & n{b}"),
        Op::BitOr(a, b) => format!("n{a} | n{b}"),
        Op::BitXor(a, b) => format!("n{a} ^ n{b}"),
        Op::BitNot(a, k) => format!("~n{a} & {}", mask(k)),
        Op::Shl(a, s, k) => format!("(n{a} <<< {s}) & {}", mask(k)),
        Op::Wrap(a, k) => format!("n{a} & {}", mask(k)),
    }
}

/// The port value from a node: its low bits.
fn out_bits(m: &Machine, p: &Port, n: N) -> String {
    let w = port_width(p);
    match m.graph.op(n) {
        Op::Const(v) => {
            let bits = (v as u128)
                & (if w >= 128 {
                    u128::MAX
                } else {
                    (1u128 << w) - 1
                });
            format!("{w}'h{bits:x}")
        }
        _ => {
            if m.graph.kind(n).width() > w {
                format!("n{n}[{}:0]", w - 1)
            } else {
                format!("n{n}")
            }
        }
    }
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

/// A step's outputs for its publications and sends (design notes 13.12):
/// each flag set in the cycle the job makes one, with its value.
fn events(d: &Design, v: &mut String) {
    let m = &d.machine;
    if m.events.is_empty() {
        return;
    }
    let names: Vec<(String, String, u32)> = m
        .events
        .iter()
        .map(|e| {
            let conn = &d.conn_names[e.conn as usize];
            let (f, data) = super::system::event_names(conn, e);
            let w = port_width(&Port {
                name: String::new(),
                kind: e.kind,
            });
            (f, data, w)
        })
        .collect();
    let seg_events = |s: &Seg, indent: &str| -> String {
        let mut t = String::new();
        for (port, en, data) in &s.events {
            let (f, dn, w) = &names[*port as usize];
            let _ = writeln!(t, "{indent}{f} = n{en};");
            let _ = writeln!(t, "{indent}{dn} = {};", fit(m, *data, *w));
        }
        t
    };
    let _ = writeln!(v, "    always @(*) begin");
    for (f, dn, w) in &names {
        let _ = writeln!(v, "        {f} = 1'b0;");
        let _ = writeln!(v, "        {dn} = {w}'d0;");
    }
    if d.sequential() {
        let _ = writeln!(v, "        case (state)");
        let _ = writeln!(v, "            STATE_IDLE: if (start__flag) begin");
        let _ = write!(v, "{}", seg_events(&m.entry, "                "));
        let _ = writeln!(v, "            end");
        for (sname, s) in &m.states {
            let text = seg_events(s, "                ");
            if !text.is_empty() {
                let _ = writeln!(v, "            {sname}: begin");
                let _ = write!(v, "{text}");
                let _ = writeln!(v, "            end");
            }
        }
        let _ = writeln!(v, "            default: begin end");
        let _ = writeln!(v, "        endcase");
    } else {
        let _ = write!(v, "{}", seg_events(&m.entry, "        "));
    }
    let _ = writeln!(v, "    end");
}

/// The result's single values as output ports: the outputs, or for an
/// array result one register per element (`<name>__result_e<k>`, read
/// through its port).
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

fn array_port_range(a: &ArrayPort) -> String {
    port_range(&Port {
        name: String::new(),
        kind: a.kind,
    })
}

/// A block RAM's name in the Verilog: a parameter's memory is named
/// after the parameter.
fn mem_name(d: &Design, k: u32) -> String {
    let mem = &d.machine.mems[k as usize];
    match mem.param {
        Some(p) => format!("{}__memory", d.arrays[p as usize].name),
        None => mem.name.clone(),
    }
}

/// A node's value at `w` bits: its low bits when it is wider.
fn fit(m: &Machine, n: N, w: u32) -> String {
    if m.graph.kind(n).width() > w {
        format!("n{n}[{}:0]", w - 1)
    } else {
        format!("n{n}")
    }
}

/// Each block RAM: its storage, its read register, and its one write and
/// one read port a cycle, driven by the state's segment (or, while idle,
/// by the parameter's load port and the result's read address). Written
/// so Yosys infers block RAM: a synchronous write and a registered read.
fn memories(d: &Design, v: &mut String) {
    let m = &d.machine;
    let seq = d.sequential();
    for (k, mem) in m.mems.iter().enumerate() {
        let k = k as u32;
        let name = mem_name(d, k);
        let p = Port {
            name: String::new(),
            kind: mem.kind,
        };
        let w = port_width(&p);
        let a = mem.address_width();
        let signed = if matches!(mem.kind, Kind::Num(lo, _) if lo < 0) {
            "signed "
        } else {
            ""
        };
        let _ = writeln!(
            v,
            "    // Block RAM: {} element(s) of {w} bits, one read and one write a cycle.",
            mem.len()
        );
        let _ = writeln!(
            v,
            "    reg {signed}[{}:0] {name} [0:{}];",
            w - 1,
            mem.len() - 1
        );
        let _ = writeln!(v, "    reg {signed}[{}:0] {name}_q;", w - 1);
        let _ = writeln!(v, "    reg {name}_we;");
        let _ = writeln!(v, "    reg [{}:0] {name}_waddr;", a - 1);
        let _ = writeln!(v, "    reg [{}:0] {name}_raddr;", a - 1);
        let _ = writeln!(v, "    reg {signed}[{}:0] {name}_wdata;", w - 1);
        let seg_ports = |s: &Seg, indent: &str| -> String {
            let mut t = String::new();
            for (mm, addr) in &s.reads {
                if *mm == k {
                    let _ = writeln!(t, "{indent}{name}_raddr = {};", fit(m, *addr, a));
                }
            }
            for (mm, we, addr, data) in &s.mem_writes {
                if *mm == k {
                    let _ = writeln!(t, "{indent}{name}_we = n{we};");
                    let _ = writeln!(t, "{indent}{name}_waddr = {};", fit(m, *addr, a));
                    let _ = writeln!(t, "{indent}{name}_wdata = {};", fit(m, *data, w));
                }
            }
            t
        };
        let mut idle = String::new();
        if let Some(pi) = mem.param {
            let pn = &d.arrays[pi as usize].name;
            let _ = writeln!(idle, "                {name}_we = {pn}__write__flag;");
            let _ = writeln!(idle, "                {name}_waddr = {pn}__address;");
            let _ = writeln!(idle, "                {name}_wdata = {pn}__data;");
        }
        if m.result_mem == Some(k) {
            if let Some(r) = &d.result_array {
                let _ = writeln!(idle, "                {name}_raddr = {}__address;", r.name);
            }
        }
        let _ = writeln!(v, "    always @(*) begin");
        let _ = writeln!(v, "        {name}_we = 1'b0;");
        let _ = writeln!(v, "        {name}_waddr = {a}'d0;");
        let _ = writeln!(v, "        {name}_raddr = {a}'d0;");
        let _ = writeln!(v, "        {name}_wdata = {w}'d0;");
        if seq {
            let _ = writeln!(v, "        case (state)");
            let _ = writeln!(v, "            STATE_IDLE: if (start__flag) begin");
            let _ = write!(v, "{}", seg_ports(&m.entry, "                "));
            let _ = writeln!(v, "            end else begin");
            let _ = write!(v, "{idle}");
            let _ = writeln!(v, "            end");
            for (sname, s) in &m.states {
                let text = seg_ports(s, "                ");
                if !text.is_empty() {
                    let _ = writeln!(v, "            {sname}: begin");
                    let _ = write!(v, "{text}");
                    let _ = writeln!(v, "            end");
                }
            }
            let _ = writeln!(v, "            default: begin end");
            let _ = writeln!(v, "        endcase");
        } else {
            let _ = write!(v, "{}", idle.replace("                ", "        "));
        }
        let _ = writeln!(v, "    end");
        let _ = writeln!(v, "    always @(posedge clock) begin");
        let _ = writeln!(
            v,
            "        if ({name}_we) {name}[{name}_waddr] <= {name}_wdata;"
        );
        let _ = writeln!(v, "        {name}_q <= {name}[{name}_raddr];");
        let _ = writeln!(v, "    end");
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
        "// Generated by `lane fpga` from `{}`, function `{}` (design notes 13.12).",
        d.file, d.top
    );
    let _ = writeln!(v, "// Verilog-2005, synthesizable. Do not edit.");
    if seq {
        let _ = writeln!(
            v,
            "// Sequential: set `start__flag` for one cycle with the inputs; `done__flag` is set for one"
        );
        let _ = writeln!(
            v,
            "// cycle when the result is ready, and the result holds until the next `done__flag`."
        );
        let _ = writeln!(
            v,
            "// {} state(s) besides idle: one clock cycle for each pass of a loop.",
            m.states.len()
        );
    } else {
        let _ = writeln!(v, "// Combinational: the result follows the inputs.");
    }
    for a in &d.arrays {
        let _ = writeln!(
            v,
            "// Array parameter `{0}`, {1} element(s): load it before `start__flag`, one element a",
            a.name,
            a.len()
        );
        let _ = writeln!(
            v,
            "// clock cycle: `{0}__address`, `{0}__data`, and `{0}__write__flag` set (ignored while busy).",
            a.name
        );
    }
    if let Some(a) = &d.result_array {
        if a.ram {
            let _ = writeln!(
                v,
                "// Array result `{0}`, {1} element(s), in block RAM: set `{0}__address`, and `{0}__data` gives",
                a.name,
                a.len()
            );
            let _ = writeln!(v, "// that element one clock cycle later (while idle).");
        } else {
            let _ = writeln!(
                v,
                "// Array result `{0}`, {1} element(s): set `{0}__address`, read `{0}__data` (it follows the address).",
                a.name,
                a.len()
            );
        }
    }
    for (k, mem) in m.mems.iter().enumerate() {
        let _ = writeln!(
            v,
            "// Block RAM `{}`: {} element(s) (arrays of {} or more are block RAM; a read takes a cycle).",
            mem_name(d, k as u32),
            mem.len(),
            d.ram_from
        );
    }
    for u in &m.unrolled {
        let _ = writeln!(v, "// Unrolled (asked with --unroll): {u}.");
    }
    for s in &m.serial {
        let _ = writeln!(
            v,
            "// Divider of one bit a cycle (asked with --divider serial): {s}."
        );
    }
    let (levels, at) = d.depth();
    let _ = writeln!(
        v,
        "// Logic depth, estimated: {levels} level(s) at most, {} (a guide to the clock; nextpnr's report is the real one).",
        match at {
            Some(state) => format!("in {state}"),
            None if seq => "in the cycle `start__flag` is set".to_string(),
            None => "from the inputs to the result".to_string(),
        }
    );
    if has_fault {
        let _ = writeln!(
            v,
            "// `fault__flag` is set when a kept run-time check fails{}; the result is then 0.",
            if seq {
                " (and stays set until reset; the computation stops)"
            } else {
                ""
            }
        );
        for c in &m.checks {
            let _ = writeln!(v, "//   checked: {c}");
        }
    } else {
        let _ = writeln!(
            v,
            "// No run-time check remains, so the module has no fault output."
        );
    }
    let _ = writeln!(v, "module {} (", d.top);
    let mut ports = Vec::new();
    if clocked {
        ports.push("    input wire clock".to_string());
    }
    if seq {
        ports.push("    input wire reset__flag".to_string());
        ports.push("    input wire start__flag".to_string());
    }
    for p in &d.inputs {
        ports.push(format!("    input wire {}{}", port_range(p), p.name));
    }
    for a in &d.arrays {
        ports.push(format!(
            "    input wire [{}:0] {}__address",
            a.address_width() - 1,
            a.name
        ));
        ports.push(format!(
            "    input wire {}{}__data",
            array_port_range(a),
            a.name
        ));
        ports.push(format!("    input wire {}__write__flag", a.name));
    }
    if let Some(a) = &d.result_array {
        ports.push(format!(
            "    input wire [{}:0] {}__address",
            a.address_width() - 1,
            a.name
        ));
        ports.push(format!(
            "    output {} {}{}__data",
            if a.ram { "wire" } else { "reg" },
            array_port_range(a),
            a.name
        ));
    }
    let out_kind = if seq { "reg" } else { "wire" };
    for o in &d.outputs {
        ports.push(format!("    output {out_kind} {}{}", port_range(o), o.name));
    }
    for e in &m.events {
        let (f, data) = super::system::event_names(&d.conn_names[e.conn as usize], e);
        ports.push(format!("    output reg {f}"));
        ports.push(format!(
            "    output reg {}{data}",
            port_range(&Port {
                name: String::new(),
                kind: e.kind,
            })
        ));
    }
    if seq {
        ports.push("    output wire busy__flag".to_string());
        ports.push("    output reg done__flag".to_string());
        if has_fault {
            ports.push("    output reg fault__flag".to_string());
        }
    } else if has_fault {
        ports.push("    output wire fault__flag".to_string());
    }
    let _ = writeln!(v, "{}\n);", ports.join(",\n"));
    // States and registers.
    let state_bits = super::graph::unsigned_width(m.states.len() as i128);
    if seq {
        let _ = writeln!(
            v,
            "    localparam [{}:0] STATE_IDLE = {state_bits}'d0;",
            state_bits - 1
        );
        for (k, (name, _)) in m.states.iter().enumerate() {
            let _ = writeln!(
                v,
                "    localparam [{}:0] {name} = {state_bits}'d{};",
                state_bits - 1,
                k + 1
            );
        }
        let _ = writeln!(v, "    reg [{}:0] state;", state_bits - 1);
        let _ = writeln!(v, "    assign busy__flag = state != STATE_IDLE;");
    }
    // Each array parameter's memory, loaded through its port while idle.
    for a in d.arrays.iter().filter(|a| !a.ram) {
        let signed = if matches!(a.kind, Kind::Num(lo, _) if lo < 0) {
            "signed "
        } else {
            ""
        };
        let _ = writeln!(
            v,
            "    reg {signed}{}{}__memory [0:{}];",
            array_port_range(a).replace("signed ", ""),
            a.name,
            a.len() - 1
        );
        let idle = if seq { " && state == STATE_IDLE" } else { "" };
        let _ = writeln!(
            v,
            "    always @(posedge clock) if ({0}__write__flag{idle}) {0}__memory[{0}__address] <= {0}__data;",
            a.name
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
    let need = needed(g, &roots);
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
        if !used_regs[k] {
            continue;
        }
        match r.kind {
            Kind::Flag => {
                let _ = writeln!(v, "    reg {};", r.name);
            }
            kind => {
                let _ = writeln!(v, "    reg signed [{}:0] {};", kind.width() - 1, r.name);
            }
        }
    }
    if seq {
        if let Some(a) = d.result_array.as_ref().filter(|a| !a.ram) {
            for p in &results {
                let _ = writeln!(v, "    reg {}{};", array_port_range(a), p.name);
            }
        }
    }
    for (k, node) in g.nodes.iter().enumerate() {
        if !need[k] {
            continue;
        }
        let _ = writeln!(v, "    {} n{k} = {};", decl(node.kind), expr(d, m, k as N));
    }
    memories(d, &mut v);
    events(d, &mut v);
    if let (Some(a), Some(k)) = (&d.result_array, m.result_mem) {
        let w = port_width(&Port {
            name: String::new(),
            kind: a.kind,
        });
        let fault = if has_fault {
            format!("fault__flag ? {w}'d0 : ")
        } else {
            String::new()
        };
        let _ = writeln!(
            v,
            "    assign {}__data = {fault}{}_q;",
            a.name,
            mem_name(d, k)
        );
    }
    if !seq {
        let s = &m.entry;
        let value = |k: usize| -> String {
            let p = &results[k];
            let bits = match s.result.get(k) {
                Some(n) => out_bits(m, p, *n),
                None => format!("{}'d0", port_width(p)),
            };
            if has_fault {
                // A signed zero, so a narrower signed value is sign-extended.
                format!("n{} ? $signed({}'d0) : {bits}", s.fault, port_width(p))
            } else {
                bits
            }
        };
        if has_fault {
            let _ = writeln!(v, "    assign fault__flag = n{};", s.fault);
        }
        match &d.result_array {
            Some(a) => {
                let _ = writeln!(v, "    always @(*) begin");
                let _ = writeln!(v, "        case ({}__address)", a.name);
                for k in 0..a.len() {
                    let _ = writeln!(v, "            {k}: {}__data = {};", a.name, value(k));
                }
                let _ = writeln!(
                    v,
                    "            default: {}__data = {}'d0;",
                    a.name,
                    port_width(&results[0])
                );
                let _ = writeln!(v, "        endcase");
                let _ = writeln!(v, "    end");
            }
            None => {
                for (k, o) in d.outputs.iter().enumerate() {
                    let _ = writeln!(v, "    assign {} = {};", o.name, value(k));
                }
            }
        }
        let _ = writeln!(v, "endmodule");
        return v;
    }
    if let Some(a) = d.result_array.as_ref().filter(|a| !a.ram) {
        let _ = writeln!(v, "    always @(*) begin");
        let _ = writeln!(v, "        case ({}__address)", a.name);
        for (k, p) in results.iter().enumerate() {
            let _ = writeln!(v, "            {k}: {}__data = {};", a.name, p.name);
        }
        let _ = writeln!(
            v,
            "            default: {}__data = {}'d0;",
            a.name,
            port_width(&results[0])
        );
        let _ = writeln!(v, "        endcase");
        let _ = writeln!(v, "    end");
    }
    let zeros = |indent: &str| -> String {
        let mut t = String::new();
        for p in &results {
            let _ = writeln!(t, "{indent}{} <= {}'d0;", p.name, port_width(p));
        }
        t
    };
    let _ = writeln!(v, "    always @(posedge clock) begin");
    let _ = writeln!(v, "        if (reset__flag) begin");
    let _ = writeln!(v, "            state <= STATE_IDLE;");
    let _ = writeln!(v, "            done__flag <= 1'b0;");
    if has_fault {
        let _ = writeln!(v, "            fault__flag <= 1'b0;");
    }
    let _ = write!(v, "{}", zeros("            "));
    let _ = writeln!(v, "        end else begin");
    let _ = writeln!(v, "            done__flag <= 1'b0;");
    let _ = writeln!(v, "            case (state)");
    let seg_text = |s: &Seg, indent: &str| -> String {
        let mut t = String::new();
        let mut opened = false;
        if has_fault && g.konst(s.fault) != Some(0) {
            let _ = writeln!(t, "{indent}if (n{}) begin", s.fault);
            let _ = writeln!(t, "{indent}    state <= STATE_IDLE;");
            let _ = writeln!(t, "{indent}    done__flag <= 1'b1;");
            let _ = writeln!(t, "{indent}    fault__flag <= 1'b1;");
            let _ = write!(t, "{}", zeros(&format!("{indent}    ")));
            let _ = write!(t, "{indent}end else ");
            opened = true;
        }
        let has_next = !s.next.is_empty();
        if g.konst(s.done) != Some(0) {
            if !opened {
                let _ = write!(t, "{indent}");
            }
            let cond = if has_next || g.konst(s.done) != Some(1) {
                format!("if (n{}) ", s.done)
            } else {
                String::new()
            };
            let _ = writeln!(t, "{cond}begin");
            let _ = writeln!(t, "{indent}    state <= STATE_IDLE;");
            let _ = writeln!(t, "{indent}    done__flag <= 1'b1;");
            for (k, p) in results.iter().enumerate() {
                let value = match s.result.get(k) {
                    Some(n) => out_bits(m, p, *n),
                    None => format!("{}'d0", port_width(p)),
                };
                let _ = writeln!(t, "{indent}    {} <= {value};", p.name);
            }
            let _ = write!(t, "{indent}end");
            if has_next {
                let _ = write!(t, " else ");
            } else {
                let _ = writeln!(t);
            }
            opened = true;
        }
        if has_next {
            if !opened {
                let _ = write!(t, "{indent}");
            }
            let _ = writeln!(t, "begin");
            let mut next = m.states[s.next.last().unwrap().1].0.clone();
            for (c, k) in s.next.iter().rev().skip(1) {
                next = format!("n{c} ? {} : {next}", m.states[*k].0);
            }
            let _ = writeln!(t, "{indent}    state <= {next};");
            for (r, n) in &s.updates {
                let _ = writeln!(t, "{indent}    {} <= n{n};", m.regs[*r as usize].name);
            }
            let _ = writeln!(t, "{indent}end");
        } else if !opened {
            let _ = writeln!(t, "{indent}state <= STATE_IDLE;");
        } else if !t.ends_with('\n') {
            let _ = writeln!(t, "begin end");
        }
        t
    };
    let _ = writeln!(v, "            STATE_IDLE: if (start__flag) begin");
    let _ = write!(v, "{}", seg_text(&m.entry, "                "));
    let _ = writeln!(v, "            end");
    for (name, s) in &m.states {
        let _ = writeln!(v, "            {name}: begin");
        let _ = write!(v, "{}", seg_text(s, "                "));
        let _ = writeln!(v, "            end");
    }
    let _ = writeln!(v, "            default: state <= STATE_IDLE;");
    let _ = writeln!(v, "            endcase");
    let _ = writeln!(v, "        end");
    let _ = writeln!(v, "    end");
    let _ = writeln!(v, "endmodule");
    v
}
