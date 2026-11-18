//! Recursive-descent parser for the stage 0 subset.
//!
//! Grammar (provisional, see docs/design-notes.md):
//!
//! ```text
//! program   := item*
//! item      := decl | function
//! decl      := ("constant" | "variable") NAME ("[" expr "]")* ":=" init ";"
//! init      := expr | "{" "all" expr "}" | "{" (init ",")* "}"
//! function  := "function" NAME NAME "(" params ")" contract* block   -- result name, then function name
//!            | "procedure" NAME "(" params ")" contract* block
//! params    := "void" | NAME ("," NAME)* ","?      -- always by value
//! contract  := ("requires" | "ensures") expr ";"
//! block     := "{" stmt* "}"
//! stmt      := decl
//!            | "start" NAME (block | arms) "end" NAME
//! arms      := "if" expr block ("else" "if" expr block)* ("else" block)?
//!            | ("leave" | "restart") NAME ("if" expr)? ";"
//!            | "return" expr? ";"
//!            | place ":=" expr ";"
//!            | call ";"
//! expr      := unary (BINOP unary)*      -- no precedence: see R14
//! unary     := "-" primary | "not" primary | primary
//! primary   := INT | DECIMAL | STRING | "true" | "false" | "(" expr ")"
//!            | NAME ("(" args ")" | ("[" expr "]")+)?
//! ```

use crate::ast::*;
use crate::diag::Diagnostic;
use crate::lexer::{Kw, Tok, Token};
use crate::span::Span;

pub struct Parser<'a> {
    toks: &'a [Token],
    pos: usize,
    pub diags: Vec<Diagnostic>,
}

type PResult<T> = Result<T, ()>;

impl<'a> Parser<'a> {
    pub fn new(toks: &'a [Token]) -> Self {
        Parser {
            toks,
            pos: 0,
            diags: Vec::new(),
        }
    }

    fn peek(&self) -> &Tok {
        &self.toks[self.pos].tok
    }

    fn peek_at(&self, n: usize) -> &Tok {
        let i = (self.pos + n).min(self.toks.len() - 1);
        &self.toks[i].tok
    }

    fn span(&self) -> Span {
        self.toks[self.pos].span
    }

    fn prev_span(&self) -> Span {
        self.toks[self.pos.saturating_sub(1)].span
    }

    fn bump(&mut self) -> &Token {
        let t = &self.toks[self.pos];
        if self.pos < self.toks.len() - 1 {
            self.pos += 1;
        }
        t
    }

    fn at_kw(&self, k: Kw) -> bool {
        *self.peek() == Tok::Keyword(k)
    }

    fn eat(&mut self, t: &Tok) -> bool {
        if self.peek() == t {
            self.bump();
            true
        } else {
            false
        }
    }

    fn eat_kw(&mut self, k: Kw) -> bool {
        self.eat(&Tok::Keyword(k))
    }

    fn error_expected(&mut self, what: &str) {
        let found = self.peek().describe();
        let span = self.span();
        self.diags.push(Diagnostic::error(
            "L0201",
            span,
            format!("expected {what}, found {found}"),
        ));
    }

    fn expect(&mut self, t: Tok, what: &str) -> PResult<Span> {
        if *self.peek() == t {
            Ok(self.bump().span)
        } else {
            self.error_expected(what);
            Err(())
        }
    }

    fn expect_kw(&mut self, k: Kw, what: &str) -> PResult<Span> {
        self.expect(Tok::Keyword(k), what)
    }

    fn name(&mut self, what: &str) -> PResult<Name> {
        if let Tok::Ident(text) = self.peek().clone() {
            let span = self.bump().span;
            Ok(Name {
                norm: text.to_ascii_lowercase(),
                text,
                span,
            })
        } else {
            self.error_expected(what);
            Err(())
        }
    }

    /// Skip to just after the next `;`, or to a `}` / EOF (not consumed).
    fn sync_stmt(&mut self) {
        loop {
            match self.peek() {
                Tok::Semi => {
                    self.bump();
                    return;
                }
                Tok::RBrace | Tok::Eof => return,
                Tok::LBrace => {
                    self.skip_braced();
                }
                _ => {
                    self.bump();
                }
            }
        }
    }

