//! The program generator: a valid Lane program, and the recipe it uses,
//! from a seed. The same seed always gives the same program.
//!
//! Programs are built as a small tree (`Prog`), so the reducer
//! (`reduce.rs`) can drop statements and simplify expressions, and are
//! rendered to text for the compiler. The generator keeps the rules a
//! checked program follows: names with units and representation letters,
//! a range on every whole number, declarations first, anchored indices,
//! named dimensions, no number in an expression but 0 and 1, recursion
//! only bounded (`recursive`: a routine otherwise calls only routines
//! generated before it), every
//! path through a context ending in `leave`, `restart`, or `return`, and
//! no code after one. Every loop is bounded (`restarts() <` a constant,
//! or a for-each), and the work a program may do is budgeted, so every
//! program ends.
//!
//! It tracks the interval of every whole-number expression (from declared
//! ranges, with simple narrowing), so most stores can be in range, some
//! only partly (a run-time range check that may fail, L1020), and none
//! always outside (L0724). The checker's intervals are sharper in places
//! (after stores, in loops); `repair` clamps a store the checker finds
//! always outside, and the oracle counts each repair.

use std::fmt::Write as _;

thread_local! {
    static SMALL_TARGET: std::cell::Cell<bool> = const { std::cell::Cell::new(false) };
}

/// Programs for a small target, on this thread (the Cortex-M4, LN-2004):
/// no binary64 floats and no 128-bit whole numbers, which it refuses.
pub(crate) fn small_target_here(on: bool) {
    SMALL_TARGET.with(|s| s.set(on));
}

fn small_target() -> bool {
    SMALL_TARGET.with(std::cell::Cell::get)
}

/// An interval of whole numbers, inclusive.
pub type Iv = (i128, i128);
pub const MIN: i128 = i64::MIN as i128;
pub const MAX: i128 = i64::MAX as i128;

/// SplitMix64: small, fast, and good enough to pick program shapes.
pub struct Rng(u64);

impl Rng {
    pub fn new(seed: u64) -> Rng {
        Rng(seed.wrapping_mul(0x2545_F491_4F6C_DD1D) ^ 0x9E37_79B9_7F4A_7C15)
    }
    pub fn next(&mut self) -> u64 {
        self.0 = self.0.wrapping_add(0x9E37_79B9_7F4A_7C15);
        let mut z = self.0;
        z = (z ^ (z >> 30)).wrapping_mul(0xBF58_476D_1CE4_E5B9);
        z = (z ^ (z >> 27)).wrapping_mul(0x94D0_49BB_1331_11EB);
        z ^ (z >> 31)
    }
    /// A number in `0..n` (`n` > 0).
    pub fn below(&mut self, n: u64) -> u64 {
        self.next() % n.max(1)
    }
    /// True `pct` times in a hundred.
    pub fn chance(&mut self, pct: u64) -> bool {
        self.below(100) < pct
    }
    pub fn pick<'a, T>(&mut self, xs: &'a [T]) -> &'a T {
        &xs[self.below(xs.len() as u64) as usize]
    }
    /// A number in `lo..=hi`.
    pub fn between(&mut self, lo: i128, hi: i128) -> i128 {
        if hi <= lo {
            return lo;
        }
        let span = (hi - lo) as u128 + 1;
        let r = ((self.next() as u128) << 64 | self.next() as u128) % span;
        lo + r as i128
    }
}

// ----- the program tree ----------------------------------------------------

