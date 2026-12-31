//! `lane syntax FILE.lane`: stage 0's syntax tree of one file, in a
//! canonical text form, so the stage 1 parser (`language/stage1/syntax.lane`)
//! can be compared with it byte for byte (self-hosting.md, milestone 2;
//! LN-1120).
//!
//! The file is lexed and parsed as `lane check` parses it, with no
//! project and no checks. If the parser reports an error, the listing is
//! that first error's code and place, and nothing else:
//!
//! ```text
//! error L0201 12:5
//! ```
//!
//! The lexer's own errors (L0101 to L0117) are not shown: the parser reads
//! the tokens the lexer gives anyway, and its errors follow from them.
//! Otherwise the listing is the tree, one node per line, each child two
//! spaces deeper than its parent:
//!
//! ```text
//! KIND [WORD] [LINE:COLUMN]
//! ```
//!
//! where the place is where the node starts in the file. The tree is the
//! source's, as the parser gives it: what a later pass works out from it
//! is left out (the length `last` stands for, a view's length, which is
//! worked out from its two ends, so a view shows only whether its end is
//! `last`). A chain of one operator, `a + b + c`, is one node with all its
//! operands, as Lane reads it (R14, LN-474). Numbers, bit patterns, and
//! text values are written as the token listing writes them
//! (`language/stage1/tokens.lane`).
//!
//! The kinds, by where they stand:
//!
//! - file: `program`; `use local|lib` with `path NAME`, `item NAME` (with
//!   `as NAME`); `constant NAME` and `variable NAME`; `function NAME` and
//!   `procedure NAME`.
//! - in a declaration: `size` (holding the size), `dimension NAME`,
//!   `range` (low, high, `wrapping`, `denominator`), `range ?`, `delta`,
//!   `order` with `key [FIELD] [ascending|descending]`, and `value`
//!   (holding the value, or a `list` or a `fill`).
//! - in a routine: `parameter NAME`, the result's `range`, `delta` and
//!   `order`, `requires`, `ensures`, `decreases`, `recursion`, `derives`
//!   with `output PATH` and `input PATH`, and its `block`.
//! - in a block: its proof lines first (`decreases`, `invariant` with
//!   `of NAME`), then its statements: declarations, `assign`, a call,
//!   `return` and `leave NAME` and `restart NAME` (with `if`), `context
//!   NAME` (with `for NAME`, `arm`, a `block`, `end NAME`), `on NAME`
//!   (with `branch`, holding `member NAME`, `null` or `not null`, and a
//!   `block`), and `discard`.
//! - an expression: `int`, `decimal`, `float`, `bits`, `true`, `false`,
//!   `null`, `text`, `holes` (with `text`, values, and `format NAME`),
//!   `name`, `index NAME`, `call NAME`, `restarts NAME`, `capacity`,
//!   `used`, `negate`, `not`, `binary OP`, `field NAME`, `element`,
//!   `method NAME`, `record NAME` (with `set NAME`), `is null`, `is not
//!   null`, `first`, `last`, `view` (with `part`, and `end last` or `end
//!   bounded`), `named` (with `dimension NAME`, `all`, `rename NAME`).

use crate::ast::*;
use crate::span::Span;
use std::fmt::Write as _;
use std::process::ExitCode;

/// `lane syntax FILE.lane`.
pub fn command(args: &[String]) -> ExitCode {
    let [file] = args else {
        eprintln!("usage: lane syntax <file.lane>");
        return ExitCode::from(crate::diag::exit::USAGE);
    };
    let source = match std::fs::read_to_string(file) {
        Ok(s) => s,
        Err(e) => {
            eprintln!("cannot read `{file}`: {e}");
            return ExitCode::from(crate::diag::exit::NO_INPUT);
        }
    };
    let (text, clean) = listing(&source);
    print!("{text}");
    if clean {
        ExitCode::SUCCESS
    } else {
        ExitCode::from(crate::diag::exit::COMPILE)
    }
}

/// The listing of one source text, and whether it parsed with no error.
pub fn listing(source: &str) -> (String, bool) {
    let mut diags = Vec::new();
    let tokens = crate::lexer::lex(source, &mut diags, &mut Vec::new());
    let mut p = crate::parser::Parser::new(&tokens).with_source(source);
    let program = p.parse_program();
    if let Some(d) = p.diags.first() {
        return (
            format!("error {} {}:{}\n", d.code, d.span.line, d.span.col),
            false,
        );
    }
    let mut w = Writer::default();
    w.program(&program);
    (w.out, true)
}

#[derive(Default)]
struct Writer {
    out: String,
    depth: usize,
}