    fn skip_braced(&mut self) {
        let mut depth = 0usize;
        loop {
            match self.peek() {
                Tok::LBrace => depth += 1,
                Tok::RBrace => {
                    depth -= 1;
                    if depth == 0 {
                        self.bump();
                        return;
                    }
                }
                Tok::Eof => return,
                _ => {}
            }
            self.bump();
        }
    }

    /// Skip to the next top-level item keyword.
    fn sync_item(&mut self) {
        loop {
            match self.peek() {
                Tok::Eof => return,
                Tok::Keyword(Kw::Constant)
                | Tok::Keyword(Kw::Variable)
                | Tok::Keyword(Kw::Function)
                | Tok::Keyword(Kw::Procedure)
                    if self.span().col == 1 =>
                {
                    return
                }
                Tok::LBrace => self.skip_braced(),
                _ => {
                    self.bump();
                }
            }
        }
    }

    pub fn parse_program(&mut self) -> Program {
        let mut program = Program::default();
        let mut prev_end_line = 0u32;
        while *self.peek() != Tok::Eof {
            let start = self.span();
            if start.line == prev_end_line {
                self.diags.push(Diagnostic::error(
                    "L0904",
                    start,
                    "each declaration goes on its own line",
                ));
            }
            let item = match self.peek() {
                Tok::Keyword(Kw::Constant) | Tok::Keyword(Kw::Variable) => {
                    self.decl().map(Item::Decl)
                }
                Tok::Keyword(Kw::Function) | Tok::Keyword(Kw::Procedure) => {
                    self.function().map(Item::Function)
                }
                Tok::Keyword(Kw::Use) | Tok::Keyword(Kw::Compare) => {
                    let span = self.span();
                    self.diags.push(Diagnostic::error(
                        "L0202",
                        span,
                        "this construct is not implemented in stage 0",
                    ));
                    Err(())
                }
                _ => {
                    self.error_expected("`constant`, `variable`, `function`, or `procedure`");
                    Err(())
                }
            };
            match item {
                Ok(item) => {
                    prev_end_line = self.prev_span().end_line;
                    program.items.push(item);
                }
                Err(()) => {
                    self.bump();
                    self.sync_item();
                    prev_end_line = 0;
                }
            }
        }
        program
    }

    fn decl(&mut self) -> PResult<Decl> {
        let start = self.span();
        let is_const = self.at_kw(Kw::Constant);
        self.bump();
        let name = self.name("a name")?;
        let mut dims = Vec::new();
        while self.eat(&Tok::LBracket) {
            dims.push(self.expr()?);
            self.expect(Tok::RBracket, "`]`")?;
        }
        if !self.eat(&Tok::Assign) {
            self.error_expected("`:=` (every constant and variable needs a starting value)");
            return Err(());
        }
        let init = self.init()?;
        let end = self.expect(Tok::Semi, "`;`")?;
        Ok(Decl {
            is_const,
            name,
            dims,
            init,
            span: start.to(end),
        })
    }

    fn init(&mut self) -> PResult<Init> {
        if *self.peek() != Tok::LBrace {
            return Ok(Init::Expr(self.expr()?));
        }
        let open = self.bump().span;
        if self.eat_kw(Kw::All) {
            let value = self.expr()?;
            let close = self.expect(Tok::RBrace, "`}`")?;
            return Ok(Init::Fill {
                value,
                span: open.to(close),
            });
        }
        let mut items = Vec::new();
        loop {
            if *self.peek() == Tok::RBrace {
                break;
            }
            let item = self.init()?;
            if !self.eat(&Tok::Comma) {
                if *self.peek() == Tok::RBrace {
                    self.diags.push(
                        Diagnostic::error("L0602", item.span(), "missing trailing comma")
                            .with_help("every item ends with `,`, including the last"),
                    );
                    items.push(item);
                    break;
                }
                self.error_expected("`,`");
                return Err(());
            }
            items.push(item);
        }
        let close = self.expect(Tok::RBrace, "`}`")?;
        Ok(Init::List { items, open, close })
    }

