//! Abstract syntax tree for the stage 0 subset of Lane.

use crate::span::Span;

#[derive(Debug, Clone)]
pub struct Name {
    /// As written in the source.
    pub text: String,
    /// Lowercased. Names are case-insensitive (R28).
    pub norm: String,
    pub span: Span,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum BinOp {
    Add,
    Sub,
    Mul,
    Div,
    Eq,
    Ne,
    Lt,
    Le,
    Gt,
    Ge,
    And,
    Or,
    // Bit patterns (R63): per-bit xor, shifts, rotations, wrapping arithmetic.
    Xor,
    ShiftLeft,
    ShiftRight,
    RotateLeft,
    RotateRight,
    WrapAdd,
    WrapSub,
    WrapMul,
    // `rem` (sign of the left side, pairs with `/`) and `mod` (sign of the
    // right side), as in Ada (R64).
    Rem,
    Mod,
}

impl BinOp {
    /// Operators that may be chained without parentheses (R14).
    pub fn is_associative(self) -> bool {
        matches!(
            self,
            BinOp::Add
                | BinOp::Mul
                | BinOp::And
                | BinOp::Or
                | BinOp::Xor
                | BinOp::WrapAdd
                | BinOp::WrapMul
        )
    }

    pub fn symbol(self) -> &'static str {
        match self {
            BinOp::Add => "+",
            BinOp::Sub => "-",
            BinOp::Mul => "*",
            BinOp::Div => "/",
            BinOp::Eq => "==",
            BinOp::Ne => "!=",
            BinOp::Lt => "<",
            BinOp::Le => "<=",
            BinOp::Gt => ">",
            BinOp::Ge => ">=",
            BinOp::And => "and",
            BinOp::Or => "or",
            BinOp::Xor => "xor",
            BinOp::ShiftLeft => "<<",
            BinOp::ShiftRight => ">>",
            BinOp::RotateLeft => "<<%",
            BinOp::RotateRight => ">>%",
            BinOp::WrapAdd => "+%",
            BinOp::WrapSub => "-%",
            BinOp::WrapMul => "*%",
            BinOp::Rem => "rem",
            BinOp::Mod => "mod",
        }
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum UnOp {
    Neg,
    Not,
}

#[derive(Debug, Clone)]
pub enum ExprKind {
    Int(String),
    /// A `0x...` / `0b...` bit-pattern literal (R61).
    Bits(u64),
    Bool(bool),
    Decimal(String),
    Str(String),
    Name(Name),
    Index {
        base: Name,
        indices: Vec<Expr>,
    },
    Call {
        callee: Name,
        args: Vec<Expr>,
    },
    /// `a.length` (fixed capacity, compile-time) or `text.size()` (how much is
    /// in use: padded text up to the last non-space). R58.
    /// `context_x.restarts()`: how many times the context has restarted,
    /// starting at 0 (R77).
    Restarts(Name),
    Length {
        base: Box<Expr>,
        used: bool,
    },
    Unary {
        op: UnOp,
        operand: Box<Expr>,
    },
    Binary {
        op: BinOp,
        lhs: Box<Expr>,
        rhs: Box<Expr>,
    },
}

#[derive(Debug, Clone)]
pub struct Expr {
    pub kind: ExprKind,
    pub span: Span,
}

#[derive(Debug, Clone)]
pub enum Init {
    Expr(Expr),
    /// `{ item, item, }`; nested for multi-dimensional arrays.
    List {
        items: Vec<Init>,
        open: Span,
        close: Span,
    },
    /// `{ all value }`
    Fill {
        value: Expr,
        span: Span,
    },
}

impl Init {
    pub fn span(&self) -> Span {
        match self {
            Init::Expr(e) => e.span,
            Init::List { open, close, .. } => open.to(*close),
            Init::Fill { span, .. } => *span,
        }
    }
}

#[derive(Debug, Clone)]
pub struct Decl {
    pub is_const: bool,
    pub name: Name,
    pub dims: Vec<Expr>,
    pub init: Init,
    pub span: Span,
}

/// Parameters are always passed by value and are read-only (R37).
#[derive(Debug, Clone)]
pub struct Param {
    pub name: Name,
    /// Array dimensions (R75): `[]` is any length (known at run time),
    /// `[32]` is exactly 32. Empty for a single value.
    pub dims: Vec<Option<Expr>>,
}

/// `for item in array` on a context's start line (R76).
#[derive(Debug, Clone)]
pub struct ForEach {
    pub item: Name,
    pub array: Expr,
}

#[derive(Debug, Clone)]
pub struct Block {
    pub stmts: Vec<Stmt>,
    pub open: Span,
    pub close: Span,
}

#[derive(Debug, Clone)]
pub struct Branch {
    pub cond: Expr,
    pub body: Block,
}

#[derive(Debug, Clone)]
pub enum StmtKind {
    Decl(Decl),
    Assign {
        target: Expr,
        value: Expr,
    },
    Call(Expr),
    Return(Option<Expr>),
    Leave {
        target: Name,
        cond: Option<Expr>,
    },
    Restart {
        target: Name,
        cond: Option<Expr>,
    },
    /// `start context_x { ... } end context_x`, or with conditional arms:
    /// `start context_x if a { ... } else if b { ... } else { ... } end context_x`.
    /// Arms are checked on every entry, including after `restart`. If no arm
    /// is true and there is no `else`, the context is skipped.
    Context {
        name: Name,
        each: Option<ForEach>,
        arms: Vec<Branch>,
        default: Option<Block>,
        end_name: Name,
    },
}

#[derive(Debug, Clone)]
pub struct Stmt {
    pub kind: StmtKind,
    pub span: Span,
}

#[derive(Debug, Clone)]
pub struct Function {
    /// `None` means a procedure (no result).
    pub result: Option<Name>,
    pub name: Name,
    pub params: Vec<Param>,
    /// Contracts (checked at run time in stage 0; proven later).
    pub requires: Vec<Expr>,
    pub ensures: Vec<Expr>,
    pub body: Block,
    pub span: Span,
}

#[derive(Debug, Clone)]
pub enum Item {
    Decl(Decl),
    Function(Function),
}

#[derive(Debug, Clone, Default)]
pub struct Program {
    pub items: Vec<Item>,
}