/// A text value as the token listing writes it: printable ASCII as it is,
/// `\\` and `\"`, and any other character as `\xHH`.
fn quoted(value: &str) -> String {
    let mut out = String::from("\"");
    for ch in value.chars() {
        match ch {
            '\\' => out.push_str("\\\\"),
            '"' => out.push_str("\\\""),
            ' '..='~' => out.push(ch),
            _ => write!(out, "\\x{:02x}", ch as u32).unwrap(),
        }
    }
    out.push('"');
    out
}

/// A number's digits, and its unit and letter when it is named.
fn number(n: &Num) -> String {
    match &n.unit {
        Some(u) => format!("{} {u}", n.digits),
        None => n.digits.clone(),
    }
}

impl Writer {
    /// One line: the kind and word, then the place, if any.
    fn line(&mut self, what: &str, at: Option<Span>) {
        for _ in 0..self.depth {
            self.out.push_str("  ");
        }
        self.out.push_str(what);
        if let Some(s) = at {
            write!(self.out, " {}:{}", s.line, s.col).unwrap();
        }
        self.out.push('\n');
    }

    /// A line, then what `f` writes, one level deeper.
    fn node(&mut self, what: &str, at: Option<Span>, f: impl FnOnce(&mut Self)) {
        self.line(what, at);
        self.depth += 1;
        f(self);
        self.depth -= 1;
    }

    fn program(&mut self, p: &Program) {
        self.node("program", None, |w| {
            for u in &p.uses {
                w.use_line(u);
            }
            for item in &p.items {
                w.item(item);
            }
        });
    }

    fn use_line(&mut self, u: &Use) {
        let kind = match u.kind {
            UseKind::Local => "use local",
            UseKind::Lib => "use lib",
        };
        self.node(kind, Some(u.span), |w| {
            for n in &u.path {
                w.line(&format!("path {}", n.text), Some(n.span));
            }
            for (item, alias) in u.items.iter().zip(&u.aliases) {
                w.node(&format!("item {}", item.text), Some(item.span), |w| {
                    if let Some(a) = alias {
                        w.line(&format!("as {}", a.text), Some(a.span));
                    }
                });
            }
        });
    }

    fn item(&mut self, item: &Item) {
        match item {
            Item::Decl(d) => self.decl(d),
            Item::Function(f) => self.function(f),
            // A recipe's declaration in a `.lane` file is L0802, so the
            // listing is that error; these are written only for a tree
            // that holds one some other way.
            Item::Record(r) => self.line(&format!("record {}", r.name.text), Some(r.span)),
            Item::Choice(c) => self.line(&format!("choice {}", c.name.text), Some(c.span)),
            Item::TextType(t) => self.line(&format!("type {}", t.name.text), Some(t.span)),
            Item::Unit(u) => self.line(&format!("unit {}", u.name.text), Some(u.span)),
            Item::Outcome(o) => self.line(&format!("outcome {}", o.name.text), Some(o.span)),
            Item::Encoding(e) => self.line(&format!("encoding {}", e.target.text), Some(e.span)),
        }
    }

    fn decl(&mut self, d: &Decl) {
        let kind = if d.is_const { "constant" } else { "variable" };
        self.node(&format!("{kind} {}", d.name.text), Some(d.span), |w| {
            for size in &d.dims {
                w.node("size", None, |w| w.expr(size));
            }
            w.dimensions(&d.names);
            w.range(&d.range);
            w.delta(&d.delta);
            w.order(&d.order);
            if let Some(init) = &d.init {
                w.node("value", None, |w| w.init(init));
            }
        });
    }

    fn dimensions(&mut self, names: &[Name]) {
        for n in names {
            self.line(&format!("dimension {}", n.text), Some(n.span));
        }
    }

    fn range(&mut self, range: &Option<RangeSpec>) {
        match range {
            None => {}
            Some(RangeSpec::Calculated { span }) => self.line("range ?", Some(*span)),
            Some(RangeSpec::Bounds {
                low,
                high,
                span,
                wrapping,
                denominator,
            }) => self.node("range", Some(*span), |w| {
                w.expr(low);
                w.expr(high);
                if let Some(at) = wrapping {
                    w.line("wrapping", Some(*at));
                }
                if let Some(d) = denominator {
                    w.node("denominator", None, |w| w.expr(d));
                }
            }),
        }
    }

    fn delta(&mut self, delta: &Option<Delta>) {
        if let Some(d) = delta {
            self.node("delta", Some(d.span), |w| w.expr(&d.value));
        }
    }