    fn function(&mut self) -> PResult<Function> {
        let is_procedure = self.at_kw(Kw::Procedure);
        let start = self.bump().span; // `function` or `procedure`
        let result = if is_procedure {
            None
        } else if self.at_kw(Kw::Void) {
            let span = self.bump().span;
            self.diags.push(
                Diagnostic::error(
                    "L0208",
                    span,
                    "a function without a result is a `procedure`",
                )
                .with_help("write `procedure name(...)` instead of `function void name(...)`"),
            );
            None
        } else {
            Some(self.name("the result name")?)
        };
        let name = self.name("a function name")?;
        self.expect(Tok::LParen, "`(`")?;
        let mut params = Vec::new();
        if self.eat_kw(Kw::Void) {
            self.expect(Tok::RParen, "`)` after `void`")?;
        } else if *self.peek() == Tok::RParen {
            let span = self.span();
            self.diags.push(
                Diagnostic::error("L0201", span, "an empty parameter list is written `(void)`")
                    .with_help("write `(void)` to declare no parameters"),
            );
            self.bump();
        } else {
            loop {
                if self.at_kw(Kw::In) || self.at_kw(Kw::Out) {
                    let span = self.span();
                    self.diags.push(
                        Diagnostic::error("L0624", span, "parameters are always passed by value")
                            .with_help("remove `in`/`out`; return a value (or a record) instead"),
                    );
                    self.bump();
                    self.eat_kw(Kw::Out);
                }
                let pname = self.name("a parameter name")?;
                params.push(Param { name: pname });
                if self.eat(&Tok::Comma) {
                    if *self.peek() == Tok::RParen {
                        self.bump();
                        break;
                    }
                    continue;
                }
                self.expect(Tok::RParen, "`,` or `)`")?;
                break;
            }
        }
        let mut requires = Vec::new();
        let mut ensures = Vec::new();
        loop {
            if self.eat_kw(Kw::Requires) {
                requires.push(self.expr()?);
                self.expect(Tok::Semi, "`;`")?;
            } else if self.eat_kw(Kw::Ensures) {
                ensures.push(self.expr()?);
                self.expect(Tok::Semi, "`;`")?;
            } else {
                break;
            }
        }
        let body = self.block()?;
        let span = start.to(body.close);
        Ok(Function {
            result,
            name,
            params,
            requires,
            ensures,
            body,
            span,
        })
    }

    fn block(&mut self) -> PResult<Block> {
        let open = self.expect(Tok::LBrace, "`{`")?;
        let mut stmts: Vec<Stmt> = Vec::new();
        let mut prev_end_line = open.line;
        loop {
            match self.peek() {
                Tok::RBrace => break,
                Tok::Eof => {
                    self.error_expected("`}`");
                    return Err(());
                }
                _ => {}
            }
            let start = self.span();
            if start.line == prev_end_line {
                self.diags.push(
                    Diagnostic::error("L0904", start, "each statement goes on its own line")
                        .with_help("put a line break before this statement"),
                );
            }
            match self.stmt() {
                Ok(s) => {
                    prev_end_line = self.prev_span().end_line;
                    stmts.push(s);
                }
                Err(()) => {
                    self.sync_stmt();
                    prev_end_line = self.prev_span().end_line;
                }
            }
        }
        let close = self.bump().span;
        Ok(Block { stmts, open, close })
    }

    fn opt_if(&mut self) -> PResult<Option<Expr>> {
        if self.eat_kw(Kw::If) {
            Ok(Some(self.expr()?))
        } else {
            Ok(None)
        }
    }