/// An expression. Rendering adds the parentheses R14 needs.
#[derive(Clone, Debug, PartialEq)]
pub enum E {
    /// A name, a literal, `first`, `loop_x.restarts()`, ...
    Raw(String),
    /// `-x` or `not x`.
    Un(&'static str, Box<E>),
    /// One operator that doesn't chain: `a - b`, `a < b`, `a rem b`.
    Bin(&'static str, Box<E>, Box<E>),
    /// A chain of one associative operator: `a + b + c`.
    Chain(&'static str, Vec<E>),
    /// `(a / b).method()`.
    Div(Box<E>, Box<E>, &'static str),
    /// `f(a, b)`.
    Call(String, Vec<E>),
    /// `x.field`.
    Field(Box<E>, String),
    /// `x[...]`: an index, a view, or named dimensions.
    Index(Box<E>, Vec<Ix>),
    /// `x is null` (false) or `x is not null` (true).
    IsNull(Box<E>, bool),
    /// `x.capacity()` or `x.dim.capacity()`.
    Len(Box<E>, Option<String>),
    /// `x.used()`.
    Size(Box<E>),
    /// `"{x}"`: a text of one hole holding `x` as it is (LN-1240), kept
    /// as a tree so a repair reaches an argument inside it (LN-1693).
    Hole(Box<E>),
}

/// One dimension of a bracket: its name (two or more dimensions), its
/// position, and a view's length.
#[derive(Clone, Debug, PartialEq)]
pub struct Ix {
    pub dim: Option<String>,
    pub pos: Pos,
    pub len: Option<Box<E>>,
}

#[derive(Clone, Debug, PartialEq)]
pub enum Pos {
    All,
    /// `first`, or `first + e`.
    First(Option<Box<E>>),
    /// `last`, or `last - e`.
    Last(Option<Box<E>>),
}

/// A declaration's or assignment's value.
#[derive(Clone, Debug, PartialEq)]
pub enum Init {
    E(E),
    /// `{ all := e }`.
    Fill(E),
    /// `{ a, b, }`, one item per line.
    List(Vec<E>),
    /// `Type { f := e, }`, one field per line.
    Rec(String, Vec<(String, E)>),
}

#[derive(Clone, Debug, PartialEq)]
pub enum S {
    /// `variable name[sizes] range ... := init;` (`kw` is `variable` or
    /// `constant`; `shape` and `range` are written as they appear).
    Decl {
        id: u32,
        kw: &'static str,
        name: String,
        shape: String,
        range: String,
        init: Option<Init>,
    },
    Assign {
        id: u32,
        place: E,
        value: Init,
    },
    /// `write_output(e);`
    Write {
        id: u32,
        value: E,
    },
    /// `p(args);`
    Call {
        id: u32,
        name: String,
        args: Vec<E>,
    },
    /// `null := p(args);`
    Discard {
        id: u32,
        value: E,
    },
    /// `leave x`, `restart x`, or `return [e]`, with an optional guard.
    Exit {
        id: u32,
        kw: &'static str,
        target: Option<String>,
        value: Option<E>,
        guard: Option<E>,
    },
    Ctx {
        id: u32,
        name: String,
        body: Ctx,
    },
    Comment(String),
}

#[derive(Clone, Debug, PartialEq)]
pub enum Ctx {
    Block(Block),
    /// Arms, and the `else` arm.
    If(Vec<(E, Block)>, Option<Block>),
    /// `for item in e { ... }`.
    For(String, E, Block),
    /// `on e { LABELS { ... } ... }`.
    On(E, Vec<(Vec<String>, Block)>),
}

#[derive(Clone, Debug, PartialEq, Default)]
pub struct Block {
    pub decls: Vec<S>,
    pub stmts: Vec<S>,
}

#[derive(Clone, Debug, PartialEq)]
pub struct Routine {
    pub name: String,
    /// `function f__count_i(a__count_i range 0 .. 9) range 0 .. 99`.
    pub header: String,
    /// Proof lines after the header: a recursive routine's depth and
    /// measure (R5, LN-065).
    pub proofs: Vec<String>,
    pub body: Block,
}

#[derive(Clone, Debug, PartialEq)]
pub struct Prog {
    pub seed: u64,
    pub recipe: String,
    /// Module constants: name and value as written.
    pub consts: Vec<(String, String)>,
    pub routines: Vec<Routine>,
}

// ----- rendering -------------------------------------------------------------

/// A whole number as Lane writes it (R105), named in `count` (LN-1144),
/// as every value the generator makes is; `0` bare. The smallest 64-bit
/// number, which has no literal, as an expression.
/// A whole number of any 128-bit value as a program writes it (LN-1403):
/// named and grouped, the smallest straight after its `-`.
pub fn wide_lit(v: i128) -> String {
    if v == 0 {
        return "0".to_string();
    }
    let digits = crate::lexer::grouped(&v.unsigned_abs().to_string(), 3);
    if v < 0 {
        format!("-{digits}__count_i")
    } else {
        format!("{digits}__count_i")
    }
}

pub fn lit(v: i128) -> String {
    if v == MIN {
        return "-9_223_372_036_854_775_807__count_i - 1__count_i".to_string();
    }
    if v == 0 {
        return "0".to_string();
    }
    let digits = v.unsigned_abs().to_string();
    let grouped = if digits.len() <= 3 {
        digits
    } else {
        let mut out = String::new();
        for (i, c) in digits.chars().enumerate() {
            if i > 0 && (digits.len() - i).is_multiple_of(3) {
                out.push('_');
            }
            out.push(c);
        }
        out
    };
    if v < 0 {
        format!("-{grouped}__count_i")
    } else {
        format!("{grouped}__count_i")
    }
}

/// A bit pattern of `width` bits as a hex literal, grouped by fours.
pub fn hex(v: u64, width: u32) -> String {
    let digits = (width / 4) as usize;
    let s = format!("{v:0digits$x}");
    let mut out = String::from("0x");
    for (i, c) in s.chars().enumerate() {
        if i > 0 && (s.len() - i) % 4 == 0 {
            out.push('_');
        }
        out.push(c);
    }
    out
}

impl E {
    pub fn raw(s: impl Into<String>) -> E {
        E::Raw(s.into())
    }

    pub fn render(&self) -> String {
        match self {
            E::Raw(s) => s.clone(),
            E::Un(op, x) => {
                let inner = x.primary();
                if *op == "not" {
                    format!("not {inner}")
                } else {
                    format!("-{inner}")
                }
            }
            E::Bin(op, a, b) => format!("{} {op} {}", a.operand(), b.operand()),
            E::Chain(op, xs) => xs
                .iter()
                .map(E::operand)
                .collect::<Vec<_>>()
                .join(&format!(" {op} ")),
            E::Div(a, b, m) => format!("({} / {}).{m}()", a.operand(), b.operand()),
            E::Call(f, args) => format!(
                "{f}({})",
                args.iter().map(E::render).collect::<Vec<_>>().join(", ")
            ),
            E::Field(x, f) => format!("{}.{f}", x.primary()),
            E::Index(x, parts) => {
                let inner: Vec<String> = parts
                    .iter()
                    .map(|p| {
                        let pos = match &p.pos {
                            Pos::All => "all".to_string(),
                            Pos::First(None) => "first".to_string(),
                            Pos::First(Some(e)) => format!("first + {}", e.operand()),
                            Pos::Last(None) => "last".to_string(),
                            Pos::Last(Some(e)) => format!("last - {}", e.operand()),
                        };
                        // A view's end (LN-010): its start plus its
                        // length minus one, or `last`.
                        let len = match &p.len {
                            None => String::new(),
                            Some(l) => match l.as_ref() {
                                E::Raw(s) if s == "all" => " .. last".to_string(),
                                l => {
                                    let n = l.operand();
                                    match &p.pos {
                                        Pos::All | Pos::First(None) => {
                                            format!(" .. first + ({n} - 1__count_i)")
                                        }
                                        Pos::First(Some(e)) => {
                                            format!(
                                                " .. first + {} + ({n} - 1__count_i)",
                                                e.operand()
                                            )
                                        }
                                        Pos::Last(None) => {
                                            format!(" .. last + ({n} - 1__count_i)")
                                        }
                                        Pos::Last(Some(e)) => format!(
                                            " .. last - ({} - ({n} - 1__count_i))",
                                            e.operand()
                                        ),
                                    }
                                }
                            },
                        };
                        match &p.dim {
                            Some(d) => format!("{d}: {pos}{len}"),
                            None => format!("{pos}{len}"),
                        }
                    })
                    .collect();
                // One bracket per dimension (LN-1656), in the parts'
                // order, which may be any (LN-2600); a whole dimension is
                // left out wherever it stands (R84).
                let brackets: String = inner
                    .iter()
                    .filter(|s| !s.ends_with(": all"))
                    .map(|s| format!("[{s}]"))
                    .collect();
                format!("{}{brackets}", x.primary())
            }
            E::IsNull(x, not) => {
                if *not {
                    format!("{} is not null", x.primary())
                } else {
                    format!("{} is null", x.primary())
                }
            }
            E::Len(x, None) => format!("{}.capacity()", x.primary()),
            E::Len(x, Some(d)) => format!("{}.{d}.capacity()", x.primary()),
            E::Size(x) => format!("{}.used()", x.primary()),
            E::Hole(x) => format!("\"{{{}}}\"", x.render()),
        }
    }

    /// As the operand of an operator: anything with an operator of its
    /// own is parenthesized.
    fn operand(&self) -> String {
        match self {
            E::Bin(..) | E::Chain(..) | E::IsNull(..) | E::Un(..) => format!("({})", self.render()),
            _ => self.render(),
        }
    }

    /// As a primary (before `.` or `[`, after `-` or `not`).
    fn primary(&self) -> String {
        self.operand()
    }

    /// The direct subexpressions, for the reducer.
    pub fn children(&self) -> Vec<&E> {
        match self {
            E::Raw(_) => vec![],
            E::Un(_, x)
            | E::Field(x, _)
            | E::IsNull(x, _)
            | E::Len(x, _)
            | E::Size(x)
            | E::Hole(x) => {
                vec![x]
            }
            E::Bin(_, a, b) | E::Div(a, b, _) => vec![a, b],
            E::Chain(_, xs) | E::Call(_, xs) => xs.iter().collect(),
            E::Index(x, parts) => {
                let mut v: Vec<&E> = vec![x];
                for p in parts {
                    match &p.pos {
                        Pos::First(Some(e)) | Pos::Last(Some(e)) => v.push(e),
                        _ => {}
                    }
                    if let Some(l) = &p.len {
                        v.push(l);
                    }
                }
                v
            }
        }
    }

    /// The direct subexpressions, mutably, in the order of `children`.
    pub fn children_mut(&mut self) -> Vec<&mut E> {
        match self {
            E::Raw(_) => vec![],
            E::Un(_, x)
            | E::Field(x, _)
            | E::IsNull(x, _)
            | E::Len(x, _)
            | E::Size(x)
            | E::Hole(x) => {
                vec![x]
            }
            E::Bin(_, a, b) | E::Div(a, b, _) => vec![a, b],
            E::Chain(_, xs) | E::Call(_, xs) => xs.iter_mut().collect(),
            E::Index(x, parts) => {
                let mut v: Vec<&mut E> = vec![x];
                for p in parts {
                    match &mut p.pos {
                        Pos::First(Some(e)) | Pos::Last(Some(e)) => v.push(e),
                        _ => {}
                    }
                    if let Some(l) = &mut p.len {
                        v.push(l);
                    }
                }
                v
            }
        }
    }
}

struct Out {
    text: String,
    line: u32,
    /// The statement each line belongs to (0: none).
    ids: Vec<u32>,
}

impl Out {
    fn line(&mut self, indent: usize, s: &str, id: u32) {
        for _ in 0..indent {
            self.text.push_str("    ");
        }
        self.text.push_str(s);
        self.text.push('\n');
        self.line += 1;
        self.ids.push(id);
    }
}

fn render_init(out: &mut Out, indent: usize, head: &str, init: &Init, id: u32) {
    match init {
        Init::E(e) => out.line(indent, &format!("{head}{};", e.render()), id),
        Init::Fill(e) => out.line(indent, &format!("{head}{{ all := {} }};", e.render()), id),
        Init::List(items) => {
            out.line(indent, &format!("{head}{{"), id);
            for e in items {
                out.line(indent + 1, &format!("{},", e.render()), id);
            }
            out.line(indent, "};", id);
        }
        Init::Rec(ty, fields) => {
            out.line(indent, &format!("{head}{ty} {{"), id);
            for (f, e) in fields {
                out.line(indent + 1, &format!("{f} := {},", e.render()), id);
            }
            out.line(indent, "};", id);
        }
    }
}

fn render_block(out: &mut Out, indent: usize, b: &Block) {
    for s in b.decls.iter().chain(&b.stmts) {
        render_stmt(out, indent, s);
    }
}

fn render_stmt(out: &mut Out, indent: usize, s: &S) {
    match s {
        S::Decl {
            id,
            kw,
            name,
            shape,
            range,
            init,
        } => {
            let head = format!("{kw} {name}{shape}{range}");
            match init {
                None => out.line(indent, &format!("{head};"), *id),
                Some(init) => render_init(out, indent, &format!("{head} := "), init, *id),
            }
        }
        S::Assign { id, place, value } => {
            render_init(out, indent, &format!("{} := ", place.render()), value, *id)
        }
        S::Write { id, value } => {
            out.line(indent, &format!("write_output({});", value.render()), *id)
        }
        S::Call { id, name, args } => out.line(
            indent,
            &format!("{};", E::Call(name.clone(), args.clone()).render()),
            *id,
        ),
        S::Discard { id, value } => out.line(indent, &format!("null := {};", value.render()), *id),
        S::Exit {
            id,
            kw,
            target,
            value,
            guard,
        } => {
            let mut t = kw.to_string();
            if let Some(x) = target {
                t.push(' ');
                t.push_str(x);
            }
            if let Some(v) = value {
                t.push(' ');
                t.push_str(&v.render());
            }
            if let Some(g) = guard {
                t.push_str(" if ");
                t.push_str(&g.render());
            }
            t.push(';');
            out.line(indent, &t, *id);
        }
        S::Comment(c) => out.line(indent, &format!("// {c}"), 0),
        S::Ctx { id, name, body } => match body {
            Ctx::Block(b) => {
                out.line(indent, &format!("start {name} {{"), *id);
                render_block(out, indent + 1, b);
                out.line(indent, &format!("}} end {name};"), *id);
            }
            Ctx::If(arms, otherwise) => {
                for (k, (cond, b)) in arms.iter().enumerate() {
                    let head = if k == 0 {
                        format!("start {name} if {} {{", cond.render())
                    } else {
                        format!("}} else if {} {{", cond.render())
                    };
                    out.line(indent, &head, *id);
                    render_block(out, indent + 1, b);
                }
                if let Some(b) = otherwise {
                    out.line(indent, "} else {", *id);
                    render_block(out, indent + 1, b);
                }
                out.line(indent, &format!("}} end {name};"), *id);
            }
            Ctx::For(item, over, b) => {
                out.line(
                    indent,
                    &format!("start {name} for {item} in {} {{", over.render()),
                    *id,
                );
                render_block(out, indent + 1, b);
                out.line(indent, &format!("}} end {name};"), *id);
            }
            Ctx::On(subject, branches) => {
                out.line(
                    indent,
                    &format!("start {name} on {} {{", subject.render()),
                    *id,
                );
                for (labels, b) in branches {
                    out.line(indent + 1, &format!("{} {{", labels.join(", ")), *id);
                    render_block(out, indent + 2, b);
                    out.line(indent + 1, "}", *id);
                }
                out.line(indent, &format!("}} end {name};"), *id);
            }
        },
    }
}

/// A context that loops, one a `restart` names, is named `loop_`, and so
/// is every for-each; any other is `context_` (LN-1012, LN-1383, L0307).
/// The generator names each context `context_` when it starts it and
/// learns only later whether a `restart` names it, so the names are
/// settled on the text: every context's name is unique in a program, and
/// a `restart` and a `start` always start their lines.
fn name_loops(text: &str) -> String {
    let word = |c: char| c.is_ascii_alphanumeric() || c == '_';
    let restarted = text
        .lines()
        .filter_map(|l| l.trim_start().strip_prefix("restart context_"))
        .map(|rest| rest.chars().take_while(|c| word(*c)).collect::<String>());
    let for_each = text.lines().filter_map(|l| {
        let rest = l.trim_start().strip_prefix("start context_")?;
        let name: String = rest.chars().take_while(|c| word(*c)).collect();
        rest[name.len()..].starts_with(" for ").then_some(name)
    });
    let loops: Vec<String> = restarted.chain(for_each).collect();
    if loops.is_empty() {
        return text.to_string();
    }
    let mut out = String::with_capacity(text.len());
    let mut rest = text;
    while let Some(at) = rest.find("context_") {
        let starts_word = !rest[..at].chars().next_back().is_some_and(word);
        let tail: String = rest[at + 8..].chars().take_while(|c| word(*c)).collect();
        out.push_str(&rest[..at]);
        if starts_word && loops.contains(&tail) {
            out.push_str("loop_");
        } else {
            out.push_str("context_");
        }
        out.push_str(&tail);
        rest = &rest[at + 8 + tail.len()..];
    }
    out.push_str(rest);
    out
}

impl Prog {
    /// The program's text, and the statement id of each line (index 0 is
    /// line 1).
    pub fn render_with_lines(&self) -> (String, Vec<u32>) {
        let mut out = Out {
            text: String::new(),
            line: 0,
            ids: Vec::new(),
        };
        let _ = writeln!(
            out.text,
            "// Generated by the Lane program generator, seed {}.",
            self.seed
        );
        out.line += 1;
        out.ids.push(0);
        for (name, value) in &self.consts {
            out.line(0, &format!("constant {name} := {value};"), 0);
        }
        for r in &self.routines {
            if r.proofs.is_empty() {
                out.line(0, &format!("{} {{", r.header), 0);
            } else {
                out.line(0, &r.header, 0);
                for p in &r.proofs {
                    out.line(0, p, 0);
                }
                out.line(0, "{", 0);
            }
            render_block(&mut out, 1, &r.body);
            out.line(0, &format!("}} end {};", r.name), 0);
        }
        (name_loops(&out.text), out.ids)
    }

    pub fn render(&self) -> String {
        self.render_with_lines().0
    }
}

// ----- types and scopes --------------------------------------------------------

#[derive(Clone, Debug, PartialEq)]
pub enum Ty {
    Int(Iv),
    /// A nullable whole number.
    NInt(Iv),
    Flag,
    Bits(u32),
    /// Text of this capacity.
    Text(u32),
    Choice(usize),
    /// A nullable choice (LN-980): dispatched on with `null` and `not
    /// null`, and on its members where it is known present.
    NChoice(usize),
    Rec(usize),
    /// An array of whole numbers: its dimensions (`None`: a parameter's,
    /// any length; two dimensions are named `row` and `col`) and the
    /// range of its elements.
    Arr(Vec<Option<u64>>, Iv),
}

impl Ty {
    /// Holds `null`: tested with `is null`, and dispatched on with `null`
    /// and `not null`.
    fn is_nullable(&self) -> bool {
        matches!(self, Ty::NInt(_) | Ty::NChoice(_))
    }
}

#[derive(Clone, Debug)]
struct Var {
    name: String,
    ty: Ty,
    /// The interval known here (narrowed by conditions).
    cur: Iv,
    assignable: bool,
    /// A nullable proven present here.
    present: bool,
    /// Assigned: a variable declared with no value isn't, until its
    /// first store (R112).
    ready: bool,
}

struct Frame {
    vars: Vec<Var>,
    /// Variables' states at the frame's start, restored at its end:
    /// (frame index, var index, interval, present, assignable).
    undo: Vec<(usize, usize, Iv, bool, bool)>,
}

#[derive(Clone)]
struct CtxInfo {
    name: String,
    /// `restart` may target it: a loop whose header re-checks its bound,
    /// or a for-each.
    restartable: bool,
    /// How many passes it runs at most (for `restarts()`).
    passes: Option<u64>,
    /// Some `leave` targets it.
    left: bool,
}

#[derive(Clone)]
struct Sig {
    name: String,
    params: Vec<(String, Ty)>,
    result: Option<Ty>,
    function: bool,
    cost: u64,
}

struct RecDef {
    name: String,
    unit: String,
    fields: Vec<(String, Ty)>,
}

struct ChoiceDef {
    name: String,
    members: Vec<String>,
    /// `ordered choice` (LN-300): its members take `<`, `minimum` and
    /// `maximum`.
    ordered: bool,
}

/// What each kind of routine's last statement and `return` look like.
#[derive(Clone, Copy, PartialEq)]
enum Kind {
    Function,
    Procedure,
}

/// How much work (statements run, counting loops and calls) a program
/// may do: every program ends quickly on every engine.
const BUDGET: u64 = 4_000;

pub struct Gen {
    rng: Rng,
    /// The order a named index writes its dimensions in (LN-2600): a
    /// stream of its own, so a seed's program is otherwise the same.
    order_rng: Rng,
    next_name: u32,
    next_id: u32,
    consts: Vec<(String, i128, String)>,
    /// Local constants the checker works out, and their values (LN-1693).
    known: Vec<(String, i128)>,
    bits_consts: Vec<(String, u32, u64)>,
    recs: Vec<RecDef>,
    choices: Vec<ChoiceDef>,
    sigs: Vec<Sig>,
    frames: Vec<Frame>,
    ctxs: Vec<CtxInfo>,
    kind: Kind,
    result: Option<Ty>,
    /// How many times the current statement can run, from the loops
    /// around it.
    mult: u64,
    cost: u64,
    depth: u32,
    /// Whether control can reach the statement after the context just
    /// generated.
    last_falls: bool,
    /// The last statements of the next block, instead of an exit: a
    /// loop's bounded restart and its leave.
    end_with: Option<Vec<S>>,
    /// Intervals from declared ranges only, with no narrowing.
    wide: bool,
    /// The record with a bit encoding at `wire` (LN-207), if the program
    /// has one: `encoded` and `decoded` round-trip its values.
    wire: Option<usize>,
}

const RANGES: &[(i128, i128, u64)] = &[
    (0, 10, 14),
    (-10, 10, 10),
    (0, 100, 8),
    (-100, 100, 6),
    (0, 255, 4),
    (-1000, 1000, 6),
    (0, 65_535, 3),
    (-1_000_000, 1_000_000, 6),
    (0, 1_000_000_000, 3),
    (-2_147_483_648, 2_147_483_647, 4),
    (0, 4_294_967_295, 3),
    (-4_611_686_018_427_387_904, 4_611_686_018_427_387_904, 3),
    (MIN, MAX, 6),
    (0, MAX, 3),
    (MIN, 0, 2),
    (MAX - 100, MAX, 2),
    (MIN, MIN + 100, 2),
];

const VALUES: &[i128] = &[
    2,
    3,
    4,
    5,
    6,
    7,
    9,
    10,
    12,
    16,
    100,
    127,
    128,
    255,
    256,
    1000,
    65_535,
    1_000_000,
    2_147_483_647,
    2_147_483_648,
    4_294_967_295,
    4_294_967_296,
    3_037_000_499,
    3_037_000_500,
    4_611_686_018_427_387_904,
    MAX - 1,
    MAX,
    -2,
    -3,
    -7,
    -100,
    -2_147_483_648,
    -4_611_686_018_427_387_904,
    MIN + 1,
    MIN,
];

const WORDS: &[&str] = &[
    "a", "b", "at", "is", "x", "sum", "go", "row", "end", "n", "ok", "lane", "k",
];

const ROUNDINGS: &[&str] = &[
    "round_toward_zero",
    "round_toward_negative",
    "round_toward_positive",
    "round_away_from_zero",
    "round_nearest_even",
];

/// Intervals are kept far wider than 64 bits, so an expression that may
/// overflow shows it (a `range ?` of one is L0723).
const BIG: i128 = 1 << 100;

fn clamp(v: i128) -> i128 {
    v.clamp(-BIG, BIG)
}

fn fits(i: Iv) -> bool {
    MIN <= i.0 && i.1 <= MAX
}

fn iv(lo: i128, hi: i128) -> Iv {
    (clamp(lo.min(hi)), clamp(hi.max(lo)))
}

fn overlaps(a: Iv, b: Iv) -> bool {
    a.0 <= b.1 && b.0 <= a.1
}

/// `a / b` rounded toward negative infinity, and toward positive.
fn floor_div(a: i128, b: i128) -> i128 {
    let q = a / b;
    if a % b != 0 && ((a < 0) != (b < 0)) {
        q - 1
    } else {
        q
    }
}

fn ceil_div(a: i128, b: i128) -> i128 {
    let q = a / b;
    if a % b != 0 && ((a < 0) == (b < 0)) {
        q + 1
    } else {
        q
    }
}

/// The quotients of a dividend in `a` by a divisor in `b` other than 0,
/// by any rounding: a quotient moves one way as each side does while the
/// divisor keeps its sign, so the least and the greatest are at corners,
/// one on each side of 0 when the divisor may have either sign.
fn quotients(a: Iv, b: Iv) -> Iv {
    let mut parts = Vec::new();
    if b.0 < 0 {
        parts.push((b.0, b.1.min(-1)));
    }
    if b.1 > 0 {
        parts.push((b.0.max(1), b.1));
    }
    let (mut lo, mut hi) = (i128::MAX, i128::MIN);
    for (d0, d1) in parts {
        for x in [a.0, a.1] {
            for d in [d0, d1] {
                lo = lo.min(floor_div(x, d));
                hi = hi.max(ceil_div(x, d));
            }
        }
    }
    if lo > hi {
        (0, 0)
    } else {
        (lo, hi)
    }
}

fn int_range_text(r: Iv) -> String {
    format!(" range {} .. {}", lit(r.0), lit(r.1))
}

impl Gen {
    pub fn new(seed: u64) -> Gen {
        Gen {
            rng: Rng::new(seed),
            order_rng: Rng::new(seed ^ 0x0D1E_0D1E_0D1E_0D1E),
            next_name: 1,
            next_id: 1,
            consts: Vec::new(),
            known: Vec::new(),
            bits_consts: Vec::new(),
            recs: Vec::new(),
            choices: Vec::new(),
            sigs: Vec::new(),
            frames: Vec::new(),
            ctxs: Vec::new(),
            kind: Kind::Procedure,
            result: None,
            mult: 1,
            cost: 0,
            depth: 0,
            last_falls: true,
            end_with: None,
            wide: false,
            wire: None,
        }
    }

    fn fresh(&mut self) -> u32 {
        self.next_name += 1;
        self.next_name
    }

    fn id(&mut self) -> u32 {
        self.next_id += 1;
        self.next_id
    }

    /// A module constant holding `v`, made on first use.
    fn k(&mut self, v: i128) -> E {
        if v == 0 || v == 1 {
            return E::raw(lit(v));
        }
        if v == -1 {
            return E::Un("-", Box::new(E::raw("1__count_i")));
        }
        if let Some((n, _, _)) = self.consts.iter().find(|(_, x, _)| *x == v) {
            return E::raw(n.clone());
        }
        let n = self.fresh();
        let name = format!("K{n}__COUNT_I");
        self.consts.push((name.clone(), v, lit(v)));
        E::raw(name)
    }

    fn pick_range(&mut self) -> Iv {
        let total: u64 = RANGES.iter().map(|r| r.2).sum();
        let mut x = self.rng.below(total);
        for &(lo, hi, w) in RANGES {
            if x < w {
                return (lo, hi);
            }
            x -= w;
        }
        (0, 10)
    }

    /// A value worth testing: small, or near a range limit or a 32- or
    /// 64-bit boundary.
    fn pick_value(&mut self) -> i128 {
        if self.rng.chance(55) {
            self.rng.between(-3, 12)
        } else {
            *self.rng.pick(VALUES)
        }
    }

    /// A value inside `r`, often at an edge.
    fn value_in(&mut self, r: Iv) -> i128 {
        match self.rng.below(6) {
            0 => r.0,
            1 => r.1,
            2 if r.0 <= 0 && 0 <= r.1 => 0,
            3 => r.0.saturating_add(1).min(r.1),
            _ => {
                let lo = r.0.max(-20);
                let hi = r.1.min(20);
                if lo <= hi {
                    self.rng.between(lo, hi)
                } else {
                    self.rng.between(r.0, r.1)
                }
            }
        }
    }

    // ----- scopes -----

    fn push_frame(&mut self) {
        self.frames.push(Frame {
            vars: Vec::new(),
            undo: Vec::new(),
        });
    }

    fn pop_frame(&mut self) {
        let f = self.frames.pop().unwrap();
        for (fi, vi, cur, present, assignable) in f.undo.into_iter().rev() {
            // The frame's own variables are gone with it.
            if fi >= self.frames.len() {
                continue;
            }
            let v = &mut self.frames[fi].vars[vi];
            v.cur = cur;
            v.present = present;
            v.assignable = assignable;
        }
    }

    fn add_var(&mut self, name: String, ty: Ty, assignable: bool) {
        let cur = match &ty {
            Ty::Int(r) | Ty::NInt(r) => *r,
            _ => (0, 0),
        };
        self.frames.last_mut().unwrap().vars.push(Var {
            name,
            ty,
            cur,
            assignable,
            present: false,
            ready: true,
        });
    }

    fn vars(&self) -> impl Iterator<Item = (usize, usize, &Var)> {
        self.frames
            .iter()
            .enumerate()
            .flat_map(|(fi, f)| f.vars.iter().enumerate().map(move |(vi, v)| (fi, vi, v)))
            .filter(|(_, _, v)| v.ready)
    }

    /// Change a variable's state until the current frame ends.
    fn set_state(&mut self, fi: usize, vi: usize, cur: Iv, present: bool, assignable: bool) {
        let v = &self.frames[fi].vars[vi];
        let saved = (fi, vi, v.cur, v.present, v.assignable);
        self.frames.last_mut().unwrap().undo.push(saved);
        let v = &mut self.frames[fi].vars[vi];
        v.cur = cur;
        v.present = present;
        v.assignable = assignable;
    }

    /// Is the variable `name` a nullable known present here?
    fn present(&self, name: &str) -> bool {
        self.find_var(name)
            .is_some_and(|(fi, vi)| self.frames[fi].vars[vi].present)
    }

    fn find_var(&self, name: &str) -> Option<(usize, usize)> {
        self.frames.iter().enumerate().find_map(|(fi, f)| {
            f.vars
                .iter()
                .position(|v| v.name == name)
                .map(|vi| (fi, vi))
        })
    }

    /// A store ends what conditions said about the variable.
    fn stored(&mut self, name: &str) {
        if let Some((fi, vi)) = self.find_var(name) {
            if let Ty::Int(r) | Ty::NInt(r) = self.frames[fi].vars[vi].ty.clone() {
                let v = &self.frames[fi].vars[vi];
                let (present, assignable) = (v.present, v.assignable);
                self.set_state(fi, vi, r, present, assignable);
            }
        }
    }

    // ----- expressions -----

    /// The whole numbers that can be read here, with their intervals.
    fn int_leaves(&self) -> Vec<(E, Iv)> {
        let mut out = Vec::new();
        for (_, _, v) in self.vars() {
            match &v.ty {
                Ty::Int(r) => {
                    out.push((E::raw(v.name.clone()), if self.wide { *r } else { v.cur }))
                }
                Ty::NInt(r) if v.present => {
                    out.push((E::raw(v.name.clone()), if self.wide { *r } else { v.cur }))
                }
                Ty::Rec(r) => {
                    for (f, t) in &self.recs[*r].fields {
                        if let Ty::Int(fr) = t {
                            out.push((E::Field(Box::new(E::raw(v.name.clone())), f.clone()), *fr));
                        }
                    }
                }
                // Text (LN-195): its characters in use, and its capacity.
                Ty::Text(cap) => {
                    out.push((E::Size(Box::new(E::raw(v.name.clone()))), (0, *cap as i128)));
                    out.push((
                        E::Len(Box::new(E::raw(v.name.clone())), None),
                        (*cap as i128, *cap as i128),
                    ));
                }
                Ty::Arr(dims, _) => {
                    let base = E::raw(v.name.clone());
                    if dims.len() == 1 {
                        let r = dims[0].map_or((0, BIG), |n| (n as i128, n as i128));
                        out.push((E::Len(Box::new(base), None), r));
                    } else {
                        let d = if v.name.len() % 2 == 0 { "row" } else { "col" };
                        let n = if d == "row" { dims[0] } else { dims[1] };
                        let r = n.map_or((0, BIG), |n| (n as i128, n as i128));
                        out.push((E::Len(Box::new(base), Some(d.to_string())), r));
                    }
                }
                _ => {}
            }
        }
        for c in &self.ctxs {
            if let Some(p) = c.passes {
                {
                    out.push((
                        E::raw(format!("{}.restarts()", c.name)),
                        (0, (p as i128 - 1).max(0)),
                    ));
                }
            }
        }
        out
    }

    fn int_leaf(&mut self) -> (E, Iv) {
        let leaves = self.int_leaves();
        let r = self.rng.below(100);
        if r < 55 && !leaves.is_empty() {
            return self.rng.pick(&leaves).clone();
        }
        if r < 70 {
            let v = self.rng.between(-1, 1);
            return (self.k(v), (v, v));
        }
        let v = self.pick_value();
        (self.k(v), (v, v))
    }

    /// A whole-number expression and its interval. What the checker works
    /// out exactly, constant arithmetic and capacities, has its one value
    /// as its interval, so an argument or a store the checker finds always
    /// outside is never made (L0724, LN-1693).
    pub(crate) fn int_expr(&mut self, depth: u32) -> (E, Iv) {
        let (e, i) = self.int_node(depth);
        match self.folded(&e) {
            Some(Ok(v)) => (e, (v, v)),
            _ => (e, i),
        }
    }

    fn int_node(&mut self, depth: u32) -> (E, Iv) {
        if depth == 0 {
            return self.int_leaf();
        }
        let d = depth - 1;
        match self.rng.below(100) {
            0..=29 => self.int_leaf(),
            30..=44 => {
                let (a, ai) = self.int_expr(d);
                let (b, bi) = self.int_expr(d);
                match self.rng.below(4) {
                    0 => (
                        E::Bin("-", Box::new(a), Box::new(b)),
                        iv(ai.0 - bi.1, ai.1 - bi.0),
                    ),
                    1 => {
                        let c = [
                            ai.0.saturating_mul(bi.0),
                            ai.0.saturating_mul(bi.1),
                            ai.1.saturating_mul(bi.0),
                            ai.1.saturating_mul(bi.1),
                        ];
                        let lo = *c.iter().min().unwrap();
                        let hi = *c.iter().max().unwrap();
                        (E::Chain("*", vec![a, b]), iv(lo, hi))
                    }
                    _ => {
                        if self.rng.chance(30) {
                            let (c, ci) = self.int_expr(d);
                            (
                                E::Chain("+", vec![a, b, c]),
                                iv(ai.0 + bi.0 + ci.0, ai.1 + bi.1 + ci.1),
                            )
                        } else {
                            (E::Chain("+", vec![a, b]), iv(ai.0 + bi.0, ai.1 + bi.1))
                        }
                    }
                }
            }
            45..=52 => {
                let (a, ai) = self.int_expr(d);
                let (mut b, bi) = self.divisor(d);
                // The one quotient past 64 bits, the least whole number by
                // -1, is L0625 when both are constants, which the checker
                // folds (LN-1355): divide by 1 instead.
                if ai.0 <= i128::from(i64::MIN)
                    && bi.0 <= -1
                    && bi.1 >= -1
                    && self.is_constant(&a)
                    && self.is_constant(&b)
                {
                    b = E::raw("1__count_i");
                }
                let m = *self.rng.pick(ROUNDINGS);
                let bi = if b == E::raw("1__count_i") {
                    (1, 1)
                } else {
                    bi
                };
                let r = quotients(ai, bi);
                (E::Div(Box::new(a), Box::new(b), m), iv(r.0, r.1))
            }
            53..=59 => {
                let (a, ai) = self.int_expr(d);
                let (b, bi) = self.divisor(d);
                let bmax = bi.0.abs().max(bi.1.abs());
                // The least size a divisor other than 0 may have.
                let bmin = if bi.0 > 0 {
                    bi.0
                } else if bi.1 < 0 {
                    -bi.1
                } else {
                    1
                };
                let amax = ai.0.abs().max(ai.1.abs());
                if self.rng.chance(50) {
                    // With the dividend's sign; the dividend itself when
                    // smaller than every divisor.
                    let r = if amax < bmin {
                        ai
                    } else if ai.0 >= 0 {
                        (0, ai.1.min(bmax - 1))
                    } else if ai.1 <= 0 {
                        (ai.0.max(-(bmax - 1)), 0)
                    } else {
                        (ai.0.max(-(bmax - 1)), ai.1.min(bmax - 1))
                    };
                    (E::Bin("rem", Box::new(a), Box::new(b)), iv(r.0, r.1))
                } else {
                    // With the divisor's sign; the dividend itself when it
                    // has that sign and is smaller than every divisor.
                    let r = if bi.0 > 0 && ai.0 >= 0 && ai.1 < bi.0 {
                        ai
                    } else if bi.1 < 0 && ai.1 <= 0 && ai.0 > bi.1 {
                        ai
                    } else if bi.0 > 0 {
                        (0, bi.1 - 1)
                    } else if bi.1 < 0 {
                        (bi.0 + 1, 0)
                    } else {
                        (bi.0 + 1, bi.1 - 1)
                    };
                    (E::Bin("mod", Box::new(a), Box::new(b)), iv(r.0, r.1))
                }
            }
            60..=64 => {
                let (a, ai) = self.int_expr(d);
                (E::Un("-", Box::new(a)), iv(-ai.1, -ai.0))
            }
            65..=70 => {
                let (a, ai) = self.int_expr(d);
                match self.rng.below(3) {
                    0 => {
                        let lo = if ai.0 <= 0 && 0 <= ai.1 {
                            0
                        } else {
                            ai.0.abs().min(ai.1.abs())
                        };
                        let hi = ai.0.abs().max(ai.1.abs());
                        (E::Call("absolute_value".into(), vec![a]), iv(lo, hi))
                    }
                    k => {
                        let (b, bi) = self.int_expr(d);
                        if k == 1 {
                            (
                                E::Call("minimum".into(), vec![a, b]),
                                iv(ai.0.min(bi.0), ai.1.min(bi.1)),
                            )
                        } else {
                            (
                                E::Call("maximum".into(), vec![a, b]),
                                iv(ai.0.max(bi.0), ai.1.max(bi.1)),
                            )
                        }
                    }
                }
            }
            71..=74 => self.reduction().unwrap_or_else(|| self.int_leaf()),
            75..=82 => self.element(d).unwrap_or_else(|| self.int_leaf()),
            83..=92 => self
                .call_expr(d, |t| matches!(t, Ty::Int(_)))
                .map(|(e, t)| match t {
                    Ty::Int(r) => (e, r),
                    _ => unreachable!(),
                })
                .unwrap_or_else(|| self.int_leaf()),
            _ => {
                let bits: Vec<u32> = self
                    .vars()
                    .filter_map(|(_, _, v)| match v.ty {
                        Ty::Bits(w) => Some(w),
                        _ => None,
                    })
                    .collect();
                if bits.is_empty() {
                    return self.int_leaf();
                }
                let w = *self.rng.pick(&bits);
                let b = self.bits_expr(w, d);
                // The checker gives a 64-bit pattern's number no bound.
                let hi = if w == 64 { BIG } else { (1i128 << w) - 1 };
                (E::Call("to_count".into(), vec![b]), (0, hi))
            }
        }
    }

    /// A divisor: rarely one that may be 0 (a run-time stop, L1002), and
    /// never a constant 0 (a check error).
    fn divisor(&mut self, depth: u32) -> (E, Iv) {
        for _ in 0..6 {
            let (e, i) = self.int_expr(depth);
            let constant = i.0 == i.1;
            if constant && i.0 == 0 {
                continue;
            }
            if i.0 <= 0 && 0 <= i.1 && self.rng.chance(60) {
                continue;
            }
            return (e, i);
        }
        let v = *self.rng.pick(&[2i128, 3, 7, -2, 10, 2_147_483_648]);
        (self.k(v), (v, v))
    }

    /// A reduction of an array whose lengths are known and above 0
    /// (LN-592): `xs.sum()`, `xs.count_of(k)`, `xs.maximum()`,
    /// `xs.minimum()`, or the sum of an array operation, `(xs + k).sum()`.
    fn reduction(&mut self) -> Option<(E, Iv)> {
        let arrays: Vec<(String, u64, Iv)> = self
            .vars()
            .filter_map(|(_, _, v)| match &v.ty {
                Ty::Arr(dims, r) if dims.iter().all(|d| d.is_some_and(|n| n > 0)) => {
                    let n = dims.iter().map(|d| d.unwrap_or(1)).product();
                    Some((v.name.clone(), n, *r))
                }
                _ => None,
            })
            .collect();
        if arrays.is_empty() {
            return None;
        }
        let (name, n, r) = self.rng.pick(&arrays).clone();
        let n = n as i128;
        // A for-each's item has no sizes the checker knows, so its minimum
        // may be null (LN-593): only declared arrays give a plain one.
        let declared = !name.starts_with("it");
        let pick = match self.rng.below(6) {
            3 | 4 if !declared => 0,
            k => k,
        };
        let (text, range) = match pick {
            0 | 1 => (format!("{name}.sum()"), (r.0 * n, r.1 * n)),
            2 => {
                let v = self.value_in(r);
                let k = self.k(v).render();
                (format!("{name}.count_of({k})"), (0, n))
            }
            3 => (format!("{name}.maximum()"), r),
            4 => (format!("{name}.minimum()"), r),
            _ => {
                let v = self.rng.between(-3, 3);
                let k = self.k(v).render();
                let e = (r.0 + v, r.1 + v);
                (format!("({name} + {k}).sum()"), (e.0 * n, e.1 * n))
            }
        };
        if !fits(range) {
            return None;
        }
        Some((E::raw(text), iv(range.0, range.1)))
    }

    /// An array element `xs[first + i]`, or `grid[row: ...][col: ...]`.
    fn element(&mut self, depth: u32) -> Option<(E, Iv)> {
        let arrays: Vec<(String, Vec<Option<u64>>, Iv)> = self
            .vars()
            .filter_map(|(_, _, v)| match &v.ty {
                Ty::Arr(dims, r) => Some((v.name.clone(), dims.clone(), *r)),
                _ => None,
            })
            .collect();
        if arrays.is_empty() {
            return None;
        }
        let (name, dims, r) = self.rng.pick(&arrays).clone();
        let base = E::raw(name.clone());
        let parts = if dims.len() == 1 {
            vec![Ix {
                dim: None,
                pos: self.position(dims[0], &base, None, depth),
                len: None,
            }]
        } else {
            vec![
                Ix {
                    dim: Some("row".into()),
                    pos: self.position(dims[0], &base, Some("row"), depth),
                    len: None,
                },
                Ix {
                    dim: Some("col".into()),
                    pos: self.position(dims[1], &base, Some("col"), depth),
                    len: None,
                },
            ]
        };
        let parts = self.any_order(parts);
        Some((E::Index(Box::new(base), parts), r))
    }

    /// A position in a dimension of `len` elements (`None`: unknown):
    /// usually inside it, sometimes perhaps not (a run-time stop, L1001).
    fn position(&mut self, len: Option<u64>, base: &E, dim: Option<&str>, depth: u32) -> Pos {
        let length = || E::Len(Box::new(base.clone()), dim.map(String::from));
        match len {
            Some(n) if n > 0 => match self.rng.below(100) {
                0..=34 => {
                    let k = self.rng.between(0, n as i128 - 1);
                    if k == 0 {
                        Pos::First(None)
                    } else {
                        Pos::First(Some(Box::new(self.k(k))))
                    }
                }
                35..=49 => {
                    let k = self.rng.between(0, n as i128 - 1);
                    if k == 0 {
                        Pos::Last(None)
                    } else {
                        Pos::Last(Some(Box::new(self.k(k))))
                    }
                }
                50..=69 => {
                    let (e, _) = self.int_expr(depth.min(1));
                    let m = self.k(n as i128);
                    Pos::First(Some(Box::new(E::Bin("mod", Box::new(e), Box::new(m)))))
                }
                70..=84 => {
                    let loops: Vec<String> = self
                        .ctxs
                        .iter()
                        .filter(|c| c.passes.is_some_and(|p| p <= n))
                        .map(|c| c.name.clone())
                        .collect();
                    if loops.is_empty() {
                        Pos::First(None)
                    } else {
                        let c = self.rng.pick(&loops).clone();
                        Pos::First(Some(Box::new(E::raw(format!("{c}.restarts()")))))
                    }
                }
                _ => {
                    let (e, _) = self.int_expr(depth.min(1));
                    Pos::First(Some(Box::new(e)))
                }
            },
            _ => match self.rng.below(4) {
                0 => Pos::First(None),
                1 => Pos::Last(None),
                2 => {
                    let (e, _) = self.int_expr(0);
                    Pos::First(Some(Box::new(E::Bin(
                        "mod",
                        Box::new(e),
                        Box::new(length()),
                    ))))
                }
                _ => {
                    let (e, _) = self.int_expr(0);
                    Pos::First(Some(Box::new(e)))
                }
            },
        }
    }

    /// A call of a routine whose result `want` accepts, with arguments
    /// for its parameters, if one is within the budget.
    fn call_expr(&mut self, depth: u32, want: impl Fn(&Ty) -> bool) -> Option<(E, Ty)> {
        let in_function = self.kind == Kind::Function;
        let ok: Vec<Sig> = self
            .sigs
            .iter()
            .filter(|s| s.function && s.result.as_ref().is_some_and(&want))
            .filter(|s| self.cost + self.mult * s.cost <= BUDGET)
            .cloned()
            .collect();
        let _ = in_function;
        if ok.is_empty() {
            return None;
        }
        let s = self.rng.pick(&ok).clone();
        let args = self.arguments(&s, depth)?;
        self.cost += self.mult * s.cost;
        Some((E::Call(s.name.clone(), args), s.result.clone().unwrap()))
    }

    fn arguments(&mut self, s: &Sig, depth: u32) -> Option<Vec<E>> {
        let mut args = Vec::new();
        for (_, t) in &s.params {
            args.push(self.value_of(t, depth.min(2))?);
        }
        Some(args)
    }

    /// A value of type `t`, for an argument or a store; a whole number
    /// overlaps the range.
    fn value_of(&mut self, t: &Ty, depth: u32) -> Option<E> {
        Some(match t {
            Ty::Int(r) => self.int_into(*r, depth),
            Ty::NInt(r) => {
                if self.rng.chance(25) {
                    E::raw("null")
                } else {
                    self.int_into(*r, depth)
                }
            }
            Ty::Flag => self.flag_expr(depth),
            // A bit-pattern literal takes the width of where it goes, on
            // every engine (LN-1180).
            Ty::Bits(_) if self.rng.chance(12) => E::raw(*self.rng.pick(&["0x0", "0x1"])),
            Ty::Bits(w) => self.bits_expr(*w, depth),
            Ty::Text(cap) => self.text_value(*cap),
            Ty::Choice(c) => self.choice_value(*c),
            Ty::NChoice(c) => {
                if self.rng.chance(25) {
                    E::raw("null")
                } else {
                    self.choice_value(*c)
                }
            }
            Ty::Rec(r) => {
                let same: Vec<String> = self
                    .vars()
                    .filter(|(_, _, v)| v.ty == Ty::Rec(*r))
                    .map(|(_, _, v)| v.name.clone())
                    .collect();
                if same.is_empty() {
                    return None;
                }
                E::raw(self.rng.pick(&same).clone())
            }
            Ty::Arr(dims, r) => self.array_value(dims.len(), *r)?,
        })
    }

    /// A whole-number expression for a destination of range `r`: it
    /// overlaps the range (perhaps only partly), never wholly outside.
    fn int_into(&mut self, r: Iv, depth: u32) -> E {
        for _ in 0..8 {
            let (e, i) = self.int_expr(depth);
            if overlaps(i, r) {
                return e;
            }
        }
        let v = self.value_in(r);
        self.k(v)
    }

    /// An array (or a view of one) with `dims` dimensions whose elements
    /// fit `r`, for an array parameter.
    fn array_value(&mut self, dims: usize, r: Iv) -> Option<E> {
        let arrays: Vec<(String, Vec<Option<u64>>, Iv)> = self
            .vars()
            .filter_map(|(_, _, v)| match &v.ty {
                Ty::Arr(d, er) if er.0 >= r.0 && er.1 <= r.1 => {
                    Some((v.name.clone(), d.clone(), *er))
                }
                _ => None,
            })
            .collect();
        let fitting: Vec<_> = arrays
            .iter()
            .filter(|(_, d, _)| d.len() == dims || (dims == 1 && d.len() == 2))
            .cloned()
            .collect();
        if fitting.is_empty() {
            return None;
        }
        let (name, d, _) = self.rng.pick(&fitting).clone();
        let base = E::raw(name);
        Some(if d.len() == dims {
            if self.rng.chance(60) {
                base
            } else {
                self.view(&base, &d, false)
            }
        } else {
            // A row or a column of a grid, as a one-dimensional array.
            let (fixed, free) = if self.rng.chance(50) { (0, 1) } else { (1, 0) };
            let names = ["row", "col"];
            let mut parts = vec![
                Ix {
                    dim: Some(names[0].into()),
                    pos: Pos::All,
                    len: None,
                },
                Ix {
                    dim: Some(names[1].into()),
                    pos: Pos::All,
                    len: None,
                },
            ];
            parts[fixed].pos = self.position(d[fixed], &base, Some(names[fixed]), 0);
            let _ = free;
            let parts = self.any_order(parts);
            E::Index(Box::new(base), parts)
        })
    }

    /// A view of an array that keeps its dimensions: `xs[first + a .. first + a + (b - 1)]`.
    fn view(&mut self, base: &E, dims: &[Option<u64>], nonempty: bool) -> E {
        let names = ["row", "col"];
        let mut parts = Vec::new();
        for (k, n) in dims.iter().enumerate() {
            let dim = (dims.len() > 1).then(|| names[k].to_string());
            let part = match n {
                Some(n) if self.rng.chance(85) || nonempty => {
                    let least = i128::from(nonempty);
                    let a = self.rng.between(0, *n as i128 - least);
                    let b = self.rng.between(least, *n as i128 - a);
                    let pos = if a == 0 {
                        Pos::First(None)
                    } else {
                        Pos::First(Some(Box::new(self.k(a))))
                    };
                    if self.rng.chance(20) {
                        Ix {
                            dim,
                            pos,
                            len: Some(Box::new(E::raw("all"))),
                        }
                    } else {
                        Ix {
                            dim,
                            pos,
                            len: Some(Box::new(self.k(b))),
                        }
                    }
                }
                _ => {
                    let (a, ai) = self.int_expr(0);
                    let (b, bi) = self.int_expr(0);
                    // A length that may be 0 (LN-410) only when asked.
                    let (b, bi) = if nonempty && bi.0 <= 0 {
                        (E::raw("1__count_i"), (1, 1))
                    } else if bi.1 < 0 {
                        // A length certain to be negative: written as a
                        // number, its end is before its start, a check
                        // error (L0232, LN-010).
                        (E::raw("0"), (0, 0))
                    } else {
                        (b, bi)
                    };
                    // A view that may fit: one certain to go past an
                    // array of known size is a check error (L0726).
                    let past = n.is_some_and(|n| {
                        let n = n as i128;
                        ai.1 < 0 || ai.0 > n || bi.1 < 0 || ai.0.saturating_add(bi.0) > n
                    });
                    let (a, b) = if past {
                        (
                            E::raw("0"),
                            E::raw(if nonempty { "1__count_i" } else { "0" }),
                        )
                    } else {
                        (a, b)
                    };
                    Ix {
                        dim,
                        pos: Pos::First(Some(Box::new(a))),
                        len: Some(Box::new(b)),
                    }
                }
            };
            // `first for all` is written `all` (L0823).
            let part =
                if part.pos == Pos::First(None) && part.len.as_deref() == Some(&E::raw("all")) {
                    Ix {
                        dim: part.dim,
                        pos: Pos::All,
                        len: None,
                    }
                } else {
                    part
                };
            parts.push(part);
        }
        // A view of every whole dimension is the array itself (L0823).
        if parts.iter().all(|p| p.pos == Pos::All) {
            return base.clone();
        }
        let parts = self.any_order(parts);
        E::Index(Box::new(base.clone()), parts)
    }

    fn bits_leaf(&mut self, w: u32) -> E {
        let vars: Vec<String> = self
            .vars()
            .filter(|(_, _, v)| v.ty == Ty::Bits(w))
            .map(|(_, _, v)| v.name.clone())
            .collect();
        if !vars.is_empty() && self.rng.chance(60) {
            return E::raw(self.rng.pick(&vars).clone());
        }
        let mask = if w == 64 { u64::MAX } else { (1u64 << w) - 1 };
        let v = match self.rng.below(6) {
            0 => 0,
            1 => mask,
            2 => 1u64 << (w - 1),
            3 => 1,
            4 => (1u64 << (w - 1)) - 1,
            _ => self.rng.next() & mask,
        };
        if let Some((n, _, _)) = self
            .bits_consts
            .iter()
            .find(|(_, cw, cv)| *cw == w && *cv == v)
        {
            return E::raw(n.clone());
        }
        let n = self.fresh();
        let name = format!("B{n}__BITS{w}");
        self.bits_consts.push((name.clone(), w, v));
        E::raw(name)
    }

    fn bits_expr(&mut self, w: u32, depth: u32) -> E {
        if depth == 0 {
            return self.bits_leaf(w);
        }
        let d = depth - 1;
        match self.rng.below(10) {
            0..=2 => self.bits_leaf(w),
            3 => {
                let op = *self.rng.pick(&["+%", "*%", "and", "or", "xor"]);
                E::Chain(op, vec![self.bits_expr(w, d), self.bits_expr(w, d)])
            }
            4 => E::Bin(
                "-%",
                Box::new(self.bits_expr(w, d)),
                Box::new(self.bits_expr(w, d)),
            ),
            5 => E::Un("not", Box::new(self.bits_expr(w, d))),
            6 | 7 => {
                let op = *self.rng.pick(&["<<", ">>", "<<%", ">>%"]);
                let amount = if self.rng.chance(70) {
                    let v = *self.rng.pick(&[
                        1i128,
                        3,
                        7,
                        (w - 1) as i128,
                        w as i128,
                        (w + 1) as i128,
                        64,
                        65,
                    ]);
                    self.k(v)
                } else {
                    self.int_expr(0).0
                };
                E::Bin(op, Box::new(self.bits_expr(w, d)), Box::new(amount))
            }
            _ => {
                let (e, _) = self.int_expr(d.min(1));
                E::Call(format!("to_bits{w}"), vec![e])
            }
        }
    }

    fn text_value(&mut self, cap: u32) -> E {
        let mut s = String::new();
        let n = self.rng.below(cap as u64 + 1);
        for _ in 0..n {
            // Now and then a space: trailing spaces are data (LN-195).
            if self.rng.chance(10) {
                s.push(' ');
            } else {
                s.push((b'a' + self.rng.below(26) as u8) as char);
            }
        }
        E::raw(format!("\"{s}\""))
    }

    fn choice_value(&mut self, c: usize) -> E {
        let vars: Vec<String> = self
            .vars()
            .filter(|(_, _, v)| v.ty == Ty::Choice(c) || (v.ty == Ty::NChoice(c) && v.present))
            .map(|(_, _, v)| v.name.clone())
            .collect();
        if !vars.is_empty() && self.rng.chance(30) {
            return E::raw(self.rng.pick(&vars).clone());
        }
        let m = self.rng.pick(&self.choices[c].members).clone();
        E::raw(m)
    }

    pub(crate) fn flag_expr(&mut self, depth: u32) -> E {
        let d = depth.saturating_sub(1);
        let r = self.rng.below(100);
        match r {
            0..=39 => self.comparison(d),
            40..=49 if depth > 0 => {
                // `xor` is for bit patterns only.
                let op = *self.rng.pick(&["and", "or"]);
                let n = 2 + self.rng.below(2) as usize;
                E::Chain(op, (0..n).map(|_| self.flag_expr(d)).collect())
            }
            50..=54 if depth > 0 => E::Un("not", Box::new(self.flag_expr(d))),
            55..=64 => {
                let flags: Vec<String> = self
                    .vars()
                    .filter(|(_, _, v)| v.ty == Ty::Flag)
                    .map(|(_, _, v)| v.name.clone())
                    .collect();
                if flags.is_empty() {
                    self.comparison(d)
                } else {
                    E::raw(self.rng.pick(&flags).clone())
                }
            }
            65..=72 => {
                let nullables: Vec<String> = self
                    .vars()
                    .filter(|(_, _, v)| v.ty.is_nullable())
                    .map(|(_, _, v)| v.name.clone())
                    .collect();
                if nullables.is_empty() {
                    self.comparison(d)
                } else {
                    let n = self.rng.pick(&nullables).clone();
                    E::IsNull(Box::new(E::raw(n)), self.rng.chance(50))
                }
            }
            73..=79 => {
                // Choices, records, texts, and bit patterns compare whole;
                // the members of an ordered choice by their order too
                // (LN-300), and through `minimum` and `maximum`.
                let mut pairs: Vec<(E, E)> = Vec::new();
                let mut ordered_pairs: Vec<(E, E)> = Vec::new();
                let vars: Vec<(String, Ty)> = self
                    .vars()
                    .map(|(_, _, v)| (v.name.clone(), v.ty.clone()))
                    .collect();
                for (n, t) in &vars {
                    match t {
                        Ty::Choice(c) if self.choices[*c].ordered => {
                            let m = if self.rng.chance(30) {
                                // Members, or names that are never null.
                                let mut plain: Vec<String> = vars
                                    .iter()
                                    .filter(|(_, u)| u == t)
                                    .map(|(m, _)| m.clone())
                                    .collect();
                                plain.extend(self.choices[*c].members.iter().cloned());
                                let a = self.rng.pick(&plain).clone();
                                let b = self.rng.pick(&plain).clone();
                                let f = *self.rng.pick(&["minimum", "maximum"]);
                                E::Call(f.into(), vec![E::raw(a), E::raw(b)])
                            } else {
                                self.choice_value(*c)
                            };
                            ordered_pairs.push((E::raw(n.clone()), m));
                        }
                        Ty::Choice(c) => {
                            let m = self.choice_value(*c);
                            pairs.push((E::raw(n.clone()), m));
                        }
                        Ty::NChoice(c) if self.present(n) => {
                            let m = self.choice_value(*c);
                            pairs.push((m, E::raw(n.clone())));
                        }
                        Ty::Bits(w) => {
                            let b = self.bits_expr(*w, 1);
                            pairs.push((E::raw(n.clone()), b));
                        }
                        Ty::Rec(_) | Ty::Text(_) => {
                            for (m, u) in &vars {
                                if u == t && m != n {
                                    pairs.push((E::raw(n.clone()), E::raw(m.clone())));
                                }
                            }
                        }
                        _ => {}
                    }
                }
                if !ordered_pairs.is_empty() && (pairs.is_empty() || self.rng.chance(50)) {
                    let (a, b) = self.rng.pick(&ordered_pairs).clone();
                    let op = *self.rng.pick(&["==", "!=", "<", "<=", ">", ">="]);
                    return E::Bin(op, Box::new(a), Box::new(b));
                }
                if pairs.is_empty() {
                    return self.comparison(d);
                }
                let (a, b) = self.rng.pick(&pairs).clone();
                let op = if self.rng.chance(50) { "==" } else { "!=" };
                E::Bin(op, Box::new(a), Box::new(b))
            }
            80..=87 => self
                .call_expr(d, |t| *t == Ty::Flag)
                .map(|(e, _)| e)
                .unwrap_or_else(|| self.comparison(d)),
            88..=89 => E::raw(if self.rng.chance(50) { "true" } else { "false" }),
            _ => self.comparison(d),
        }
    }

    fn comparison(&mut self, depth: u32) -> E {
        let (a, _) = self.int_expr(depth);
        let (b, _) = self.int_expr(depth);
        let op = *self.rng.pick(&["==", "!=", "<", "<=", ">", ">="]);
        E::Bin(op, Box::new(a), Box::new(b))
    }

    /// A condition for an arm or a guard: never a bare `true` or `false`,
    /// whose arms the checker might treat as certain.
    fn condition(&mut self) -> E {
        loop {
            let e = self.flag_expr(2);
            if !matches!(&e, E::Raw(s) if s == "true" || s == "false") {
                return e;
            }
        }
    }

    /// Narrow the variables a condition compares, as the checker does:
    /// `x < e` gives `x` at most `e`'s largest value less one. Also proves
    /// a nullable present for `x is not null`. Narrowing more than the
    /// checker is safe: it only makes stores look less in range.
    fn narrow(&mut self, cond: &E, holds: bool) {
        match cond {
            E::Chain("and", xs) if holds => {
                for x in xs.clone() {
                    self.narrow(&x, true);
                }
            }
            E::Chain("or", xs) if !holds => {
                for x in xs.clone() {
                    self.narrow(&x, false);
                }
            }
            E::Un("not", x) => self.narrow(&x.clone(), !holds),
            E::IsNull(x, not) => {
                if let E::Raw(n) = x.as_ref() {
                    if holds == *not {
                        if let Some((fi, vi)) = self.find_var(n) {
                            let cur = self.frames[fi].vars[vi].cur;
                            self.set_state(fi, vi, cur, true, false);
                        }
                    }
                }
            }
            E::Bin(op, a, b) => {
                let op = if holds {
                    *op
                } else {
                    match *op {
                        "<" => ">=",
                        "<=" => ">",
                        ">" => "<=",
                        ">=" => "<",
                        "==" => "!=",
                        "!=" => "==",
                        o => o,
                    }
                };
                let ai = self.interval_of(a);
                let bi = self.interval_of(b);
                if let (E::Raw(n), Some(bi)) = (a.as_ref(), bi) {
                    self.narrow_var(n, op, bi);
                }
                let flipped = match op {
                    "<" => ">",
                    "<=" => ">=",
                    ">" => "<",
                    ">=" => "<=",
                    o => o,
                };
                if let (E::Raw(n), Some(ai)) = (b.as_ref(), ai) {
                    self.narrow_var(n, flipped, ai);
                }
            }
            _ => {}
        }
    }

    fn narrow_var(&mut self, name: &str, op: &str, other: Iv) {
        let Some((fi, vi)) = self.find_var(name) else {
            return;
        };
        let v = self.frames[fi].vars[vi].clone();
        if !matches!(v.ty, Ty::Int(_)) && !(matches!(v.ty, Ty::NInt(_)) && v.present) {
            return;
        }
        let (lo, hi) = v.cur;
        let (nlo, nhi) = match op {
            "<" => (lo, hi.min(other.1 - 1)),
            "<=" => (lo, hi.min(other.1)),
            ">" => (lo.max(other.0 + 1), hi),
            ">=" => (lo.max(other.0), hi),
            "==" => (lo.max(other.0), hi.min(other.1)),
            _ => (lo, hi),
        };
        if nlo <= nhi {
            self.set_state(fi, vi, (nlo, nhi), v.present, v.assignable);
        }
    }

    /// The interval of an expression made of names and constants (what
    /// `narrow` needs), if it can tell.
    fn interval_of(&self, e: &E) -> Option<Iv> {
        match e {
            E::Raw(s) => {
                if let Some((_, _, v)) = self.vars().find(|(_, _, v)| v.name == *s) {
                    return match v.ty {
                        Ty::Int(_) | Ty::NInt(_) => Some(v.cur),
                        _ => None,
                    };
                }
                if let Some((_, v, _)) = self.consts.iter().find(|(n, _, _)| n == s) {
                    return Some((*v, *v));
                }
                match s.as_str() {
                    "0" => Some((0, 0)),
                    "1__count_i" => Some((1, 1)),
                    _ => self
                        .int_leaves()
                        .into_iter()
                        .find(|(x, _)| x == e)
                        .map(|(_, i)| i),
                }
            }
            E::Un("-", x) => self.interval_of(x).map(|(lo, hi)| iv(-hi, -lo)),
            _ => self
                .int_leaves()
                .into_iter()
                .find(|(x, _)| x == e)
                .map(|(_, i)| i),
        }
    }

    /// Whether `e` reads a value with no calculated range (the length of
    /// an array of any length, a 64-bit pattern's number), so a `range ?`
    /// of it is L0723 whatever the arithmetic around it.
    fn unbounded(&self, e: &E) -> bool {
        let leaves = self.int_leaves();
        let mut stack = vec![e];
        while let Some(x) = stack.pop() {
            if leaves
                .iter()
                .any(|(l, i)| l == x && (i.0 <= -BIG || i.1 >= BIG))
            {
                return true;
            }
            if let E::Call(f, args) = x {
                if f == "to_count"
                    && args
                        .iter()
                        .any(|a| a.render().to_uppercase().contains("BITS64"))
                {
                    return true;
                }
            }
            stack.extend(x.children());
        }
        false
    }

    /// Whether `e` is constant arithmetic: only literals and module
    /// constants.
    fn is_constant(&self, e: &E) -> bool {
        match e {
            E::Raw(s) => {
                // A number, bare or named (`-1__count_i`, LN-1144).
                let digits = s.trim_start_matches('-');
                let digits = digits.split_once("__").map_or(digits, |(d, _)| d);
                (!digits.is_empty() && digits.chars().all(|c| c.is_ascii_digit() || c == '_'))
                    || self.consts.iter().any(|(n, _, _)| n == s)
                    || self.known.iter().any(|(n, _)| n == s)
                    || self.bits_consts.iter().any(|(n, _, _)| n == s)
            }
            E::Un(_, _) | E::Bin(..) | E::Chain(..) | E::Div(..) => {
                e.children().into_iter().all(|c| self.is_constant(c))
            }
            _ => false,
        }
    }

    /// Whether the checker may work `e` out when checking: a constant,
    /// or one made with a capacity, which is constant for a declared size.
    fn maybe_constant(&self, e: &E) -> bool {
        match e {
            E::Len(..) => true,
            E::Un(_, _) | E::Bin(..) | E::Chain(..) | E::Div(..) => {
                e.children().into_iter().all(|c| self.maybe_constant(c))
            }
            _ => self.is_constant(e),
        }
    }

    /// What the checker works out for `e` when checking (`fold_constant`,
    /// LN-1693): `None` if it isn't constant arithmetic of literals,
    /// constants and capacities; `Some(Err(()))` if a step leaves 64 bits
    /// or divides by 0, which is L0625 in a constant's value; otherwise
    /// its value, with the engines' arithmetic (`semantics`).
    fn folded(&self, e: &E) -> Option<Result<i128, ()>> {
        use crate::ast::{BinOp, Rounding};
        let fits = |v: i128| i64::try_from(v).is_ok();
        let step = |op: BinOp, a: i128, b: i128| -> Result<i128, ()> {
            if !fits(a) || !fits(b) {
                return Err(());
            }
            match crate::semantics::binary(op, a as i64, b as i64) {
                Some(Ok(v)) => Ok(i128::from(v)),
                _ => Err(()),
            }
        };
        match e {
            E::Raw(s) => {
                if let Some((_, v, _)) = self.consts.iter().find(|(n, _, _)| n == s) {
                    return Some(if fits(*v) { Ok(*v) } else { Err(()) });
                }
                if let Some((_, v)) = self.known.iter().find(|(n, _)| n == s) {
                    return Some(Ok(*v));
                }
                let (neg, rest) = match s.strip_prefix('-') {
                    Some(r) => (true, r),
                    None => (false, s.as_str()),
                };
                let digits = rest.split_once("__").map_or(rest, |(d, _)| d);
                if digits.is_empty() || !digits.chars().all(|c| c.is_ascii_digit() || c == '_') {
                    return None;
                }
                let v: i128 = digits.replace('_', "").parse().ok()?;
                Some(Ok(if neg { -v } else { v }))
            }
            E::Len(..) => self
                .int_leaves()
                .into_iter()
                .find(|(x, _)| x == e)
                .and_then(|(_, i)| (i.0 == i.1 && i.1 < BIG).then_some(Ok(i.0))),
            E::Un("-", x) => Some(self.folded(x)?.and_then(|v| {
                let n = -v;
                if fits(v) && fits(n) {
                    Ok(n)
                } else {
                    Err(())
                }
            })),
            E::Bin(op, a, b) => {
                let op = match *op {
                    "-" => BinOp::Sub,
                    "rem" => BinOp::Rem,
                    "mod" => BinOp::Mod,
                    _ => return None,
                };
                let (a, b) = (self.folded(a)?, self.folded(b)?);
                Some(a.and_then(|a| b.and_then(|b| step(op, a, b))))
            }
            E::Chain(op, xs) => {
                let op = match *op {
                    "+" => BinOp::Add,
                    "*" => BinOp::Mul,
                    _ => return None,
                };
                let mut vals = Vec::new();
                for x in xs {
                    vals.push(self.folded(x)?);
                }
                let mut acc = vals[0];
                for v in &vals[1..] {
                    acc = acc.and_then(|a| v.and_then(|b| step(op, a, b)));
                }
                Some(acc)
            }
            E::Div(a, b, m) => {
                let r = Rounding::from_method(m)?;
                let (a, b) = (self.folded(a)?, self.folded(b)?);
                Some(a.and_then(|a| b.and_then(|b| step(BinOp::Div(r), a, b))))
            }
            _ => None,
        }
    }

    // ----- statements -----

    fn write_stmt(&mut self) -> S {
        let id = self.id();
        // A frame's byte, a whole number (LN-292): in a hole, which holds
        // a call or an element as it is (LN-1240).
        if let Some(e) = self.wire_byte() {
            return self.written_number(id, e);
        }
        if self.rng.chance(45) {
            let (mut e, _) = self.int_expr(2);
            // A constant expression is worked out when checking, where a
            // step past 64 bits or a division by zero is an error
            // (L0625, LN-1693), not a stop: write a leaf instead.
            if self.maybe_constant(&e) && !matches!(e, E::Raw(_)) {
                e = self.int_leaf().0;
            }
            return self.written_number(id, e);
        }
        // A text with holes: whole numbers, fields, and texts.
        let mut holes: Vec<String> = Vec::new();
        for (_, _, v) in self.vars() {
            match &v.ty {
                Ty::Int(_) | Ty::Text(_) => holes.push(v.name.clone()),
                // An element, as it is (LN-1240).
                Ty::Arr(dims, _) if dims.len() == 1 && dims[0].is_some_and(|n| n > 0) => {
                    holes.push(format!("{}[first]", v.name));
                    holes.push(format!("{}[last]", v.name));
                }
                Ty::NInt(_) if v.present => holes.push(v.name.clone()),
                Ty::Rec(r) => {
                    for (f, t) in &self.recs[*r].fields {
                        if matches!(t, Ty::Int(_)) {
                            holes.push(format!("{}.{f}", v.name));
                        }
                    }
                }
                _ => {}
            }
        }
        let mut s = String::new();
        let n = 1 + self.rng.below(3);
        for k in 0..n {
            if k > 0 {
                s.push(' ');
            }
            s.push_str(self.rng.pick(WORDS));
            if !holes.is_empty() && self.rng.chance(75) {
                let h = self.rng.pick(&holes).clone();
                let _ = write!(s, "={{{h}}}");
            }
        }
        if self.rng.chance(10) {
            s.push_str(" {{}}");
        }
        s.push_str("\\n");
        S::Write {
            id,
            value: E::raw(format!("\"{s}\"")),
        }
    }

    /// `write_output` of a whole number (LN-292): a call, an element, or a
    /// name in a hole as it is (LN-1240); anything with an operator or a
    /// record literal is named first, in a block of its own (R97).
    fn written_number(&mut self, id: u32, e: E) -> S {
        let text = e.render();
        if hole_holds(&text) {
            return S::Write {
                id,
                value: E::Hole(Box::new(e)),
            };
        }
        let n = self.fresh();
        let (ctx, shown) = (format!("context_w{n}"), format!("SHOWN_{n}__COUNT_I"));
        let block = Block {
            decls: vec![S::Decl {
                id: self.id(),
                kw: "constant",
                name: shown.clone(),
                shape: String::new(),
                range: String::new(),
                init: Some(Init::E(e)),
            }],
            stmts: vec![
                S::Write {
                    id: self.id(),
                    value: E::raw(format!("\"{{{shown}}}\"")),
                },
                S::Exit {
                    id: self.id(),
                    kw: "leave",
                    target: Some(ctx.clone()),
                    value: None,
                    guard: None,
                },
            ],
        };
        // Its `leave` goes on after it, as a block context's does.
        self.last_falls = true;
        S::Ctx {
            id,
            name: ctx,
            body: Ctx::Block(block),
        }
    }

    /// Stores into something assignable: a variable, an element, a field,
    /// a whole array, or a view.
    fn assign_stmt(&mut self) -> Option<S> {
        let targets: Vec<(String, Ty)> = self
            .vars()
            .filter(|(_, _, v)| v.assignable)
            .map(|(_, _, v)| (v.name.clone(), v.ty.clone()))
            .collect();
        if targets.is_empty() {
            return None;
        }
        let (name, ty) = self.rng.pick(&targets).clone();
        let id = self.id();
        let place = E::raw(name.clone());
        let s = match &ty {
            Ty::Int(r) => S::Assign {
                id,
                place,
                value: Init::E(self.int_into(*r, 3)),
            },
            Ty::NInt(r) => {
                let v = if self.rng.chance(30) {
                    E::raw("null")
                } else {
                    self.int_into(*r, 2)
                };
                S::Assign {
                    id,
                    place,
                    value: Init::E(v),
                }
            }
            Ty::Rec(ri) => {
                let ri = *ri;
                let fields = self.recs[ri].fields.clone();
                // A `wire` record, sent through its encoding and back.
                if let Some(round_trip) = self.wire_round_trip(ri) {
                    return Some(S::Assign {
                        id,
                        place,
                        value: round_trip,
                    });
                }
                if self.rng.chance(60) {
                    let (f, ft) = self.rng.pick(&fields).clone();
                    let v = self.value_of(&ft, 2)?;
                    S::Assign {
                        id,
                        place: E::Field(Box::new(place), f),
                        value: Init::E(v),
                    }
                } else {
                    S::Assign {
                        id,
                        place,
                        value: self.record_value(ri)?,
                    }
                }
            }
            Ty::Arr(dims, r) => {
                let r = *r;
                let dims = dims.clone();
                if self.rng.chance(15) {
                    if let Some(value) = self.array_operation(&name, &dims, r) {
                        self.stored(&name);
                        return Some(S::Assign {
                            id,
                            place,
                            value: Init::E(value),
                        });
                    }
                }
                match self.rng.below(10) {
                    0..=5 => {
                        let (el, _) = self.element_of(&name, &dims);
                        S::Assign {
                            id,
                            place: el,
                            value: Init::E(self.int_into(r, 2)),
                        }
                    }
                    6 | 7 => S::Assign {
                        id,
                        place,
                        value: Init::Fill(self.int_into(r, 1)),
                    },
                    _ => {
                        let nonempty = !self.rng.chance(5);
                        let view = self.view(&place, &dims, nonempty);
                        S::Assign {
                            id,
                            place: view,
                            value: Init::Fill(self.int_into(r, 1)),
                        }
                    }
                }
            }
            t => S::Assign {
                id,
                place,
                value: Init::E(self.value_of(&t.clone(), 2)?),
            },
        };
        self.stored(&name);
        Some(s)
    }

    /// An array operation (LN-590) for the whole array `name`: itself,
    /// or another array of its shape, with a constant beside it, or the
    /// two added, element by element; one whose every element is certain
    /// to leave the range is never made (L0724).
    fn array_operation(&mut self, name: &str, dims: &[Option<u64>], r: Iv) -> Option<E> {
        let others: Vec<(String, Iv)> = self
            .vars()
            .filter_map(|(_, _, v)| match &v.ty {
                Ty::Arr(d, er) if d.as_slice() == dims && dims.iter().all(Option::is_some) => {
                    Some((v.name.clone(), *er))
                }
                _ => None,
            })
            .collect();
        let (other, oi) = if others.is_empty() {
            (name.to_string(), r)
        } else {
            self.rng.pick(&others).clone()
        };
        let (e, ei) = match self.rng.below(4) {
            0 => {
                let v = self.rng.between(-3, 3);
                (
                    E::Chain("+", vec![E::raw(other.clone()), self.k(v)]),
                    (oi.0 + v, oi.1 + v),
                )
            }
            1 => {
                let v = self.rng.between(-3, 3);
                (
                    E::Bin("-", Box::new(E::raw(other.clone())), Box::new(self.k(v))),
                    (oi.0 - v, oi.1 - v),
                )
            }
            2 => (
                E::Chain("+", vec![E::raw(name.to_string()), E::raw(other.clone())]),
                (r.0 + oi.0, r.1 + oi.1),
            ),
            _ => (
                E::Bin(
                    "-",
                    Box::new(E::raw(name.to_string())),
                    Box::new(E::raw(other.clone())),
                ),
                (r.0 - oi.1, r.1 - oi.0),
            ),
        };
        (fits(ei) && overlaps(ei, r)).then_some(e)
    }

    fn element_of(&mut self, name: &str, dims: &[Option<u64>]) -> (E, ()) {
        let base = E::raw(name.to_string());
        let parts = if dims.len() == 1 {
            vec![Ix {
                dim: None,
                pos: self.position(dims[0], &base, None, 1),
                len: None,
            }]
        } else {
            vec![
                Ix {
                    dim: Some("row".into()),
                    pos: self.position(dims[0], &base, Some("row"), 1),
                    len: None,
                },
                Ix {
                    dim: Some("col".into()),
                    pos: self.position(dims[1], &base, Some("col"), 1),
                    len: None,
                },
            ]
        };
        let parts = self.any_order(parts);
        (E::Index(Box::new(base), parts), ())
    }

    /// Named parts in a random order (LN-2600): an index names the
    /// dimensions it fixes or narrows in any order. One part, or parts
    /// without names, keep theirs.
    fn any_order(&mut self, mut parts: Vec<Ix>) -> Vec<Ix> {
        if parts.len() < 2 || parts.iter().any(|p| p.dim.is_none()) {
            return parts;
        }
        for k in (1..parts.len()).rev() {
            let j = self.order_rng.below(k as u64 + 1) as usize;
            parts.swap(k, j);
        }
        parts
    }

    fn record_value(&mut self, ri: usize) -> Option<Init> {
        let fields = self.recs[ri].fields.clone();
        let mut out = Vec::new();
        for (f, t) in fields {
            out.push((f, self.value_of(&t, 1)?));
        }
        Some(Init::Rec(self.recs[ri].name.clone(), out))
    }

    /// A declaration at the start of a block, of a random type.
    fn decl(&mut self) -> Option<S> {
        let n = self.fresh();
        let id = self.id();
        let r = self.rng.below(100);
        let s = match r {
            0..=37 => {
                let range = self.pick_range();
                let name = format!("v{n}__count_i");
                if self.rng.chance(12) {
                    // Declared with no value, assigned before it is read
                    // (R112): the caller assigns it first thing.
                    self.add_var(name.clone(), Ty::Int(range), true);
                    self.frames
                        .last_mut()
                        .unwrap()
                        .vars
                        .last_mut()
                        .unwrap()
                        .ready = false;
                    return Some(S::Decl {
                        id,
                        kw: "variable",
                        name,
                        shape: String::new(),
                        range: int_range_text(range),
                        init: None,
                    });
                }
                let init = self.int_into(range, 3);
                self.add_var(name.clone(), Ty::Int(range), true);
                S::Decl {
                    id,
                    kw: "variable",
                    name,
                    shape: String::new(),
                    range: int_range_text(range),
                    init: Some(Init::E(init)),
                }
            }
            38..=45 => {
                // A local constant, computed when the program runs, or
                // worked out when checking: constant arithmetic and
                // capacities are folded then, where a step past 64 bits
                // or a zero divisor is L0625 (LN-1693), so only one that
                // folds is kept.
                let (mut e, mut i) = self.int_expr(3);
                for _ in 0..6 {
                    if !self.maybe_constant(&e) || matches!(self.folded(&e), Some(Ok(_))) {
                        break;
                    }
                    (e, i) = self.int_expr(3);
                }
                if self.maybe_constant(&e) && !matches!(self.folded(&e), Some(Ok(_))) {
                    let v = self.pick_value();
                    (e, i) = (self.k(v), (v, v));
                }
                let name = format!("C{n}__COUNT_I");
                if let Some(Ok(v)) = self.folded(&e) {
                    self.known.push((name.clone(), v));
                    i = (v, v);
                }
                // A constant of a value with no calculated range has none.
                let i = if self.unbounded(&e) { (-BIG, BIG) } else { i };
                self.add_var(name.clone(), Ty::Int(i), false);
                S::Decl {
                    id,
                    kw: "constant",
                    name,
                    shape: String::new(),
                    range: String::new(),
                    init: Some(Init::E(e)),
                }
            }
            46..=49 => {
                // `range ?`: calculated from its one store, which can't
                // overflow (or the range is too wide, L0723).
                // Declared ranges, not narrowed ones: the checker may
                // narrow less.
                self.wide = true;
                let (mut e, mut i) = self.int_expr(2);
                for _ in 0..6 {
                    if fits(i) && !self.unbounded(&e) {
                        break;
                    }
                    (e, i) = self.int_expr(2);
                }
                self.wide = false;
                if !fits(i) || self.unbounded(&e) {
                    let v = self.pick_value();
                    (e, i) = (self.k(v), (v, v));
                }
                let name = format!("v{n}__count_i");
                self.add_var(name.clone(), Ty::Int(i), false);
                S::Decl {
                    id,
                    kw: "variable",
                    name,
                    shape: String::new(),
                    range: " range ?".into(),
                    init: Some(Init::E(e)),
                }
            }
            50..=57 => {
                let e = self.flag_expr(2);
                let name = format!("f{n}__flag");
                self.add_var(name.clone(), Ty::Flag, true);
                S::Decl {
                    id,
                    kw: "variable",
                    name,
                    shape: String::new(),
                    range: String::new(),
                    init: Some(Init::E(e)),
                }
            }
            58..=65 => {
                let range = self.pick_range();
                let name = format!("n{n}__count_i_n");
                let init = if self.rng.chance(50) {
                    E::raw("null")
                } else {
                    self.int_into(range, 2)
                };
                self.add_var(name.clone(), Ty::NInt(range), true);
                S::Decl {
                    id,
                    kw: "variable",
                    name,
                    shape: String::new(),
                    range: int_range_text(range),
                    init: Some(Init::E(init)),
                }
            }
            66..=75
                if self.vars().any(|(_, _, v)| matches!(v.ty, Ty::Arr(..)))
                    && self.rng.chance(50) =>
            {
                // A constant holding a view of an array in scope (LN-1103):
                // copied when the block writes the array later, read in
                // place otherwise; its lengths may be known only when the
                // program runs.
                let arrays: Vec<(String, Vec<Option<u64>>, Iv)> = self
                    .vars()
                    .filter_map(|(_, _, v)| match &v.ty {
                        Ty::Arr(d, r) => Some((v.name.clone(), d.clone(), *r)),
                        _ => None,
                    })
                    .collect();
                if arrays.is_empty() {
                    return None;
                }
                let (array, dims, range) = self.rng.pick(&arrays).clone();
                let view = self.view(&E::raw(array), &dims, false);
                let name = format!("H{n}__COUNT_I");
                self.add_var(name.clone(), Ty::Arr(vec![None; dims.len()], range), false);
                S::Decl {
                    id,
                    kw: "constant",
                    name,
                    shape: String::new(),
                    range: String::new(),
                    init: Some(Init::E(view)),
                }
            }
            66..=75 => {
                let range = self.pick_range();
                let len = 1 + self.rng.below(6);
                let name = format!("xs{n}__count_i");
                let init = if self.rng.chance(60) {
                    Init::Fill(self.int_into(range, 1))
                } else {
                    Init::List((0..len).map(|_| self.int_into(range, 1)).collect())
                };
                self.add_var(name.clone(), Ty::Arr(vec![Some(len)], range), true);
                S::Decl {
                    id,
                    kw: "variable",
                    name,
                    shape: format!("[{}]", lit(len as i128)),
                    range: int_range_text(range),
                    init: Some(init),
                }
            }
            76..=80 => {
                let range = self.pick_range();
                let rows = 1 + self.rng.below(4);
                let cols = 1 + self.rng.below(4);
                let name = format!("g{n}__count_i");
                let init = Init::Fill(self.int_into(range, 1));
                self.add_var(
                    name.clone(),
                    Ty::Arr(vec![Some(rows), Some(cols)], range),
                    true,
                );
                S::Decl {
                    id,
                    kw: "variable",
                    name,
                    shape: format!("[row: {}][col: {}]", lit(rows as i128), lit(cols as i128)),
                    range: int_range_text(range),
                    init: Some(init),
                }
            }
            81..=85 if !self.recs.is_empty() => {
                let mut ri = self.rng.below(self.recs.len() as u64) as usize;
                // A program with a `wire` record declares it more often, to
                // send its values through `encoded` and `decoded`.
                if let Some(w) = self.wire {
                    if self.rng.chance(50) {
                        ri = w;
                    }
                }
                let name = format!("r{n}__{}", self.recs[ri].unit);
                let init = match self.wire_round_trip(ri) {
                    Some(init) => init,
                    None => self.record_value(ri)?,
                };
                self.add_var(name.clone(), Ty::Rec(ri), true);
                S::Decl {
                    id,
                    kw: "variable",
                    name,
                    shape: String::new(),
                    range: String::new(),
                    init: Some(init),
                }
            }
            86..=90 if !self.choices.is_empty() => {
                let ci = self.rng.below(self.choices.len() as u64) as usize;
                let unit = self.choices[ci].name.to_lowercase();
                let (name, init, ty) = if self.rng.chance(40) {
                    let init = self.value_of(&Ty::NChoice(ci), 1)?;
                    (format!("k{n}__{unit}_n"), init, Ty::NChoice(ci))
                } else {
                    (
                        format!("k{n}__{unit}"),
                        self.choice_value(ci),
                        Ty::Choice(ci),
                    )
                };
                self.add_var(name.clone(), ty, true);
                S::Decl {
                    id,
                    kw: "variable",
                    name,
                    shape: String::new(),
                    range: String::new(),
                    init: Some(Init::E(init)),
                }
            }
            91..=94 => {
                let w = *self.rng.pick(&[8u32, 16, 32, 64]);
                let init = self.bits_expr(w, 1);
                let name = format!("b{n}__bits{w}");
                self.add_var(name.clone(), Ty::Bits(w), true);
                S::Decl {
                    id,
                    kw: "variable",
                    name,
                    shape: String::new(),
                    range: String::new(),
                    init: Some(Init::E(init)),
                }
            }
            _ => {
                let cap = 1 + self.rng.below(8) as u32;
                let init = self.text_value(cap);
                let name = format!("t{n}__text");
                self.add_var(name.clone(), Ty::Text(cap), true);
                S::Decl {
                    id,
                    kw: "variable",
                    name,
                    shape: format!("[{}]", lit(cap as i128)),
                    range: String::new(),
                    init: Some(Init::E(init)),
                }
            }
        };
        Some(s)
    }

    /// One statement, or a context; `None` when nothing fitted.
    fn stmt(&mut self) -> Option<S> {
        let deep = self.depth >= 4;
        // A nullable choice known present is soon dispatched on its
        // members (LN-980).
        let present = self
            .vars()
            .any(|(_, _, v)| matches!(v.ty, Ty::NChoice(_)) && v.present);
        if present && !deep && self.rng.chance(30) {
            return self.on_choice_ctx();
        }
        let r = self.rng.below(100);
        match r {
            0..=21 => self.assign_stmt(),
            22..=33 if self.kind == Kind::Procedure => Some(self.write_stmt()),
            34..=41 if !deep => Some(self.if_ctx()),
            42..=48 if !deep => Some(self.loop_ctx()),
            49..=54 if !deep => self.for_ctx(),
            55..=58 if !deep => self.on_choice_ctx(),
            59..=62 if !deep => self.on_null_ctx(),
            63..=66 if !deep => Some(self.block_ctx()),
            67..=72 => self.guard(),
            73..=79 if self.kind == Kind::Procedure => self.proc_call(),
            80..=83 if !deep && self.kind == Kind::Procedure && !small_target() => {
                Some(self.float_ctx())
            }
            84..=86 if !deep && self.kind == Kind::Procedure => Some(self.fixed_ctx()),
            87..=89 if !deep && self.kind == Kind::Procedure && !small_target() => {
                Some(self.wide_ctx())
            }
            90..=92 if !deep && self.kind == Kind::Procedure => Some(self.wrap_ctx()),
            _ => self.assign_stmt(),
        }
    }

    /// A 128-bit value worth testing (LN-1403): near the 128-bit limits,
    /// near 2^64 and 2^63, a power of ten, or small.
    fn wide_value(&mut self) -> i128 {
        let v = match self.rng.below(10) {
            0 => i128::MAX - self.rng.between(0, 3),
            1 => i128::MIN + self.rng.between(0, 3),
            2 => (1i128 << 64) + self.rng.between(-3, 3),
            3 => (1i128 << 63) + self.rng.between(-3, 3),
            4 => 10i128.pow(self.rng.below(38) as u32 + 1),
            5 => self.rng.between(-1_000, 1_000),
            6 => (1i128 << (64 + self.rng.below(60))) + self.rng.between(0, 99),
            _ => self.rng.between(i128::MIN / 4, i128::MAX / 4),
        };
        if self.rng.chance(30) {
            v.checked_neg().unwrap_or(v)
        } else {
            v
        }
    }

    /// A 128-bit expression over `pool` (names of 128-bit whole numbers)
    /// and the 64-bit numbers in scope, which widen to meet them: `+ - *`,
    /// a division by each rounding, `rem`, `mod`, negation, `minimum`,
    /// `maximum`, `absolute_value`.
    fn wide_expr(&mut self, pool: &[String], depth: u32) -> E {
        if depth == 0 || self.rng.chance(35) {
            return match self.rng.below(10) {
                0 | 1 => self.int_leaf().0,
                _ => E::raw(self.rng.pick(pool).clone()),
            };
        }
        let a = self.wide_expr(pool, depth - 1);
        let b = self.wide_expr(pool, depth - 1);
        match self.rng.below(10) {
            0 => E::Bin("-", Box::new(a), Box::new(b)),
            1 => E::Chain("+", vec![a, b]),
            2 => E::Chain("*", vec![a, b]),
            3 => {
                let method = *self.rng.pick(&[
                    "round_toward_negative",
                    "round_toward_positive",
                    "round_toward_zero",
                    "round_away_from_zero",
                    "round_nearest_even",
                ]);
                // Mostly by a named constant, so most divisions go on.
                let d = if self.rng.chance(80) {
                    E::raw(self.rng.pick(pool).clone())
                } else {
                    b
                };
                E::Div(Box::new(a), Box::new(d), method)
            }
            4 => E::Bin(
                "rem",
                Box::new(a),
                Box::new(E::raw(self.rng.pick(pool).clone())),
            ),
            5 => E::Bin(
                "mod",
                Box::new(a),
                Box::new(E::raw(self.rng.pick(pool).clone())),
            ),
            6 => E::Un("-", Box::new(a)),
            7 => E::Call("minimum".into(), vec![a, b]),
            8 => E::Call("maximum".into(), vec![a, b]),
            _ => E::Call("absolute_value".into(), vec![a]),
        }
    }

    /// A context of 128-bit whole numbers (LN-1403): named constants
    /// beyond 64 bits (and some within), a variable of the full 128-bit
    /// range computed from them and the 64-bit numbers in scope, written,
    /// compared, and narrowed into a 64-bit variable, whose range check
    /// may stop it (L1020). Overflow (L1009) and division by zero (L1002)
    /// stop it as they stop 64-bit numbers, on every engine.
    fn wide_ctx(&mut self) -> S {
        let id = self.id();
        let name = format!("context_c{}", self.fresh());
        self.enter_ctx(&name, false, None);
        let n = self.fresh();
        let mut b = Block::default();
        let mut pool = Vec::new();
        for k in 0..2 + self.rng.below(3) {
            let c = format!("W{n}_{k}__COUNT_I");
            let v = self.wide_value();
            // A constant of 0 or 1 is no divisor worth having.
            let v = if (-1..=1).contains(&v) { v + 7 } else { v };
            b.decls.push(S::Decl {
                id: self.id(),
                kw: "constant",
                name: c.clone(),
                shape: String::new(),
                range: String::new(),
                init: Some(Init::E(E::raw(wide_lit(v)))),
            });
            pool.push(c);
        }
        let x = format!("x{n}__count_i");
        let first = self.wide_expr(&pool, 1);
        b.decls.push(S::Decl {
            id: self.id(),
            kw: "variable",
            name: x.clone(),
            shape: String::new(),
            range: format!(" range {} .. {}", wide_lit(i128::MIN), wide_lit(i128::MAX)),
            init: Some(Init::E(first)),
        });
        let w = format!("w{n}__count_i");
        b.decls.push(S::Decl {
            id: self.id(),
            kw: "variable",
            name: w.clone(),
            shape: String::new(),
            range: int_range_text((MIN, MAX)),
            init: Some(Init::E(E::raw("0"))),
        });
        pool.push(x.clone());
        for _ in 0..2 + self.rng.below(5) {
            let id = self.id();
            match self.rng.below(5) {
                0 | 1 => {
                    let e = self.wide_expr(&pool, 2);
                    b.stmts.push(S::Assign {
                        id,
                        place: E::raw(x.clone()),
                        value: Init::E(e),
                    });
                }
                2 => {
                    let word = self.rng.pick(WORDS);
                    b.stmts.push(S::Write {
                        id,
                        value: E::raw(format!("\"{word}={{{x}}}\\n\"")),
                    });
                }
                3 => {
                    // Narrowed into 64 bits: checked where it is stored.
                    let e = if self.rng.chance(50) {
                        E::Bin(
                            "rem",
                            Box::new(E::raw(x.clone())),
                            Box::new(self.k(1_000_000_007)),
                        )
                    } else {
                        self.wide_expr(&pool, 1)
                    };
                    b.stmts.push(S::Assign {
                        id,
                        place: E::raw(w.clone()),
                        value: Init::E(e),
                    });
                    b.stmts.push(S::Write {
                        id: self.id(),
                        value: E::raw(format!("\"{w}={{{w}}}\\n\"")),
                    });
                }
                _ => {
                    let other = self.wide_expr(&pool, 1);
                    let op = *self.rng.pick(&["<", "<=", ">", ">=", "==", "!="]);
                    let cname = format!("context_c{}", self.fresh());
                    self.enter_ctx(&cname, false, None);
                    let mut arm = Block::default();
                    arm.stmts.push(S::Write {
                        id: self.id(),
                        value: E::raw(format!("\"{op}\\n\"")),
                    });
                    arm.stmts.push(S::Exit {
                        id: self.id(),
                        kw: "leave",
                        target: Some(cname.clone()),
                        value: None,
                        guard: None,
                    });
                    self.exit_ctx();
                    b.stmts.push(S::Ctx {
                        id,
                        name: cname,
                        body: Ctx::If(
                            vec![(
                                E::Bin(op, Box::new(E::raw(x.clone())), Box::new(other)),
                                arm,
                            )],
                            None,
                        ),
                    });
                }
            }
        }
        b.stmts.push(S::Exit {
            id: self.id(),
            kw: "leave",
            target: Some(name.clone()),
            value: None,
            guard: None,
        });
        self.ctxs.last_mut().unwrap().left = true;
        let left = self.exit_ctx();
        self.last_falls = left;
        S::Ctx {
            id,
            name,
            body: Ctx::Block(b),
        }
    }

    /// A context of a wrapping range (LN-028): two values on a random
    /// circle, moved by `+%`, `-%` and `*%` with each other and with the
    /// whole numbers in scope (whose own arithmetic may stop with L1009),
    /// written, left by `to_plain`, compared with `==` and `!=`, and
    /// measured by `shortest_difference`. Its arithmetic never overflows,
    /// so the audit must find every check it leaves out sound.
    fn wrap_ctx(&mut self) -> S {
        let id = self.id();
        let name = format!("context_c{}", self.fresh());
        self.enter_ctx(&name, false, None);
        let n = self.fresh();
        let mut b = Block::default();
        let low = match self.rng.below(4) {
            0 => 0,
            1 => self.rng.between(-1_000, 1_000),
            2 => -self.rng.between(0, 1 << 40),
            _ => self.rng.between(MIN / 4, MAX / 4),
        };
        let m: i128 = match self.rng.below(8) {
            0 => 2,
            1 => 7,
            2 => 360,
            3 => 1 << 16,
            4 => 1 << 32,
            5 => self.rng.between(2, 1_000_000),
            6 => crate::wrapping::MOST_PRODUCT,
            _ => self.rng.between(2, crate::wrapping::MOST),
        };
        let high = low + m - 1;
        let circle = format!(" range {} .. {} wrapping", lit(low), lit(high));
        let (x, y) = (format!("x{n}__count_i"), format!("y{n}__count_i"));
        for v in [&x, &y] {
            let start = self.rng.between(low, high);
            b.decls.push(S::Decl {
                id: self.id(),
                kw: "variable",
                name: v.clone(),
                shape: String::new(),
                range: circle.clone(),
                init: Some(Init::E(E::raw(lit(start)))),
            });
        }
        let p = format!("p{n}__count_i");
        b.decls.push(S::Decl {
            id: self.id(),
            kw: "variable",
            name: p.clone(),
            shape: String::new(),
            range: format!(" range {} .. {}", lit(low), lit(high)),
            init: Some(Init::E(E::raw(lit(low)))),
        });
        let d = format!("d{n}__count_i");
        b.decls.push(S::Decl {
            id: self.id(),
            kw: "variable",
            name: d.clone(),
            shape: String::new(),
            range: format!(" range {} .. {}", lit(-(m / 2)), lit(m - 1 - m / 2)),
            init: Some(Init::E(E::raw("0"))),
        });
        let products = m <= crate::wrapping::MOST_PRODUCT;
        for _ in 0..3 + self.rng.below(6) {
            let id = self.id();
            let (place, value) = match self.rng.below(9) {
                0 | 1 => {
                    let op = *self.rng.pick(&["+%", "-%"]);
                    let e = self.int_expr(1).0;
                    (
                        x.clone(),
                        E::Bin(op, Box::new(E::raw(x.clone())), Box::new(e)),
                    )
                }
                2 => {
                    let e = self.int_expr(1).0;
                    (
                        y.clone(),
                        E::Bin("-%", Box::new(e), Box::new(E::raw(y.clone()))),
                    )
                }
                3 => {
                    let op = if products {
                        *self.rng.pick(&["+%", "-%", "*%"])
                    } else {
                        *self.rng.pick(&["+%", "-%"])
                    };
                    (
                        y.clone(),
                        E::Bin(op, Box::new(E::raw(x.clone())), Box::new(E::raw(y.clone()))),
                    )
                }
                4 if products => {
                    let e = self.int_expr(1).0;
                    (
                        x.clone(),
                        E::Bin("*%", Box::new(E::raw(x.clone())), Box::new(e)),
                    )
                }
                5 => (
                    p.clone(),
                    E::Call("to_plain".into(), vec![E::raw(x.clone())]),
                ),
                6 => (
                    d.clone(),
                    E::Call(
                        "shortest_difference".into(),
                        vec![E::raw(x.clone()), E::raw(y.clone())],
                    ),
                ),
                7 => {
                    let op = *self.rng.pick(&["==", "!="]);
                    let cname = format!("context_c{}", self.fresh());
                    self.enter_ctx(&cname, false, None);
                    let mut arm = Block::default();
                    arm.stmts.push(S::Write {
                        id: self.id(),
                        value: E::raw(format!("\"{op}\\n\"")),
                    });
                    arm.stmts.push(S::Exit {
                        id: self.id(),
                        kw: "leave",
                        target: Some(cname.clone()),
                        value: None,
                        guard: None,
                    });
                    self.exit_ctx();
                    b.stmts.push(S::Ctx {
                        id,
                        name: cname,
                        body: Ctx::If(
                            vec![(
                                E::Bin(
                                    op,
                                    Box::new(E::raw(x.clone())),
                                    Box::new(E::raw(y.clone())),
                                ),
                                arm,
                            )],
                            None,
                        ),
                    });
                    continue;
                }
                _ => {
                    let word = self.rng.pick(WORDS);
                    b.stmts.push(S::Write {
                        id,
                        value: E::raw(format!("\"{word}={{{x}}} {{{y}}} {{{p}}} {{{d}}}\\n\"")),
                    });
                    continue;
                }
            };
            b.stmts.push(S::Assign {
                id,
                place: E::raw(place),
                value: Init::E(value),
            });
        }
        b.stmts.push(S::Write {
            id: self.id(),
            value: E::raw(format!("\"{{{x}}} {{{y}}} {{{p}}} {{{d}}}\\n\"")),
        });
        b.stmts.push(S::Exit {
            id: self.id(),
            kw: "leave",
            target: Some(name.clone()),
            value: None,
            guard: None,
        });
        self.ctxs.last_mut().unwrap().left = true;
        let left = self.exit_ctx();
        self.last_falls = left;
        S::Ctx {
            id,
            name,
            body: Ctx::Block(b),
        }
    }

    /// A guarded `leave`, `restart`, or `return`, mid-block.
    fn guard(&mut self) -> Option<S> {
        let id = self.id();
        // A nullable proven present for the rest of the block.
        let nullables: Vec<String> = self
            .vars()
            .filter(|(_, _, v)| v.ty.is_nullable() && !v.present)
            .map(|(_, _, v)| v.name.clone())
            .collect();
        let cond = if !nullables.is_empty() && self.rng.chance(40) {
            let n = self.rng.pick(&nullables).clone();
            E::IsNull(Box::new(E::raw(n)), false)
        } else {
            self.condition()
        };
        let (kw, target, value) = self.exit_choice(true)?;
        let s = S::Exit {
            id,
            kw,
            target,
            value,
            guard: Some(cond.clone()),
        };
        self.narrow(&cond, false);
        Some(s)
    }

    /// The parts of an exit: `leave x`, `restart x`, or `return [e]`.
    /// `guarded` exits may restart only a loop whose header bounds it.
    fn exit_choice(&mut self, guarded: bool) -> Option<(&'static str, Option<String>, Option<E>)> {
        let _ = guarded;
        let r = self.rng.below(100);
        if r < 50 && !self.ctxs.is_empty() {
            // Mostly the innermost context.
            let k = if self.rng.chance(70) {
                self.ctxs.len() - 1
            } else {
                self.rng.below(self.ctxs.len() as u64) as usize
            };
            self.ctxs[k].left = true;
            return Some(("leave", Some(self.ctxs[k].name.clone()), None));
        }
        if r < 80 {
            let loops: Vec<usize> = (0..self.ctxs.len())
                .filter(|&k| self.ctxs[k].restartable)
                .collect();
            if !loops.is_empty() {
                let k = if self.rng.chance(70) {
                    *loops.last().unwrap()
                } else {
                    *self.rng.pick(&loops)
                };
                return Some(("restart", Some(self.ctxs[k].name.clone()), None));
            }
        }
        let value = match self.result.clone() {
            None => None,
            Some(t) => Some(self.value_of(&t, 2)?),
        };
        Some(("return", None, value))
    }

    /// A block's last statement: an exit, preferring `prefer`.
    fn terminator(&mut self, prefer: Option<(&'static str, String)>) -> S {
        let id = self.id();
        if let Some((kw, target)) = prefer {
            if self.rng.chance(75) {
                if kw == "leave" {
                    if let Some(c) = self.ctxs.iter_mut().rev().find(|c| c.name == target) {
                        c.left = true;
                    }
                }
                return S::Exit {
                    id,
                    kw,
                    target: Some(target),
                    value: None,
                    guard: None,
                };
            }
        }
        loop {
            if let Some((kw, target, value)) = self.exit_choice(false) {
                return S::Exit {
                    id,
                    kw,
                    target,
                    value,
                    guard: None,
                };
            }
        }
    }

    /// A block: declarations, statements, and (if its end is reached) its
    /// last statement. Gives the block and whether control can reach the
    /// end of it (always false: every block ends in an exit, or in a
    /// context that never falls through).
    fn block(&mut self, n: u64, prefer: Option<(&'static str, String)>) -> Block {
        let end_with = self.end_with.take();
        self.push_frame();
        self.depth += 1;
        let mut b = Block::default();
        let decls = self.rng.below(if self.depth <= 2 { 4 } else { 2 });
        let mut unassigned = Vec::new();
        for _ in 0..decls {
            if let Some(d) = self.decl() {
                if let S::Decl {
                    init: None, name, ..
                } = &d
                {
                    unassigned.push(name.clone());
                }
                b.decls.push(d);
            }
        }
        // A variable declared with no value is assigned before anything
        // reads it (R112).
        for name in unassigned {
            let (fi, vi) = self.find_var(&name).unwrap();
            let Ty::Int(r) = self.frames[fi].vars[vi].ty.clone() else {
                continue;
            };
            let e = self.int_into(r, 2);
            self.frames[fi].vars[vi].ready = true;
            let id = self.id();
            b.stmts.push(S::Assign {
                id,
                place: E::raw(name),
                value: Init::E(e),
            });
        }
        let mut reachable = true;
        let n = n.saturating_sub(self.depth as u64 / 2).max(1);
        for _ in 0..self.rng.below(n + 1) {
            if self.cost + self.mult > BUDGET {
                break;
            }
            let Some(s) = self.stmt() else { continue };
            self.cost += self.mult;
            let falls = match &s {
                S::Ctx { .. } => self.last_falls,
                _ => true,
            };
            b.stmts.push(s);
            if !falls {
                reachable = false;
                break;
            }
        }
        if reachable {
            match end_with {
                Some(last) => {
                    // It ends by leaving the innermost context.
                    self.ctxs.last_mut().unwrap().left = true;
                    b.stmts.extend(last);
                }
                None => {
                    let t = self.terminator(prefer);
                    b.stmts.push(t);
                }
            }
        }
        self.depth -= 1;
        self.pop_frame();
        b
    }

    fn enter_ctx(&mut self, name: &str, restartable: bool, passes: Option<u64>) {
        self.ctxs.push(CtxInfo {
            name: name.to_string(),
            restartable,
            passes,
            left: false,
        });
    }

    /// Leave a context; gives whether some `leave` targets it.
    fn exit_ctx(&mut self) -> bool {
        self.ctxs.pop().unwrap().left
    }

    fn if_ctx(&mut self) -> S {
        let id = self.id();
        let name = format!("context_c{}", self.fresh());
        self.enter_ctx(&name, false, None);
        let arms_n = 1 + self.rng.below(3);
        let mut arms = Vec::new();
        let mut conds = Vec::new();
        self.push_frame();
        for _ in 0..arms_n {
            let c = self.condition();
            self.push_frame();
            self.narrow(&c, true);
            let b = self.block(4, Some(("leave", name.clone())));
            self.pop_frame();
            self.narrow(&c, false);
            conds.push(c.clone());
            arms.push((c, b));
        }
        // A chain with `else if` ends in `else` (R49).
        let otherwise = if arms_n > 1 || self.rng.chance(50) {
            let mut b = self.block(3, Some(("leave", name.clone())));
            if b.decls.is_empty() && b.stmts.len() == 1 {
                // An `else` that only exits says why (R49, L0210).
                b.stmts.insert(0, S::Comment("nothing else to do".into()));
            }
            Some(b)
        } else {
            None
        };
        self.pop_frame();
        let left = self.exit_ctx();
        self.last_falls = left || otherwise.is_none();
        S::Ctx {
            id,
            name,
            body: Ctx::If(arms, otherwise),
        }
    }

    /// A loop: `if loop_x.restarts() < N` on the start line, or a
    /// block ending `restart loop_x if loop_x.restarts() < N;`; named
    /// `loop_` when rendered (`name_loops`).
    fn loop_ctx(&mut self) -> S {
        let id = self.id();
        let name = format!("context_c{}", self.fresh());
        let passes = *self.rng.pick(&[0u64, 1, 2, 2, 3, 3, 4, 5]);
        let bound = self.k(passes as i128);
        let test = E::Bin(
            "<",
            Box::new(E::raw(format!("{name}.restarts()"))),
            Box::new(bound),
        );
        let saved = self.mult;
        let s = if self.rng.chance(65) {
            self.mult = self.mult.saturating_mul(passes.max(1));
            self.enter_ctx(&name, true, Some(passes));
            let b = self.block(4, Some(("restart", name.clone())));
            self.exit_ctx();
            self.last_falls = true;
            S::Ctx {
                id,
                name,
                body: Ctx::If(vec![(test, b)], None),
            }
        } else {
            // The guard bounds the passes; nothing else restarts it.
            self.mult = self.mult.saturating_mul(passes + 1);
            self.enter_ctx(&name, false, Some(passes + 1));
            // It ends with the bounded restart and a leave.
            let (gid, lid) = (self.id(), self.id());
            self.end_with = Some(vec![
                S::Exit {
                    id: gid,
                    kw: "restart",
                    target: Some(name.clone()),
                    value: None,
                    guard: Some(test),
                },
                S::Exit {
                    id: lid,
                    kw: "leave",
                    target: Some(name.clone()),
                    value: None,
                    guard: None,
                },
            ]);
            let b = self.block(4, None);
            let left = self.exit_ctx();
            self.last_falls = left;
            S::Ctx {
                id,
                name,
                body: Ctx::Block(b),
            }
        };
        self.mult = saved;
        s
    }

    fn for_ctx(&mut self) -> Option<S> {
        let arrays: Vec<(String, Vec<Option<u64>>, Iv)> = self
            .vars()
            .filter_map(|(_, _, v)| match &v.ty {
                Ty::Arr(d, r) => Some((v.name.clone(), d.clone(), *r)),
                _ => None,
            })
            .collect();
        if arrays.is_empty() {
            return None;
        }
        let (arr, dims, r) = self.rng.pick(&arrays).clone();
        let id = self.id();
        let n = self.fresh();
        let name = format!("context_c{n}");
        let item = format!("it{n}__count_i");
        let base = E::raw(arr);
        let over = if self.rng.chance(35) {
            self.view(&base, &dims, false)
        } else {
            base
        };
        let passes = dims[0];
        let item_ty = if dims.len() == 1 {
            Ty::Int(r)
        } else if matches!(over, E::Raw(_)) {
            Ty::Arr(vec![dims[1]], r)
        } else {
            // A row of a view: its length may be known only when the
            // program runs.
            Ty::Arr(vec![None], r)
        };
        let saved = self.mult;
        self.mult = self.mult.saturating_mul(passes.unwrap_or(6).max(1));
        self.enter_ctx(&name, true, passes);
        self.push_frame();
        self.add_var(item.clone(), item_ty, false);
        let b = self.block(4, Some(("restart", name.clone())));
        self.pop_frame();
        self.exit_ctx();
        self.mult = saved;
        self.last_falls = true;
        Some(S::Ctx {
            id,
            name,
            body: Ctx::For(item, over, b),
        })
    }

    fn on_choice_ctx(&mut self) -> Option<S> {
        let vars: Vec<(String, usize)> = self
            .vars()
            .filter_map(|(_, _, v)| match v.ty {
                Ty::Choice(c) => Some((v.name.clone(), c)),
                // Known present: dispatched on its members (LN-980).
                Ty::NChoice(c) if v.present => Some((v.name.clone(), c)),
                _ => None,
            })
            .collect();
        if vars.is_empty() {
            return None;
        }
        // A nullable choice known present, more often than its share.
        let present: Vec<(String, usize)> = vars
            .iter()
            .filter(|(v, _)| v.ends_with("_n"))
            .cloned()
            .collect();
        let (var, c) = if !present.is_empty() && self.rng.chance(70) {
            self.rng.pick(&present).clone()
        } else {
            self.rng.pick(&vars).clone()
        };
        let id = self.id();
        let name = format!("context_c{}", self.fresh());
        self.enter_ctx(&name, false, None);
        // Split the members into branches, in a random order.
        let mut members = self.choices[c].members.clone();
        for k in (1..members.len()).rev() {
            let j = self.rng.below(k as u64 + 1) as usize;
            members.swap(k, j);
        }
        let mut branches = Vec::new();
        let mut rest = members.as_slice();
        while !rest.is_empty() {
            let take = 1 + self.rng.below(rest.len() as u64) as usize;
            let labels = rest[..take].to_vec();
            rest = &rest[take..];
            let b = self.block(3, Some(("leave", name.clone())));
            branches.push((labels, b));
        }
        let left = self.exit_ctx();
        self.last_falls = left;
        Some(S::Ctx {
            id,
            name,
            body: Ctx::On(E::raw(var), branches),
        })
    }

    fn on_null_ctx(&mut self) -> Option<S> {
        let vars: Vec<String> = self
            .vars()
            .filter(|(_, _, v)| v.ty.is_nullable() && !v.present)
            .map(|(_, _, v)| v.name.clone())
            .collect();
        if vars.is_empty() {
            return None;
        }
        let var = self.rng.pick(&vars).clone();
        let id = self.id();
        let name = format!("context_c{}", self.fresh());
        self.enter_ctx(&name, false, None);
        let null_first = self.rng.chance(50);
        let null_branch = self.block(3, Some(("leave", name.clone())));
        self.push_frame();
        let (fi, vi) = self.find_var(&var).unwrap();
        let cur = self.frames[fi].vars[vi].cur;
        self.set_state(fi, vi, cur, true, false);
        let present = self.block(3, Some(("leave", name.clone())));
        self.pop_frame();
        let mut branches = vec![
            (vec!["null".to_string()], null_branch),
            (vec!["not null".to_string()], present),
        ];
        if !null_first {
            branches.reverse();
        }
        let left = self.exit_ctx();
        self.last_falls = left;
        Some(S::Ctx {
            id,
            name,
            body: Ctx::On(E::raw(var), branches),
        })
    }

    /// A float literal (R60): usually a short decimal, of either sign;
    /// sometimes 0, a huge value (10^300, whose square or double-sum
    /// overflows, L1009), or a tiny one (10^-300, whose square is 0).
    fn float_literal(&mut self) -> String {
        let sign = if self.rng.chance(30) { "-" } else { "" };
        let body = match self.rng.below(20) {
            0 => "0.0".to_string(),
            1 => format!("1{}.0", "_000".repeat(100)),
            2 => crate::lexer::show_int(&format!("0.{}1", "0".repeat(299))),
            _ => {
                let digits = self.rng.below(7) as u32;
                let whole = self.rng.below(10u64.pow(digits));
                let places = 1 + self.rng.below(6) as usize;
                let frac = self.rng.below(10u64.pow(places as u32));
                crate::lexer::show_int(&format!("{whole}.{frac:0places$}"))
            }
        };
        if body == "0.0" {
            return format!("{sign}0.0f");
        }
        format!("{sign}{body}__count_f")
    }

    /// A float expression over `pool` (names of floats), `0.0f`, `1.0f`,
    /// and `to_float` of a whole number in scope: `+ - * /` and negation.
    fn float_expr(&mut self, pool: &[String], depth: u32) -> E {
        if depth == 0 || self.rng.chance(35) {
            return match self.rng.below(20) {
                0 => E::raw("0.0f"),
                1 => E::raw("1.0__count_f"),
                2 | 3 => {
                    let (n, _) = self.int_leaf();
                    E::Call("to_float".into(), vec![n])
                }
                _ => E::raw(self.rng.pick(pool).clone()),
            };
        }
        let a = self.float_expr(pool, depth - 1);
        let b = self.float_expr(pool, depth - 1);
        match self.rng.below(6) {
            0 => E::Bin("-", Box::new(a), Box::new(b)),
            // Mostly by a named constant, so that most divisions go on.
            1 => {
                let d = if self.rng.chance(80) {
                    E::raw(self.rng.pick(pool).clone())
                } else {
                    b
                };
                E::Bin("/", Box::new(a), Box::new(d))
            }
            2 => E::Chain("+", vec![a, b]),
            3 => E::Chain("*", vec![a, b]),
            4 => E::Un("-", Box::new(a)),
            _ => {
                let c = self.float_expr(pool, depth - 1);
                E::Chain("+", vec![a, b, c])
            }
        }
    }

    /// A context of floats (R116): named float constants, a float variable
    /// computed from them, its exact value written (with the bakery's
    /// format `exact`, LN-960), rounded to a whole
    /// number by each method in turn, and compared (`on compare`, R20).
    /// Division by zero (L1002) and overflow (L1009) stop it as they stop
    /// whole numbers, on every engine.
    fn float_ctx(&mut self) -> S {
        let id = self.id();
        let name = format!("context_c{}", self.fresh());
        self.enter_ctx(&name, false, None);
        let n = self.fresh();
        let mut b = Block::default();
        let mut pool = Vec::new();
        for k in 0..2 + self.rng.below(3) {
            let c = format!("F{n}_{k}__COUNT_F");
            let value = self.float_literal();
            b.decls.push(S::Decl {
                id: self.id(),
                kw: "constant",
                name: c.clone(),
                shape: String::new(),
                range: String::new(),
                init: Some(Init::E(E::raw(value))),
            });
            pool.push(c);
        }
        let x = format!("x{n}__count_f");
        let first = self.float_expr(&pool, 1);
        b.decls.push(S::Decl {
            id: self.id(),
            kw: "variable",
            name: x.clone(),
            shape: String::new(),
            range: String::new(),
            init: Some(Init::E(first)),
        });
        let w = format!("w{n}__count_i");
        b.decls.push(S::Decl {
            id: self.id(),
            kw: "variable",
            name: w.clone(),
            shape: String::new(),
            range: int_range_text((MIN, MAX)),
            init: Some(Init::E(E::raw("0"))),
        });
        pool.push(x.clone());
        for _ in 0..2 + self.rng.below(5) {
            let id = self.id();
            match self.rng.below(5) {
                0 | 1 => {
                    let e = self.float_expr(&pool, 2);
                    b.stmts.push(S::Assign {
                        id,
                        place: E::raw(x.clone()),
                        value: Init::E(e),
                    });
                }
                2 => {
                    let word = self.rng.pick(WORDS);
                    b.stmts.push(S::Write {
                        id,
                        value: E::raw(format!("\"{word}={{{x}:exact}}\\n\"")),
                    });
                }
                3 => {
                    let method = *self.rng.pick(&[
                        "round_toward_negative",
                        "round_toward_positive",
                        "round_toward_zero",
                        "round_away_from_zero",
                        "round_nearest_even",
                    ]);
                    let e = self.float_expr(&pool, 1);
                    b.stmts.push(S::Assign {
                        id,
                        place: E::raw(w.clone()),
                        value: Init::E(E::raw(format!("{}.{method}()", e.operand()))),
                    });
                    b.stmts.push(S::Write {
                        id: self.id(),
                        value: E::raw(format!("\"{w}={{{w}}}\\n\"")),
                    });
                }
                _ => {
                    let other = self.float_expr(&pool, 1);
                    let cname = format!("context_c{}", self.fresh());
                    self.enter_ctx(&cname, false, None);
                    let mut arms = vec!["above", "overlap", "below"];
                    for k in (1..arms.len()).rev() {
                        let j = self.rng.below(k as u64 + 1) as usize;
                        arms.swap(k, j);
                    }
                    let mut branches = Vec::new();
                    let mut rest = arms.as_slice();
                    while !rest.is_empty() {
                        let take = 1 + self.rng.below(rest.len() as u64) as usize;
                        let labels: Vec<String> =
                            rest[..take].iter().map(|l| l.to_string()).collect();
                        rest = &rest[take..];
                        let mut arm = Block::default();
                        arm.stmts.push(S::Write {
                            id: self.id(),
                            value: E::raw(format!("\"{}\\n\"", labels.join("_or_"))),
                        });
                        arm.stmts.push(S::Exit {
                            id: self.id(),
                            kw: "leave",
                            target: Some(cname.clone()),
                            value: None,
                            guard: None,
                        });
                        branches.push((labels, arm));
                    }
                    self.exit_ctx();
                    b.stmts.push(S::Ctx {
                        id,
                        name: cname,
                        body: Ctx::On(
                            E::Call("compare".into(), vec![E::raw(x.clone()), other]),
                            branches,
                        ),
                    });
                }
            }
        }
        b.stmts.push(S::Exit {
            id: self.id(),
            kw: "leave",
            target: Some(name.clone()),
            value: None,
            guard: None,
        });
        self.ctxs.last_mut().unwrap().left = true;
        let left = self.exit_ctx();
        self.last_falls = left;
        S::Ctx {
            id,
            name,
            body: Ctx::Block(b),
        }
    }

    /// A fixed-point literal (LN-108) of `k` steps at delta 1/`den`, as the
    /// program writes it: its exact decimal, grouped (R105).
    fn fixed_literal(k: i64, den: u64) -> String {
        if k == 0 {
            return "0".to_string();
        }
        let shown = crate::fixed::show(i128::from(k), den);
        match shown.strip_prefix('-') {
            Some(rest) => format!("-{}__count_q", crate::lexer::show_int(rest)),
            None => format!("{}__count_q", crate::lexer::show_int(&shown)),
        }
    }

    /// A whole number in scope whose range is within ±1000 (else `1`), to
    /// scale a fixed-point value: no product is then certain to overflow,
    /// which the checker would refuse (L0724).
    fn small_whole(&mut self) -> E {
        let leaves: Vec<E> = self
            .int_leaves()
            .into_iter()
            .filter(|(e, (lo, hi))| matches!(e, E::Raw(_)) && *lo >= -1000 && *hi <= 1000)
            .map(|(e, _)| e)
            .collect();
        if leaves.is_empty() {
            return E::raw("1__count_i");
        }
        self.rng.pick(&leaves).clone()
    }

    /// A fixed-point expression (LN-108) over `pool` (names at one
    /// delta) and the whole numbers in scope: `+ - ` and negation at the
    /// delta, `*` and a rounded `/` by a whole number, `minimum`, `maximum`
    /// and `absolute_value`.
    fn fixed_expr(&mut self, pool: &[String], depth: u32) -> E {
        // Every operand is a fixed-point name: a literal takes its delta
        // only beside one (`+`, `-`, comparisons) or where it is stored.
        if depth == 0 || self.rng.chance(35) {
            return E::raw(self.rng.pick(pool).clone());
        }
        let a = self.fixed_expr(pool, depth - 1);
        let b = self.fixed_expr(pool, depth - 1);
        match self.rng.below(8) {
            0 => E::Bin("-", Box::new(a), Box::new(b)),
            1 => E::Chain("+", vec![a, b]),
            2 => E::Un("-", Box::new(a)),
            3 => {
                let n = self.small_whole();
                E::Chain("*", vec![n, a])
            }
            4 => {
                let n = self.small_whole();
                let method = *self.rng.pick(ROUNDINGS);
                E::Div(Box::new(a), Box::new(n), method)
            }
            5 => E::Call("minimum".into(), vec![a, b]),
            6 => E::Call("maximum".into(), vec![a, b]),
            _ => E::Call("absolute_value".into(), vec![a]),
        }
    }

    /// A context of fixed point (LN-108): named constants at one delta, a
    /// variable computed from them, its exact decimal written, products and
    /// quotients rounded once where they are stored by each method, a
    /// conversion to another delta and to a whole number, `to_fixed`, a
    /// float made from it and one made fixed point again at another delta
    /// by each method (LN-923), and `on compare`. Division by zero (L1002) and overflow (L1009) stop it
    /// as they stop whole numbers, on every engine.
    fn fixed_ctx(&mut self) -> S {
        const DELTAS: &[(&str, u64)] = &[
            ("0.01", 100),
            ("0.001", 1000),
            ("0.05", 20),
            ("0.5", 2),
            ("0.25", 4),
            ("1/8", 8),
            ("1/256", 256),
            ("1/65_536", 65_536),
        ];
        let id = self.id();
        let name = format!("context_c{}", self.fresh());
        self.enter_ctx(&name, false, None);
        let n = self.fresh();
        let mut b = Block::default();
        let (delta, den) = *self.rng.pick(DELTAS);
        let (delta2, den2) = *self.rng.pick(DELTAS);
        let full = |den: u64| {
            format!(
                " range {} .. {} delta",
                Self::fixed_literal(i64::MIN, den),
                Self::fixed_literal(i64::MAX, den)
            )
        };
        let mut pool = Vec::new();
        for k in 0..2 + self.rng.below(3) {
            let c = format!("Q{n}_{k}__COUNT_Q");
            let steps = match self.rng.below(10) {
                0 => 0,
                1 => self.rng.between(-(1 << 24), 1 << 24) as i64,
                _ => self.rng.between(-100_000, 100_000) as i64,
            };
            b.decls.push(S::Decl {
                id: self.id(),
                kw: "constant",
                name: format!("{c} delta {delta}"),
                shape: String::new(),
                range: String::new(),
                init: Some(Init::E(E::raw(Self::fixed_literal(steps, den)))),
            });
            pool.push(c);
        }
        let x = format!("x{n}__count_q");
        let y = format!("y{n}__count_q");
        let w = format!("w{n}__count_i");
        let first = self.fixed_expr(&pool, 1);
        b.decls.push(S::Decl {
            id: self.id(),
            kw: "variable",
            name: x.clone(),
            shape: String::new(),
            range: format!("{} {delta}", full(den)),
            init: Some(Init::E(first)),
        });
        b.decls.push(S::Decl {
            id: self.id(),
            kw: "variable",
            name: y.clone(),
            shape: String::new(),
            range: format!("{} {delta2}", full(den2)),
            init: Some(Init::E(E::raw("0"))),
        });
        b.decls.push(S::Decl {
            id: self.id(),
            kw: "variable",
            name: w.clone(),
            shape: String::new(),
            range: int_range_text((MIN, MAX)),
            init: Some(Init::E(E::raw("0"))),
        });
        pool.push(x.clone());
        let write = |g: &mut Gen, b: &mut Block, v: &str| {
            let word = g.rng.pick(WORDS);
            b.stmts.push(S::Write {
                id: g.id(),
                value: E::raw(format!("\"{word}={{{v}}}\\n\"")),
            });
        };
        for _ in 0..2 + self.rng.below(5) {
            let id = self.id();
            let method = *self.rng.pick(ROUNDINGS);
            match self.rng.below(8) {
                0 | 1 => {
                    let e = match self.rng.below(10) {
                        0 => E::raw("1__count_q"),
                        1 => E::Chain("+", vec![E::raw(x.clone()), E::raw("1__count_q")]),
                        _ => self.fixed_expr(&pool, 2),
                    };
                    b.stmts.push(S::Assign {
                        id,
                        place: E::raw(x.clone()),
                        value: Init::E(e),
                    });
                }
                2 => write(self, &mut b, &x),
                // A product, exact at the square of the delta, rounded
                // where it is stored.
                3 => {
                    let (p, q) = (self.rng.pick(&pool).clone(), self.rng.pick(&pool).clone());
                    b.stmts.push(S::Assign {
                        id,
                        place: E::raw(x.clone()),
                        value: Init::E(E::raw(format!("({p} * {q}).{method}()"))),
                    });
                    write(self, &mut b, &x);
                }
                // A quotient, at the destination's delta, rounded once.
                4 => {
                    let (p, q) = (self.rng.pick(&pool).clone(), self.rng.pick(&pool).clone());
                    b.stmts.push(S::Assign {
                        id,
                        place: E::raw(y.clone()),
                        value: Init::E(E::raw(format!("({p} / {q}).{method}()"))),
                    });
                    write(self, &mut b, &y);
                }
                // Another delta, implicit when it is finer by a whole factor.
                5 => {
                    let rounded = if den2 % den == 0 {
                        x.clone()
                    } else {
                        format!("{x}.{method}()")
                    };
                    b.stmts.push(S::Assign {
                        id,
                        place: E::raw(y.clone()),
                        value: Init::E(E::raw(rounded)),
                    });
                    write(self, &mut b, &y);
                }
                6 => {
                    b.stmts.push(S::Assign {
                        id,
                        place: E::raw(w.clone()),
                        value: Init::E(E::raw(format!("{x}.{method}()"))),
                    });
                    b.stmts.push(S::Write {
                        id: self.id(),
                        value: E::raw(format!("\"{w}={{{w}}}\\n\"")),
                    });
                }
                _ => {
                    let leaves: Vec<E> = self
                        .int_leaves()
                        .into_iter()
                        // A whole number small enough that its steps fit 64
                        // bits at any delta here: the conversion never
                        // overflows.
                        .filter(|(e, (lo, hi))| {
                            matches!(e, E::Raw(_)) && *lo >= -1_000_000 && *hi <= 1_000_000
                        })
                        .map(|(e, _)| e)
                        .collect();
                    if let Some(leaf) = (!leaves.is_empty()).then(|| self.rng.pick(&leaves).clone())
                    {
                        b.stmts.push(S::Assign {
                            id,
                            place: E::raw(x.clone()),
                            value: Init::E(E::Call("to_fixed".into(), vec![leaf])),
                        });
                        write(self, &mut b, &x);
                    }
                }
            }
        }
        // LN-923: as a float, rounded once from its exact value, and made
        // fixed point again at the other delta when that is no finer (so
        // it rarely passes 64 bits), by a method chosen from the context's
        // number: no random draw, so every seed's program is otherwise the
        // one it was.
        let word = WORDS[n as usize % WORDS.len()];
        if !small_target() {
            b.stmts.push(S::Write {
                id: self.id(),
                value: E::raw(format!("\"{word}={{to_float({x}):exact}}\\n\"")),
            });
        }
        if den2 <= den && !small_target() {
            let method = ROUNDINGS[n as usize % ROUNDINGS.len()];
            b.stmts.push(S::Assign {
                id: self.id(),
                place: E::raw(y.clone()),
                value: Init::E(E::raw(format!("to_fixed(to_float({x})).{method}()"))),
            });
            b.stmts.push(S::Write {
                id: self.id(),
                value: E::raw(format!("\"{word}={{{y}}}\\n\"")),
            });
        }
        // Compared with a constant of its delta, with three outcomes.
        let other = self.rng.pick(&pool).clone();
        let cname = format!("context_c{}", self.fresh());
        self.enter_ctx(&cname, false, None);
        let mut branches = Vec::new();
        for label in ["above", "overlap", "below"] {
            let mut arm = Block::default();
            arm.stmts.push(S::Write {
                id: self.id(),
                value: E::raw(format!("\"{label}\\n\"")),
            });
            arm.stmts.push(S::Exit {
                id: self.id(),
                kw: "leave",
                target: Some(cname.clone()),
                value: None,
                guard: None,
            });
            branches.push((vec![label.to_string()], arm));
        }
        self.exit_ctx();
        b.stmts.push(S::Ctx {
            id: self.id(),
            name: cname,
            body: Ctx::On(
                E::Call("compare".into(), vec![E::raw(x.clone()), E::raw(other)]),
                branches,
            ),
        });
        b.stmts.push(S::Exit {
            id: self.id(),
            kw: "leave",
            target: Some(name.clone()),
            value: None,
            guard: None,
        });
        self.ctxs.last_mut().unwrap().left = true;
        let left = self.exit_ctx();
        self.last_falls = left;
        S::Ctx {
            id,
            name,
            body: Ctx::Block(b),
        }
    }

    fn block_ctx(&mut self) -> S {
        let id = self.id();
        let name = format!("context_c{}", self.fresh());
        self.enter_ctx(&name, false, None);
        let b = self.block(5, Some(("leave", name.clone())));
        let left = self.exit_ctx();
        self.last_falls = left;
        S::Ctx {
            id,
            name,
            body: Ctx::Block(b),
        }
    }

    /// A call of a procedure: a statement, a whole value stored, or a
    /// result dropped with `null :=`.
    fn proc_call(&mut self) -> Option<S> {
        let ok: Vec<Sig> = self
            .sigs
            .iter()
            .filter(|s| !s.function && self.cost + self.mult * s.cost <= BUDGET)
            .cloned()
            .collect();
        if ok.is_empty() {
            return None;
        }
        let s = self.rng.pick(&ok).clone();
        let args = self.arguments(&s, 2)?;
        self.cost += self.mult * s.cost;
        let id = self.id();
        let call = E::Call(s.name.clone(), args.clone());
        Some(match &s.result {
            None => S::Call {
                id,
                name: s.name.clone(),
                args,
            },
            Some(Ty::Int(r)) => {
                let targets: Vec<String> = self
                    .vars()
                    .filter(|(_, _, v)| {
                        v.assignable && matches!(v.ty, Ty::Int(vr) if overlaps(vr, *r))
                    })
                    .map(|(_, _, v)| v.name.clone())
                    .collect();
                if targets.is_empty() || self.rng.chance(30) {
                    S::Discard { id, value: call }
                } else {
                    let t = self.rng.pick(&targets).clone();
                    self.stored(&t);
                    S::Assign {
                        id,
                        place: E::raw(t),
                        value: Init::E(call),
                    }
                }
            }
            Some(_) => S::Discard { id, value: call },
        })
    }

    // ----- routines and the program -----

    fn param_ty(&mut self) -> Ty {
        match self.rng.below(100) {
            0..=59 => Ty::Int(self.pick_range()),
            60..=69 => Ty::Flag,
            70..=79 => Ty::Arr(vec![None], (MIN, MAX)),
            80..=84 => Ty::Arr(vec![None, None], (MIN, MAX)),
            85..=92 if !self.recs.is_empty() => {
                Ty::Rec(self.rng.below(self.recs.len() as u64) as usize)
            }
            93..=96 if !self.choices.is_empty() => {
                let c = self.rng.below(self.choices.len() as u64) as usize;
                if self.rng.chance(40) {
                    Ty::NChoice(c)
                } else {
                    Ty::Choice(c)
                }
            }
            _ => Ty::NInt(self.pick_range()),
        }
    }

    fn param_text(&self, name: &str, t: &Ty) -> String {
        match t {
            Ty::Int(r) | Ty::NInt(r) => format!("{name}{}", int_range_text(*r)),
            Ty::Arr(d, r) if d.len() == 1 => format!("{name}[]{}", int_range_text(*r)),
            Ty::Arr(_, r) => format!("{name}[row:][col:]{}", int_range_text(*r)),
            _ => name.to_string(),
        }
    }

    fn param_name(&mut self, t: &Ty) -> String {
        let n = self.fresh();
        match t {
            Ty::Int(_) => format!("a{n}__count_i"),
            Ty::NInt(_) => format!("a{n}__count_i_n"),
            Ty::Flag => format!("a{n}__flag"),
            Ty::Arr(..) => format!("a{n}__count_i"),
            Ty::Rec(r) => format!("a{n}__{}", self.recs[*r].unit),
            Ty::Choice(c) => format!("a{n}__{}", self.choices[*c].name.to_lowercase()),
            Ty::NChoice(c) => format!("a{n}__{}_n", self.choices[*c].name.to_lowercase()),
            Ty::Bits(w) => format!("a{n}__bits{w}"),
            Ty::Text(_) => format!("a{n}__text"),
        }
    }

    fn routine(&mut self, kind: Kind, main: bool) -> Routine {
        let n = self.fresh();
        let result = if main {
            None
        } else {
            match kind {
                Kind::Function if self.rng.chance(80) => Some(Ty::Int(self.pick_range())),
                Kind::Function => Some(Ty::Flag),
                Kind::Procedure if self.rng.chance(30) => Some(Ty::Int(self.pick_range())),
                Kind::Procedure => None,
            }
        };
        let name = match (&result, main) {
            (_, true) => "main".to_string(),
            (Some(Ty::Int(_)), _) => format!(
                "{}{n}__count_i",
                if kind == Kind::Function { "f" } else { "p" }
            ),
            (Some(_), _) => format!("f{n}__flag"),
            (None, _) => format!("p{n}"),
        };
        let mut params = Vec::new();
        if !main {
            let count = if kind == Kind::Function { 1 } else { 0 } + self.rng.below(3);
            for _ in 0..count {
                let t = self.param_ty();
                let pn = self.param_name(&t);
                params.push((pn, t));
            }
        }
        let plist = if params.is_empty() {
            "void".to_string()
        } else {
            params
                .iter()
                .map(|(pn, t)| self.param_text(pn, t))
                .collect::<Vec<_>>()
                .join(", ")
        };
        let mut header = format!(
            "{} {name}({plist})",
            if kind == Kind::Function {
                "function"
            } else {
                "procedure"
            }
        );
        if let Some(Ty::Int(r)) = &result {
            header.push_str(&int_range_text(*r));
        }
        self.kind = kind;
        self.result = result.clone();
        self.cost = 0;
        self.mult = 1;
        self.ctxs.clear();
        self.frames.clear();
        self.push_frame();
        for (pn, t) in &params {
            self.add_var(pn.clone(), t.clone(), false);
        }
        let body = self.block(if main { 14 } else { 6 }, None);
        self.pop_frame();
        self.sigs.push(Sig {
            name: name.clone(),
            params,
            result,
            function: kind == Kind::Function,
            cost: self.cost.max(1),
        });
        Routine {
            name,
            header,
            proofs: Vec::new(),
            body,
        }
    }

    /// Bounded recursion (R5, LN-065): one recursive function, one
    /// recursive procedure that writes on the way down and up, or two
    /// functions that call each other. Each counts a parameter `a` from
    /// at most `D` (up to 8) down to 0, its measure, with one recursive
    /// call below a guard, so it runs at most `D + 1` deep. Its depth is
    /// usually `D`; sometimes one less, so a call from `D` stops with
    /// L1041; and sometimes its measure is another parameter, which a
    /// recursive call may not make smaller (L1040).
    fn recursive(&mut self) -> Vec<Routine> {
        let d = self.rng.between(1, 8);
        let n = self.fresh();
        let depth_name = format!("DEPTH{n}__COUNT_I");
        let depth = if self.rng.chance(15) { d - 1 } else { d };
        self.consts.push((depth_name.clone(), depth, lit(depth)));
        let mut extras: Vec<Ty> = Vec::new();
        for _ in 0..self.rng.below(3) {
            let t = self.param_ty();
            if !matches!(t, Ty::Arr(..)) || self.rng.chance(50) {
                extras.push(t);
            }
        }
        let shape = self.rng.below(100);
        let names: Vec<(String, Kind)> = match shape {
            0..=44 => vec![(format!("r{}__count_i", self.fresh()), Kind::Function)],
            45..=74 => vec![(format!("q{}", self.fresh()), Kind::Procedure)],
            _ => vec![
                (format!("r{}__count_i", self.fresh()), Kind::Function),
                (format!("r{}__count_i", self.fresh()), Kind::Function),
            ],
        };
        let result = (shape < 45 || shape >= 75).then(|| self.pick_range());
        // Each routine's parameters: the measure, then the others.
        let params: Vec<Vec<(String, Ty)>> = names
            .iter()
            .map(|_| {
                let mut ps = vec![(format!("a{}__count_i", self.fresh()), Ty::Int((0, d)))];
                for t in &extras {
                    let pn = self.param_name(t);
                    ps.push((pn, t.clone()));
                }
                ps
            })
            .collect();
        let mut out = Vec::new();
        for (k, (name, kind)) in names.iter().enumerate() {
            let callee = &names[(k + 1) % names.len()].0;
            let callee_params = &params[(k + 1) % names.len()];
            let ps = &params[k];
            let plist = ps
                .iter()
                .map(|(pn, t)| self.param_text(pn, t))
                .collect::<Vec<_>>()
                .join(", ");
            let mut header = format!(
                "{} {name}({plist})",
                if *kind == Kind::Function {
                    "function"
                } else {
                    "procedure"
                }
            );
            if let Some(r) = result {
                header.push_str(&int_range_text(r));
            }
            let a = ps[0].0.clone();
            let ints: Vec<&String> = ps[1..]
                .iter()
                .filter(|(_, t)| matches!(t, Ty::Int(_)))
                .map(|(pn, _)| pn)
                .collect();
            let measure = match ints.first() {
                Some(other) if self.rng.chance(8) => (*other).clone(),
                _ => a.clone(),
            };
            let proofs = vec![
                format!("-- recursion <= {depth_name};"),
                format!("-- decreases {measure};"),
            ];
            self.kind = *kind;
            self.result = result.map(Ty::Int);
            self.cost = 0;
            self.mult = 1;
            self.ctxs.clear();
            self.frames.clear();
            self.push_frame();
            for (pn, t) in ps {
                self.add_var(pn.clone(), t.clone(), false);
            }
            let guard = E::Bin(
                "<",
                Box::new(E::raw(a.clone())),
                Box::new(E::raw("1__count_i")),
            );
            // The value at the guard, where `a` is 0; below it, at least 1.
            let base = result.map(|r| self.int_into(r, 2));
            let written = (*kind == Kind::Procedure).then(|| self.write_stmt());
            self.narrow(&guard, false);
            let mut args = vec![E::Bin(
                "-",
                Box::new(E::raw(a.clone())),
                Box::new(E::raw("1__count_i")),
            )];
            for (j, (pn, t)) in callee_params[1..].iter().enumerate() {
                let own = &ps[j + 1].0;
                let _ = pn;
                let v = if self.rng.chance(50) {
                    None
                } else {
                    self.value_of(t, 1)
                };
                args.push(v.unwrap_or_else(|| E::raw(own.clone())));
            }
            let call = E::Call(callee.clone(), args);
            let mut body = Block::default();
            match (kind, result) {
                (Kind::Function, Some(r)) => {
                    let base = base.unwrap_or_else(|| E::raw("0"));
                    let id = self.id();
                    body.stmts.push(S::Exit {
                        id,
                        kw: "return",
                        target: None,
                        value: Some(base),
                        guard: Some(guard.clone()),
                    });
                    let value = match self.rng.below(3) {
                        1 => E::Chain("+", vec![call, E::raw(a.clone())]),
                        2 if r.1 >= d => E::Call("maximum".into(), vec![call, E::raw(a.clone())]),
                        _ => call,
                    };
                    let id = self.id();
                    body.stmts.push(S::Exit {
                        id,
                        kw: "return",
                        target: None,
                        value: Some(value),
                        guard: None,
                    });
                }
                _ => {
                    body.stmts.extend(written);
                    let id = self.id();
                    body.stmts.push(S::Exit {
                        id,
                        kw: "return",
                        target: None,
                        value: None,
                        guard: Some(guard.clone()),
                    });
                    let id = self.id();
                    let E::Call(name, args) = call else {
                        unreachable!("a call")
                    };
                    body.stmts.push(S::Call { id, name, args });
                    if self.rng.chance(50) {
                        body.stmts.push(self.write_stmt());
                    }
                    let id = self.id();
                    body.stmts.push(S::Exit {
                        id,
                        kw: "return",
                        target: None,
                        value: None,
                        guard: None,
                    });
                }
            }
            self.pop_frame();
            out.push(Routine {
                name: name.clone(),
                header,
                proofs,
                body,
            });
        }
        // Callable once every body is made: a body's only call into its
        // cycle is the one below its guard.
        let calls = (d + 2) as u64 * 4;
        for (k, (name, kind)) in names.iter().enumerate() {
            self.sigs.push(Sig {
                name: name.clone(),
                params: params[k].clone(),
                result: result.map(Ty::Int),
                function: *kind == Kind::Function,
                cost: calls,
            });
        }
        out
    }

    fn recipe(&mut self) -> String {
        let mut out = String::from("// Types for the generated program.\n");
        let names = ["shade", "mode", "step_kind"];
        let words = ["RED", "GREEN", "BLUE", "AMBER", "OFF"];
        for name in names.iter().take(self.rng.below(3) as usize) {
            let name = name.to_string();
            let unit = name.to_uppercase();
            let count = 2 + self.rng.below(3) as usize;
            let members: Vec<String> = words[..count]
                .iter()
                .map(|w| format!("{w}__{unit}"))
                .collect();
            // `shade` and `step_kind` are ordered, `mode` isn't (LN-300);
            // fixed, so the random sequence is the same as without it.
            let ordered = name != "mode";
            let mark = if ordered { "ordered " } else { "" };
            let _ = writeln!(out, "{mark}choice {name} {{");
            for m in &members {
                let _ = writeln!(out, "    {m},");
            }
            let _ = writeln!(out, "}}\n");
            self.choices.push(ChoiceDef {
                name,
                members,
                ordered,
            });
        }
        let rec_names = ["pair_state", "gauge"];
        for (r, name) in rec_names
            .iter()
            .enumerate()
            .take(self.rng.below(3) as usize)
        {
            let name = name.to_string();
            let unit = name.to_lowercase();
            let mut fields = Vec::new();
            let count = 1 + self.rng.below(3);
            for k in 0..count {
                let n = format!("{}{k}", if r == 0 { "pf" } else { "gf" });
                if self.rng.chance(75) {
                    fields.push((format!("{n}__count_i"), Ty::Int(self.pick_range())));
                } else {
                    fields.push((format!("{n}__flag"), Ty::Flag));
                }
            }
            let _ = writeln!(out, "record {name} {{");
            for (f, t) in &fields {
                match t {
                    Ty::Int(rg) => {
                        let _ = writeln!(out, "    {f}{};", int_range_text(*rg));
                    }
                    _ => {
                        let _ = writeln!(out, "    {f};");
                    }
                }
            }
            let _ = writeln!(out, "}}\n");
            self.recs.push(RecDef { name, unit, fields });
        }
        out
    }

    /// Sometimes, a record with a bit encoding at `wire` (LN-207): flags
    /// and whole numbers of 1 to 20 bits, unsigned or in two's complement,
    /// some with an offset, at random places with reserved gaps, in a
    /// random byte order and bit numbering (all four pairs). Its own random
    /// numbers, so a program without one is the one this seed always gave.
    fn wire_recipe(&mut self, seed: u64) -> String {
        let mut rng = Rng::new(seed ^ 0x0B17_5EED_0B17_5EED);
        if !rng.chance(40) {
            return String::new();
        }
        let order = *rng.pick(&[
            "LEAST_SIGNIFICANT_FIRST__BYTE_ORDER",
            "MOST_SIGNIFICANT_FIRST__BYTE_ORDER",
        ]);
        let numbering = *rng.pick(&[
            "ZERO_IS_LEAST_SIGNIFICANT__BIT_NUMBERING",
            "ZERO_IS_MOST_SIGNIFICANT__BIT_NUMBERING",
        ]);
        let at = |p: u64| {
            if p == 0 {
                "first".to_string()
            } else {
                format!("first + {p}")
            }
        };
        let mut fields: Vec<(String, Ty)> = Vec::new();
        let mut lines: Vec<String> = Vec::new();
        let mut pos: u64 = 0;
        for k in 0..1 + rng.below(4) {
            if rng.chance(30) {
                let gap = 1 + rng.below(5);
                lines.push(format!(
                    "    unused := bits[{} .. {}],",
                    at(pos),
                    at(pos + gap - 1)
                ));
                pos += gap;
            }
            if rng.chance(25) {
                let name = format!("wf{k}__flag");
                lines.push(format!("    {name} := bits[{}],", at(pos)));
                fields.push((name, Ty::Flag));
                pos += 1;
                continue;
            }
            let w = 1 + rng.below(20) as u32;
            let signed = rng.chance(40);
            let offset = if rng.chance(25) {
                rng.between(-5, 5)
            } else {
                0
            };
            let (lo, hi) = if signed {
                (-(1i128 << (w - 1)), (1i128 << (w - 1)) - 1)
            } else {
                (0, (1i128 << w) - 1)
            };
            let name = format!("wf{k}__count_i");
            let mut line = format!(
                "    {name} := bits[{} .. {}]",
                at(pos),
                at(pos + u64::from(w) - 1)
            );
            if signed {
                line.push_str(" TWOS_COMPLEMENT__SIGNEDNESS");
            }
            if offset != 0 {
                let _ = write!(line, " offset {offset}");
            }
            line.push(',');
            lines.push(line);
            fields.push((name, Ty::Int((lo + offset, hi + offset))));
            pos += w as u64;
        }
        let bytes = pos.div_ceil(8) + rng.below(2);
        if bytes * 8 > pos {
            lines.push(format!("    unused := bits[{} .. last],", at(pos)));
        }
        let mut out = String::from("record frame_data {\n");
        for (f, t) in &fields {
            match t {
                Ty::Int(rg) => {
                    let _ = writeln!(out, "    {f}{};", int_range_text(*rg));
                }
                _ => {
                    let _ = writeln!(out, "    {f};");
                }
            }
        }
        let _ = writeln!(
            out,
            "}}\n\nencoding frame_data wire {{\n    byte[{bytes}],\n    {order},\n    {numbering},"
        );
        for l in &lines {
            let _ = writeln!(out, "{l}");
        }
        out.push_str("}\n\n");
        self.wire = Some(self.recs.len());
        self.recs.push(RecDef {
            name: "frame_data".to_string(),
            unit: "frame_data".to_string(),
            fields,
        });
        out
    }

    /// A variable of the `wire` record to encode. (A record literal
    /// written inside the call would be text the repairs can't reach.)
    fn wire_value(&mut self, ri: usize) -> Option<E> {
        let same: Vec<String> = self
            .vars()
            .filter(|(_, _, v)| v.ty == Ty::Rec(ri))
            .map(|(_, _, v)| v.name.clone())
            .collect();
        if same.is_empty() {
            return None;
        }
        Some(E::raw(self.rng.pick(&same).clone()))
    }

    /// A value of the `wire` record, sent through its encoding and back:
    /// `decoded(encoded(r__frame_data, wire), wire)`.
    fn wire_round_trip(&mut self, ri: usize) -> Option<Init> {
        if self.wire != Some(ri) || !self.rng.chance(70) {
            return None;
        }
        let from = self.wire_value(ri)?;
        Some(Init::E(E::Call(
            "decoded".into(),
            vec![
                E::Call("encoded".into(), vec![from, E::raw("wire")]),
                E::raw("wire"),
            ],
        )))
    }

    /// A byte of a `wire` record's frame, written: `to_count(encoded(r,
    /// wire)[first])` or `[last]`.
    fn wire_byte(&mut self) -> Option<E> {
        let ri = self.wire?;
        let from = self.wire_value(ri)?;
        if !self.rng.chance(50) {
            return None;
        }
        let pos = if self.rng.chance(50) {
            Pos::First(None)
        } else {
            Pos::Last(None)
        };
        let frame = E::Call("encoded".into(), vec![from, E::raw("wire")]);
        Some(E::Call(
            "to_count".into(),
            vec![E::Index(
                Box::new(frame),
                vec![Ix {
                    dim: None,
                    pos,
                    len: None,
                }],
            )],
        ))
    }

    pub fn program(seed: u64) -> Prog {
        let mut g = Gen::new(seed);
        let mut recipe = g.recipe();
        recipe.push_str(&g.wire_recipe(seed));
        let mut routines = Vec::new();
        // Bounded recursion first, so the other routines may call it.
        if g.rng.chance(30) {
            routines.extend(g.recursive());
        }
        for _ in 0..g.rng.below(4) {
            routines.push(g.routine(Kind::Function, false));
        }
        for _ in 0..g.rng.below(3) {
            routines.push(g.routine(Kind::Procedure, false));
        }
        routines.push(g.routine(Kind::Procedure, true));
        let mut consts: Vec<(String, String)> = g
            .consts
            .iter()
            .map(|(n, _, text)| (n.clone(), text.clone()))
            .collect();
        for (n, w, v) in &g.bits_consts {
            consts.push((n.clone(), hex(*v, *w)));
        }
        Prog {
            seed,
            recipe,
            consts,
            routines,
        }
    }
}

/// Whether a hole holds `text` as it is (LN-1240): a name, then calls,
/// indices, and fields, with no operator outside the brackets and no
/// text or record literal (the lexer's `expr_hole` and `hole_segments`).
fn hole_holds(text: &str) -> bool {
    let bytes = text.as_bytes();
    if !bytes.first().is_some_and(|b| b.is_ascii_alphabetic()) || text.contains(['{', '}', '"']) {
        return false;
    }
    let word = |b: u8| b.is_ascii_alphanumeric() || b == b'_';
    let (mut depth, mut prev) = (0usize, b'a');
    for &b in bytes {
        let (open, close) = (b == b'(' || b == b'[', b == b')' || b == b']');
        if depth > 0 {
            if open {
                depth += 1;
            } else if close {
                depth -= 1;
                if depth == 0 {
                    prev = b;
                }
            }
            continue;
        }
        let after_value = word(prev) || prev == b')' || prev == b']';
        let ok = if open || b == b'.' {
            after_value
        } else {
            word(b) && (word(prev) || prev == b'.')
        };
        if !ok {
            return false;
        }
        if open {
            depth = 1;
        }
        prev = b;
    }
    depth == 0 && prev != b'.'
}