    fn order(&mut self, order: &Option<OrderSpec>) {
        let Some(o) = order else {
            return;
        };
        self.node("order", Some(o.span), |w| {
            for k in &o.keys {
                let mut what = String::from("key");
                if let Some(f) = &k.field {
                    write!(what, " {}", f.text).unwrap();
                }
                match k.descending {
                    Some(true) => what.push_str(" descending"),
                    Some(false) => what.push_str(" ascending"),
                    None => {}
                }
                w.line(&what, Some(k.span));
            }
        });
    }

    fn init(&mut self, init: &Init) {
        match init {
            Init::Expr(e) => self.expr(e),
            Init::Fill { value, span } => self.node("fill", Some(*span), |w| w.expr(value)),
            Init::List {
                items, keys, open, ..
            } => self.node("list", Some(*open), |w| {
                if keys.is_empty() {
                    for item in items {
                        w.init(item);
                    }
                } else {
                    for (key, item) in keys.iter().zip(items) {
                        w.node(&format!("key {}", key.text), Some(key.span), |w| {
                            w.init(item)
                        });
                    }
                }
            }),
        }
    }

    fn function(&mut self, f: &Function) {
        let kind = if f.is_procedure {
            "procedure"
        } else {
            "function"
        };
        self.node(&format!("{kind} {}", f.name.text), Some(f.span), |w| {
            for p in &f.params {
                w.node(
                    &format!("parameter {}", p.name.text),
                    Some(p.name.span),
                    |w| {
                        for size in &p.dims {
                            match size {
                                Some(e) => w.node("size", None, |w| w.expr(e)),
                                None => w.line("size", None),
                            }
                        }
                        w.dimensions(&p.names);
                        w.range(&p.range);
                        w.delta(&p.delta);
                        w.order(&p.order);
                    },
                );
            }
            w.range(&f.result_range);
            w.delta(&f.result_delta);
            w.order(&f.result_order);
            for e in &f.requires {
                w.node("requires", None, |w| w.expr(e));
            }
            for e in &f.ensures {
                w.node("ensures", None, |w| w.expr(e));
            }
            if !f.decreases.is_empty() {
                w.node("decreases", None, |w| {
                    for e in &f.decreases {
                        w.expr(e);
                    }
                });
            }
            if let Some(e) = &f.recursion {
                w.node("recursion", None, |w| w.expr(e));
            }
            for d in &f.derives {
                w.node("derives", Some(d.span), |w| {
                    w.line(
                        &format!("output {}", d.output.show()),
                        Some(d.output.span()),
                    );
                    for i in &d.inputs {
                        w.line(&format!("input {}", i.show()), Some(i.span()));
                    }
                });
            }
            w.block(&f.body);
        });
    }

    fn block(&mut self, b: &Block) {
        self.node("block", Some(b.open), |w| {
            for p in &b.proofs {
                let kind = match p.kind {
                    ProofKind::Decreases => "decreases",
                    ProofKind::Invariant => "invariant",
                };
                w.node(kind, Some(p.span), |w| {
                    if let Some(of) = &p.of {
                        w.line(&format!("of {}", of.text), Some(of.span));
                    }
                    w.expr(&p.expr);
                });
            }
            for s in &b.stmts {
                w.stmt(s);
            }
        });
    }

    fn guard(&mut self, cond: &Option<Expr>) {
        if let Some(c) = cond {
            self.node("if", None, |w| w.expr(c));
        }
    }

    fn stmt(&mut self, s: &Stmt) {
        let at = Some(s.span);
        match &s.kind {
            StmtKind::Decl(d) => self.decl(d),
            StmtKind::Assign { target, value } => self.node("assign", at, |w| {
                w.expr(target);
                w.expr(value);
            }),
            StmtKind::AssignList { target, init } => self.node("assign", at, |w| {
                w.expr(target);
                w.init(init);
            }),
            StmtKind::Call(e) => self.expr(e),
            StmtKind::Return { value, cond } => self.node("return", at, |w| {
                if let Some(v) = value {
                    w.expr(v);
                }
                w.guard(cond);
            }),
            StmtKind::Leave { target, cond } => {
                self.node(&format!("leave {}", target.text), at, |w| w.guard(cond))
            }
            StmtKind::Restart { target, cond } => {
                self.node(&format!("restart {}", target.text), at, |w| w.guard(cond))
            }
            StmtKind::Context {
                name,
                each,
                arms,
                default,
                end_name,
            } => self.node(&format!("context {}", name.text), at, |w| {
                if let Some(each) = each {
                    w.node(
                        &format!("for {}", each.item.text),
                        Some(each.item.span),
                        |w| w.expr(&each.array),
                    );
                }
                for arm in arms {
                    w.node("arm", None, |w| {
                        w.expr(&arm.cond);
                        w.block(&arm.body);
                    });
                }
                if let Some(b) = default {
                    w.block(b);
                }
                w.line(&format!("end {}", end_name.text), Some(end_name.span));
            }),
            StmtKind::On {
                name,
                value,
                branches,
                end_name,
            } => self.node(&format!("on {}", name.text), at, |w| {
                w.expr(value);
                for b in branches {
                    w.node("branch", None, |w| {
                        for l in &b.labels {
                            match l {
                                OnLabel::Member(m) => {
                                    w.line(&format!("member {}", m.text), Some(m.span))
                                }
                                OnLabel::Null(s) => w.line("null", Some(*s)),
                                OnLabel::NotNull(s) => w.line("not null", Some(*s)),
                            }
                        }
                        w.block(&b.body);
                    });
                }
                w.line(&format!("end {}", end_name.text), Some(end_name.span));
            }),
            StmtKind::Discard(e) => self.node("discard", at, |w| w.expr(e)),
        }
    }