    fn stmt(&mut self) -> PResult<Stmt> {
        let start = self.span();
        match self.peek().clone() {
            Tok::Keyword(Kw::Constant) | Tok::Keyword(Kw::Variable) => {
                let d = self.decl()?;
                let span = d.span;
                Ok(Stmt {
                    kind: StmtKind::Decl(d),
                    span,
                })
            }
            Tok::Keyword(Kw::Start) => {
                self.bump();
                let name = self.name("a context name")?;
                let mut arms = Vec::new();
                let mut default = None;
                if self.eat_kw(Kw::If) {
                    let cond = self.expr()?;
                    let body = self.block()?;
                    arms.push(Branch { cond, body });
                    while self.eat_kw(Kw::Else) {
                        if self.eat_kw(Kw::If) {
                            let cond = self.expr()?;
                            let body = self.block()?;
                            arms.push(Branch { cond, body });
                        } else {
                            default = Some(self.block()?);
                            break;
                        }
                    }
                } else {
                    default = Some(self.block()?);
                }
                self.expect_kw(Kw::End, "`end` followed by the context name")?;
                let end_name = self.name("the context name after `end`")?;
                let span = start.to(end_name.span);
                Ok(Stmt {
                    kind: StmtKind::Context {
                        name,
                        arms,
                        default,
                        end_name,
                    },
                    span,
                })
            }
            Tok::Keyword(Kw::If) => {
                self.diags.push(
                    Diagnostic::error("L0209", start, "a condition must belong to a named context")
                        .with_help(
                            "write `start context_name if condition { ... } end context_name`",
                        ),
                );
                Err(())
            }
            Tok::Keyword(Kw::Else) => {
                self.diags.push(Diagnostic::error(
                    "L0207",
                    start,
                    "`else` must directly follow the `}` of an `if` arm in a `start` line",
                ));
                self.bump();
                let _ = self.block();
                Err(())
            }
            Tok::Keyword(Kw::Leave) | Tok::Keyword(Kw::Restart) => {
                let is_leave = self.at_kw(Kw::Leave);
                self.bump();
                let target = self.name("the name of the context")?;
                let cond = self.opt_if()?;
                let end = self.expect(Tok::Semi, "`;`")?;
                let kind = if is_leave {
                    StmtKind::Leave { target, cond }
                } else {
                    StmtKind::Restart { target, cond }
                };
                Ok(Stmt {
                    kind,
                    span: start.to(end),
                })
            }
            Tok::Keyword(Kw::Return) => {
                self.bump();
                let value = if *self.peek() == Tok::Semi {
                    None
                } else {
                    Some(self.expr()?)
                };
                let end = self.expect(Tok::Semi, "`;`")?;
                Ok(Stmt {
                    kind: StmtKind::Return(value),
                    span: start.to(end),
                })
            }
            Tok::Keyword(Kw::Compare) | Tok::Keyword(Kw::Use) => {
                self.diags.push(Diagnostic::error(
                    "L0202",
                    start,
                    "this construct is not implemented in stage 0",
                ));
                Err(())
            }
            Tok::Ident(_) => {
                let place = self.primary()?;
                if self.eat(&Tok::Assign) {
                    if !matches!(place.kind, ExprKind::Name(_) | ExprKind::Index { .. }) {
                        self.diags.push(Diagnostic::error(
                            "L0201",
                            place.span,
                            "only a variable or an array element can be assigned",
                        ));
                    }
                    let value = self.expr()?;
                    let end = self.expect(Tok::Semi, "`;`")?;
                    return Ok(Stmt {
                        kind: StmtKind::Assign {
                            target: place,
                            value,
                        },
                        span: start.to(end),
                    });
                }
                if matches!(place.kind, ExprKind::Call { .. }) {
                    let end = self.expect(Tok::Semi, "`;`")?;
                    return Ok(Stmt {
                        kind: StmtKind::Call(place),
                        span: start.to(end),
                    });
                }
                self.error_expected("`:=` or a function call");
                Err(())
            }
            _ => {
                self.error_expected("a statement");
                Err(())
            }
        }
    }

    fn binop(&self) -> Option<BinOp> {
        Some(match self.peek() {
            Tok::Plus => BinOp::Add,
            Tok::Minus => BinOp::Sub,
            Tok::Star => BinOp::Mul,
            Tok::Slash => BinOp::Div,
            Tok::EqEq => BinOp::Eq,
            Tok::NotEq => BinOp::Ne,
            Tok::Lt => BinOp::Lt,
            Tok::Le => BinOp::Le,
            Tok::Gt => BinOp::Gt,
            Tok::Ge => BinOp::Ge,
            Tok::Keyword(Kw::And) => BinOp::And,
            Tok::Keyword(Kw::Or) => BinOp::Or,
            _ => return None,
        })
    }

    /// Expressions have no precedence (R14): a chain may repeat only one
    /// associative operator. Anything else needs parentheses.
    pub fn expr(&mut self) -> PResult<Expr> {
        let first = self.unary()?;
        let mut operands = vec![first];
        let mut ops: Vec<(BinOp, Span)> = Vec::new();
        while let Some(op) = self.binop() {
            let span = self.bump().span;
            ops.push((op, span));
            operands.push(self.unary()?);
        }
        if ops.len() > 1 {
            let first_op = ops[0].0;
            if let Some((op, span)) = ops.iter().find(|(o, _)| *o != first_op) {
                self.diags.push(
                    Diagnostic::error(
                        "L0301",
                        *span,
                        format!(
                            "`{}` and `{}` are mixed without parentheses",
                            first_op.symbol(),
                            op.symbol()
                        ),
                    )
                    .with_help("Lane has no operator precedence; add parentheses to group"),
                );
            } else if !first_op.is_associative() {
                let span = ops[1].1;
                self.diags.push(
                    Diagnostic::error(
                        "L0302",
                        span,
                        format!("`{}` cannot be chained", first_op.symbol()),
                    )
                    .with_help("add parentheses, e.g. `(a - b) - c`"),
                );
            }
        }
        let mut iter = operands.into_iter();
        let mut acc = iter.next().unwrap();
        for ((op, _), rhs) in ops.into_iter().zip(iter) {
            let span = acc.span.to(rhs.span);
            acc = Expr {
                kind: ExprKind::Binary {
                    op,
                    lhs: Box::new(acc),
                    rhs: Box::new(rhs),
                },
                span,
            };
        }
        Ok(acc)
    }

    fn unary(&mut self) -> PResult<Expr> {
        let start = self.span();
        let op = match self.peek() {
            Tok::Minus => Some(UnOp::Neg),
            Tok::Keyword(Kw::Not) => Some(UnOp::Not),
            _ => None,
        };
        if let Some(op) = op {
            self.bump();
            let operand = self.primary()?;
            let span = start.to(operand.span);
            return Ok(Expr {
                kind: ExprKind::Unary {
                    op,
                    operand: Box::new(operand),
                },
                span,
            });
        }
        self.primary()
    }

    fn primary(&mut self) -> PResult<Expr> {
        let start = self.span();
        match self.peek().clone() {
            Tok::Int(s) => {
                self.bump();
                Ok(Expr {
                    kind: ExprKind::Int(s),
                    span: start,
                })
            }
            Tok::Keyword(Kw::True) | Tok::Keyword(Kw::False) => {
                let value = self.at_kw(Kw::True);
                self.bump();
                Ok(Expr {
                    kind: ExprKind::Bool(value),
                    span: start,
                })
            }
            Tok::Decimal(s) => {
                self.bump();
                Ok(Expr {
                    kind: ExprKind::Decimal(s),
                    span: start,
                })
            }
            Tok::Str(s) => {
                self.bump();
                Ok(Expr {
                    kind: ExprKind::Str(s),
                    span: start,
                })
            }
            Tok::LParen => {
                self.bump();
                let inner = self.expr()?;
                let end = self.expect(Tok::RParen, "`)`")?;
                Ok(Expr {
                    kind: inner.kind,
                    span: start.to(end),
                })
            }
            Tok::Ident(_) => {
                let name = self.name("a name")?;
                if self.eat(&Tok::LParen) {
                    let mut args = Vec::new();
                    if !self.eat(&Tok::RParen) {
                        loop {
                            args.push(self.expr()?);
                            if self.eat(&Tok::Comma) {
                                if self.eat(&Tok::RParen) {
                                    break;
                                }
                                continue;
                            }
                            self.expect(Tok::RParen, "`,` or `)`")?;
                            break;
                        }
                    }
                    let end = self.prev_span();
                    return Ok(Expr {
                        kind: ExprKind::Call { callee: name, args },
                        span: start.to(end),
                    });
                }
                if *self.peek() == Tok::LBracket {
                    let mut indices = Vec::new();
                    while self.eat(&Tok::LBracket) {
                        indices.push(self.expr()?);
                        self.expect(Tok::RBracket, "`]`")?;
                    }
                    let end = self.prev_span();
                    return Ok(Expr {
                        kind: ExprKind::Index {
                            base: name,
                            indices,
                        },
                        span: start.to(end),
                    });
                }
                Ok(Expr {
                    span: name.span,
                    kind: ExprKind::Name(name),
                })
            }
            _ => {
                self.error_expected("an expression");
                Err(())
            }
        }
    }

    #[allow(dead_code)]
    fn lookahead_is(&self, n: usize, t: &Tok) -> bool {
        self.peek_at(n) == t
    }
}