    /// A view's end: `last`, or a position before it.
    fn end(&mut self, length: Option<&Expr>) {
        self.line(
            if length.is_some() {
                "end bounded"
            } else {
                "end last"
            },
            None,
        );
    }

    fn exprs(&mut self, es: &[Expr]) {
        for e in es {
            self.expr(e);
        }
    }

    fn expr(&mut self, e: &Expr) {
        let at = Some(e.span);
        match &e.kind {
            ExprKind::Int(n) => self.line(&format!("int {}", number(n)), at),
            ExprKind::Decimal(n) => self.line(&format!("decimal {}", number(n)), at),
            ExprKind::Float { digits, .. } => self.line(&format!("float {}", number(digits)), at),
            ExprKind::Bits(v) => self.line(&format!("bits 0x{v:x}"), at),
            ExprKind::Bool(b) => self.line(if *b { "true" } else { "false" }, at),
            ExprKind::Null => self.line("null", at),
            ExprKind::Str(s) => self.line(&format!("text {}", quoted(s)), at),
            ExprKind::Holes { parts, .. } => self.node("holes", at, |w| {
                for part in parts {
                    match part {
                        HolePart::Text(t) => w.line(&format!("text {}", quoted(t)), None),
                        HolePart::Value(v) | HolePart::Fixed(v, _) => w.expr(v),
                        HolePart::Formatted(v, f) => {
                            w.node(&format!("format {}", f.name.text), Some(f.name.span), |w| {
                                w.expr(v)
                            })
                        }
                    }
                }
            }),
            ExprKind::Name(n) => self.line(&format!("name {}", n.text), at),
            ExprKind::Index { base, indices } => {
                self.node(&format!("index {}", base.text), at, |w| w.exprs(indices))
            }
            ExprKind::Call { callee, args } => {
                self.node(&format!("call {}", callee.text), at, |w| w.exprs(args))
            }
            ExprKind::Restarts(n) => self.line(&format!("restarts {}", n.text), at),
            ExprKind::Length { base, used } => {
                self.node(if *used { "used" } else { "capacity" }, at, |w| {
                    w.expr(base)
                })
            }
            ExprKind::DimLength { base, name, .. } => {
                self.node(&format!("capacity {name}"), at, |w| w.expr(base))
            }
            ExprKind::Transposed { base, .. } => self.node("transposed", at, |w| w.expr(base)),
            ExprKind::Unary { op, operand } => {
                let kind = match op {
                    UnOp::Neg => "negate",
                    UnOp::Not => "not",
                };
                self.node(kind, at, |w| w.expr(operand));
            }
            ExprKind::Binary {
                op: BinOp::Div(r), ..
            } if *r != Rounding::Exact => {
                // `(a / b).round_toward_zero()`: the parser puts the
                // method on the `/` (R104); it is written as it was.
                let exact = Expr::new(
                    match &e.kind {
                        ExprKind::Binary { lhs, rhs, .. } => ExprKind::Binary {
                            op: BinOp::Div(Rounding::Exact),
                            lhs: lhs.clone(),
                            rhs: rhs.clone(),
                        },
                        _ => unreachable!("matched above"),
                    },
                    e.span,
                );
                self.node(&format!("method {}", r.method()), at, |w| w.expr(&exact));
            }
            ExprKind::Binary { op, .. } => {
                // A chain of one operator is one node (R14, LN-474).
                let operands = e.operands();
                self.node(&format!("binary {}", op.symbol()), at, |w| {
                    for o in operands {
                        w.expr(o);
                    }
                });
            }
            ExprKind::Field { base, field } => {
                self.node(&format!("field {}", field.text), at, |w| w.expr(base))
            }
            ExprKind::Element { base, indices } => self.node("element", at, |w| {
                w.expr(base);
                w.exprs(indices);
            }),
            ExprKind::MethodCall {
                receiver,
                method,
                args,
            } => self.node(&format!("method {}", method.text), at, |w| {
                w.expr(receiver);
                w.exprs(args);
            }),
            ExprKind::RecordLit { ty, fields, .. } => {
                self.node(&format!("record {}", ty.text), at, |w| {
                    for f in fields {
                        w.node(&format!("set {}", f.name.text), Some(f.name.span), |w| {
                            w.init(&f.init)
                        });
                    }
                })
            }
            ExprKind::IsNull { value, negated } => {
                self.node(if *negated { "is not null" } else { "is null" }, at, |w| {
                    w.expr(value)
                })
            }
            ExprKind::First => self.line("first", at),
            ExprKind::Last { .. } => self.line("last", at),
            ExprKind::View {
                base,
                start,
                length,
                rest,
            } => self.node("view", at, |w| {
                w.expr(base);
                w.expr(start);
                w.end(length.as_deref());
                for part in rest {
                    w.node("part", None, |w| {
                        w.expr(&part.start);
                        if let Some(l) = &part.length {
                            w.end(l.as_ref());
                        }
                    });
                }
            }),
            ExprKind::Named { base, parts } => self.node("named", at, |w| {
                w.expr(base);
                for part in parts {
                    match &part.kind {
                        NamedKind::Index(i) => w.node(
                            &format!("dimension {}", part.name.text),
                            Some(part.span),
                            |w| w.expr(i),
                        ),
                        NamedKind::Range(s, l) => w.node(
                            &format!("dimension {}", part.name.text),
                            Some(part.span),
                            |w| {
                                w.expr(s);
                                w.end(l.as_ref());
                            },
                        ),
                        NamedKind::All(s) => w.node(
                            &format!("dimension {}", part.name.text),
                            Some(part.span),
                            |w| w.line("all", Some(*s)),
                        ),
                        NamedKind::Rename(to) => w.node(
                            &format!("dimension {}", part.name.text),
                            Some(part.span),
                            |w| w.line(&format!("rename {}", to.text), Some(to.span)),
                        ),
                    }
                }
            }),
            ExprKind::Convert { value, .. } => self.node("convert", at, |w| w.expr(value)),
            ExprKind::RangeCheck { value, .. } => self.node("range check", at, |w| w.expr(value)),
            ExprKind::Stop { code, .. } => self.line(&format!("stop {code}"), at),
        }
    }
}

#[cfg(test)]
mod tests {
    use super::listing;

    #[test]
    fn a_small_program_is_listed_as_a_tree() {
        let source = "\
use local lexer { scanned__scan as scan__scan };
constant LIMIT__COUNT_I := 20_000__count_i;
function twice__count_i(x__count_i range 0 .. 9__count_i) range 0 .. 18__count_i {
    return x__count_i + x__count_i + 0;
} end twice__count_i;
";
        let (text, clean) = listing(source);
        assert!(clean, "{text}");
        assert_eq!(
            text,
            "\
program
  use local 1:1
    path lexer 1:11
    item scanned__scan 1:19
      as scan__scan 1:36
  constant LIMIT__COUNT_I 2:1
    value
      int 20000 count_i 2:28
  function twice__count_i 3:1
    parameter x__count_i 3:25
      range 3:36
        int 0 3:42
        int 9 count_i 3:47
    range 3:59
      int 0 3:65
      int 18 count_i 3:70
    block 3:82
      return 4:5
        binary + 4:12
          name x__count_i 4:12
          name x__count_i 4:25
          int 0 4:38
"
        );
    }

    #[test]
    fn the_first_syntax_error_is_listed_alone() {
        let (text, clean) = listing("procedure p(void) {\n    x := ;\n} end p;\n");
        assert!(!clean);
        assert_eq!(text, "error L0201 2:10\n");
    }

    #[test]
    fn a_view_shows_whether_it_ends_at_last() {
        let source = "procedure p(xs__byte[]) {\n    write_output(xs__byte[first + 1__count_i .. last]);\n    write_output(xs__byte[all]);\n} end p;\n";
        let (text, clean) = listing(source);
        assert!(clean, "{text}");
        assert!(text.contains("      call write_output 2:5\n        view 2:18\n          name xs__byte 2:18\n          binary + 2:27\n"), "{text}");
        assert!(text.contains("          end last\n"), "{text}");
        assert!(
            text.contains("          first 3:27\n          end last\n"),
            "{text}"
        );
    }
}
