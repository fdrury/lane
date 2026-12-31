//! Abstract syntax tree for the stage 0 subset of Lane.

pub use crate::lexer::Num;
use crate::span::Span;

/// A node of the tree: an expression or a name. Nodes are numbered by
/// `typed::analyse` once lowering is done, and the number is the key of
/// the type table (`typed::Table`): each expression's static type and
/// each name's symbol. Until then it is `NodeId::NONE`, which every pass
/// that builds nodes writes.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Default, PartialOrd, Ord)]
pub struct NodeId(pub u32);

impl NodeId {
    pub const NONE: NodeId = NodeId(0);

    pub fn index(self) -> usize {
        self.0 as usize
    }
}

#[derive(Debug, Clone)]
pub struct Name {
    /// As written in the source.
    pub text: String,
    /// Lowercased. Names are case-insensitive (R28).
    pub norm: String,
    pub span: Span,
    /// The name's node: `typed::Table::symbol` gives what it declares or
    /// refers to.
    pub id: NodeId,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum BinOp {
    Add,
    Sub,
    Mul,
    /// Whole-number division, with the rounding written after it (R104):
    /// `(a / b).round_toward_zero()` is `Div(TowardZero)`. `Div(Exact)` has
    /// no method, which the checker allows only where it proves the
    /// division leaves no remainder (L0717).
    Div(Rounding),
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

    /// `==`, `!=`, `<`, `<=`, `>`, `>=`.
    pub fn is_comparison(self) -> bool {
        matches!(
            self,
            BinOp::Eq | BinOp::Ne | BinOp::Lt | BinOp::Le | BinOp::Gt | BinOp::Ge
        )
    }

    pub fn symbol(self) -> &'static str {
        match self {
            BinOp::Add => "+",
            BinOp::Sub => "-",
            BinOp::Mul => "*",
            BinOp::Div(_) => "/",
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
    /// A whole number, bare or named (`5__metres_i`, LN-1144): see
    /// `lexer::Num`.
    Int(Num),
    /// A `0x...` / `0b...` bit-pattern literal (R61).
    Bits(u64),
    Bool(bool),
    Decimal(Num),
    /// A float literal (R59, R60): `0.5f`, `6.022e+23f` (LN-621), its
    /// digits without `_` or the `f`. It names the float nearest it, ties
    /// to even: the binary64 value (`floats::literal`), or, `single`, the
    /// binary32 value (`floats::literal32`) where the unit checker finds
    /// it in a binary32 place (LN-620), rounded once from its decimal.
    Float {
        digits: Num,
        single: bool,
    },
    Str(String),
    /// A text literal with holes (LN-253): `"Flew {distance__kilometres_i}
    /// km"`. Each hole holds one name or field path, never an expression.
    /// `cap` is the longest text it can give, worked out when compiling
    /// from each hole's range or capacity (`sizes.rs`): `None` when a hole
    /// is text whose length is known only when the program runs. Used as a
    /// value, it is text of `cap` characters, padded with spaces (R21);
    /// written by `write_output` or `write_error`, it is written exactly.
    Holes {
        parts: Vec<HolePart>,
        cap: Option<usize>,
    },
    Name(Name),
    Index {
        base: Name,
        indices: Vec<Expr>,
    },
    Call {
        callee: Name,
        args: Vec<Expr>,
    },
    /// `a.capacity()` (fixed capacity, compile-time) or `text.used()` (how much is
    /// in use: padded text up to the last non-space). R58.
    /// `loop_x.restarts()`: how many times the context has restarted,
    /// starting at 0 (R77).
    Restarts(Name),
    Length {
        base: Box<Expr>,
        used: bool,
    },
    /// The length of dimension `dim` (1 or more) of the array `base`:
    /// `grid__flag.y.capacity()`, and `last` in a later dimension
    /// (`grid__flag[x: first + 3__count_i][y: last]`), written by `dims.rs`. Every
    /// row of a dimension has the same length, so no row is indexed: it is
    /// known even when an earlier dimension is empty (LN-430, LN-433).
    DimLength {
        base: Box<Expr>,
        dim: usize,
        /// The dimension's name as written (`y`), for messages.
        name: String,
    },
    /// An array passed with its dimensions mapped to the parameter's
    /// names (LN-475): `grid__count_i[x is column][y is row]`, written by
    /// `dims.rs` from the named form. Dimension `k` of the value is
    /// dimension `order[k]` of `base`, called `names[k]`; an order other
    /// than `0, 1, ...` is a transpose, a view with its steps swapped,
    /// never a copy natively.
    Transposed {
        base: Box<Expr>,
        order: Vec<usize>,
        names: Vec<Name>,
        /// The array's own name of each, as written before `is`.
        from: Vec<Name>,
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
    /// The `null` literal (R82): assignable only to nullable names.
    Null,
    /// `base.field`: a record's field (R79).
    Field {
        base: Box<Expr>,
        field: Name,
    },
    /// Indexing anything other than a plain name, such as an array field:
    /// `cities.names__character[3__count_i][0]`. (`name[i]` stays `Index`.)
    Element {
        base: Box<Expr>,
        indices: Vec<Expr>,
    },
    /// `receiver.f(args)`, which means `f(receiver, args)` (R85).
    MethodCall {
        receiver: Box<Expr>,
        method: Name,
        args: Vec<Expr>,
    },
    /// `wheel_state { speed__count_i := 0, ... }`: every field, one per line
    /// (R87).
    RecordLit {
        ty: Name,
        fields: Vec<FieldInit>,
        close: Span,
    },
    /// `x is null` or `x is not null` (R94).
    IsNull {
        value: Box<Expr>,
        negated: bool,
    },
    /// `first` inside an index or a view's start (R99): the first
    /// position, 0. Every index is written from an anchor (`first`,
    /// `last`, `x.used()`, or `loop_x.restarts()`), so the source never
    /// shows a bare position.
    First,
    /// `last` inside an index or a view's start (R99): the last position
    /// of the array (or of that dimension), its length minus one. The
    /// parser fills in `length`, the `.capacity()` of what is indexed, so every
    /// engine reads it as `length - 1`; the source shows `last`.
    Last {
        length: Box<Expr>,
    },
    /// `line__text[first + 6__count_i .. first + 12__count_i]` or `line__text[first + 6 ..
    /// last]` (`length` is `None`): a read-only window into an array (R84).
    /// The parser turns the end written into the length (`view_ends`,
    /// LN-010). It is read where it is written and never stored, and
    /// written to only as the place of `:=`. `base` holds any indices
    /// before the first range (a row: `grid[first + 1][first .. first +
    /// 2]`); `start` and `length` are the first range; `rest` the brackets
    /// after it, one per following dimension (`grid[first + 2 .. first +
    /// 4][first + 4 .. first + 8]`, a block; `grid[all][first + 2]`, a
    /// column). Dimensions not written are whole.
    View {
        base: Box<Expr>,
        start: Box<Expr>,
        length: Option<Box<Expr>>,
        rest: Vec<ViewPart>,
    },
    /// `grid__flag[x: first + 3__count_i]`: an index or a view of an array
    /// whose dimensions are named (R56), one part per dimension, as
    /// written. Only the parser makes it: `dims::resolve` checks the names
    /// against the array's and turns it into `Index`, `Element`, or `View`
    /// in declaration order before anything else reads the program, so
    /// the checker, the engines, and native code never see it. A `last`
    /// inside a part is `Last` of `Name("#dimension")` until then.
    Named {
        base: Box<Expr>,
        parts: Vec<NamedPart>,
    },
    /// A unit conversion (R25, R101), never written: the unit checker wraps
    /// a value stored where a unit of the same dimension but another scale
    /// (or, for a reading, another offset) is wanted, replacing the
    /// rounding method written after it, if any. The result is
    /// `(value * num + add) / den`, computed exactly and rounded once in
    /// the direction written; an exact conversion has `den` 1.
    Convert {
        value: Box<Expr>,
        num: i64,
        add: i64,
        den: i64,
        rounding: Rounding,
        /// The units converted from and to, for messages.
        from: String,
        to: String,
        /// A float's change of width (LN-620), done first: to binary32
        /// (rounded to nearest even, the method written, L0898) or to
        /// binary64 (exact). The factor then applies at the new width.
        /// `None`: no change; a float converts at its own width.
        width: Option<crate::floats::Width>,
    },
    /// A run-time range check (R22, R98), never written: `ranges::apply`
    /// wraps a value stored into a ranged whole number when the checker
    /// can't prove it lies in `low..=high`. The value passes through
    /// unchanged; one outside the range stops the program (L1020). `null`
    /// passes. `dest` describes where it is stored, for the message
    /// (`` `floor__count_i` ``, `the result of `f__count_i``).
    ///
    /// With `audit` (`lane run --audit-checks`), the check is one the
    /// ranges proved never fails and left out; the engines evaluate it
    /// anyway, and one that fails is a soundness failure (L1090). `audit`
    /// is the proof. Native code leaves an audited check out.
    ///
    /// `den` is the N of a fixed-point destination's delta 1/N (0 for a
    /// whole number, LN-108): `low`, `high`, and the value are whole
    /// numbers of steps, and the message shows them as decimals.
    RangeCheck {
        value: Box<Expr>,
        low: crate::semantics::Huge,
        high: crate::semantics::Huge,
        dest: String,
        audit: Option<String>,
        den: u64,
    },
    /// A stop with a fixed error, never written: an array operation whose
    /// operands' lengths are known only when the program runs checks them
    /// before its pass (`arrays::lower`) and stops here when they differ
    /// (L1011). It stands for a value it never gives.
    Stop {
        code: &'static str,
        message: String,
    },
}

/// How a conversion (R25) or a whole-number division (R104) rounds.
/// Rounding follows the mathematical value: toward negative infinity
/// (-2.5 becomes -3), toward positive infinity (-2.5 becomes -2), toward
/// zero (-2.5 becomes -2, 2.5 becomes 2), away from zero (-2.5 becomes -3,
/// 2.5 becomes 3), or to the nearest whole number with ties to even (-2.5
/// becomes -2, 3.5 becomes 4).
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Rounding {
    /// No method is written: the checker proved the conversion or the
    /// division never leaves a fraction.
    Exact,
    TowardNegative,
    TowardPositive,
    TowardZero,
    AwayFromZero,
    NearestEven,
}

impl Rounding {
    /// The five methods, in the order messages list them.
    pub const METHODS: [Rounding; 5] = [
        Rounding::TowardNegative,
        Rounding::TowardPositive,
        Rounding::TowardZero,
        Rounding::AwayFromZero,
        Rounding::NearestEven,
    ];

    /// The rounding a method names: `x.round_toward_negative()`,
    /// `.round_toward_positive()`, `.round_toward_zero()`,
    /// `.round_away_from_zero()`, or `.round_nearest_even()`, written after
    /// a value whose conversion can round (R25) or after a division that
    /// can leave a remainder (R104). They are built-in methods, not
    /// keywords. The names from before the five methods (`round_down`,
    /// `round_up`, `round_nearest`) still name their rounding here, so
    /// nothing cascades from them; the checker reports each (L0718).
    pub fn from_method(norm: &str) -> Option<Rounding> {
        match norm {
            "round_toward_negative" => Some(Rounding::TowardNegative),
            "round_toward_positive" => Some(Rounding::TowardPositive),
            "round_toward_zero" => Some(Rounding::TowardZero),
            "round_away_from_zero" => Some(Rounding::AwayFromZero),
            "round_nearest_even" => Some(Rounding::NearestEven),
            _ => Rounding::renamed(norm),
        }
    }

    /// A rounding method's old name (L0718): `round_down` is now
    /// `round_toward_negative`, `round_up` is `round_toward_positive`, and
    /// `round_nearest` is `round_nearest_even`.
    pub fn renamed(norm: &str) -> Option<Rounding> {
        match norm {
            "round_down" => Some(Rounding::TowardNegative),
            "round_up" => Some(Rounding::TowardPositive),
            "round_nearest" => Some(Rounding::NearestEven),
            _ => None,
        }
    }

    /// The method that asks for this rounding (empty for `Exact`).
    pub fn method(self) -> &'static str {
        match self {
            Rounding::Exact => "",
            Rounding::TowardNegative => "round_toward_negative",
            Rounding::TowardPositive => "round_toward_positive",
            Rounding::TowardZero => "round_toward_zero",
            Rounding::AwayFromZero => "round_away_from_zero",
            Rounding::NearestEven => "round_nearest_even",
        }
    }

    /// The other four methods, after the one a message shows first:
    /// `` `.round_toward_positive()`, ..., or `.round_nearest_even()` ``.
    pub fn others_text(shown: Rounding) -> String {
        let names: Vec<String> = Rounding::METHODS
            .iter()
            .filter(|r| **r != shown)
            .map(|r| format!("`.{}()`", r.method()))
            .collect();
        let (last, rest) = names.split_last().expect("four methods");
        format!("{}, or {last}", rest.join(", "))
    }

    /// What the rounding does, for reports.
    pub fn describe(self) -> &'static str {
        match self {
            Rounding::Exact => "exact",
            Rounding::TowardNegative => "rounds toward negative infinity",
            Rounding::TowardPositive => "rounds toward positive infinity",
            Rounding::TowardZero => "rounds toward zero",
            Rounding::AwayFromZero => "rounds away from zero",
            Rounding::NearestEven => "rounds to nearest, ties to even",
        }
    }

    /// `p / d` (`d` not zero), rounded this way. `Exact` truncates, which
    /// is exact wherever the checker's proof holds. The quotient may need
    /// one more bit than its operands (`i64::MIN / -1`); the caller checks
    /// that it fits.
    pub fn divide(self, p: i128, d: i128) -> i128 {
        let (q, r) = (p / d, p % d);
        if r == 0 {
            return q;
        }
        // The exact quotient's sign; the remainder has the dividend's.
        let s = if (r < 0) == (d < 0) { 1 } else { -1 };
        match self {
            Rounding::Exact | Rounding::TowardZero => q,
            Rounding::AwayFromZero => q + s,
            Rounding::TowardNegative if s < 0 => q - 1,
            Rounding::TowardPositive if s > 0 => q + 1,
            Rounding::TowardNegative | Rounding::TowardPositive => q,
            Rounding::NearestEven => {
                // `|r|` against `|d| - |r|`: below half, above half, or a tie.
                let (r, d) = (r.abs(), d.abs());
                let away = match r.cmp(&(d - r)) {
                    std::cmp::Ordering::Less => false,
                    std::cmp::Ordering::Greater => true,
                    std::cmp::Ordering::Equal => q % 2 != 0,
                };
                if away {
                    q + s
                } else {
                    q
                }
            }
        }
    }
}

/// One piece of a text literal with holes (LN-253).
#[derive(Debug, Clone)]
pub enum HolePart {
    /// Characters written as they are (`{{` and `}}` already made braces).
    Text(String),
    /// `{name}` or `{record.field}`: a `Name`, or a `Field` path over one.
    Value(Expr),
    /// `{name:money}` (LN-484): a value shown with a bakery format.
    Formatted(Expr, Box<HoleFormat>),
    /// A fixed-point hole (LN-108), never written: the unit checker marks
    /// a hole whose value is fixed point with the N of its delta 1/N, so
    /// the engines show its exact decimal (`fixed::show`). A fixed-point
    /// value written whole (`write_output(x)`) becomes a literal of this one
    /// hole.
    Fixed(Expr, u64),
}

/// The format a hole names (LN-484), found in the bakery of the file's
/// own project (LN-526, `formats::resolve`).
#[derive(Debug, Clone)]
pub struct HoleFormat {
    /// The format's name, as written after the colon.
    pub name: Name,
    /// The bakery's format, once found.
    pub format: Option<crate::bakery::Format>,
    /// A whole number's conversion to the format's `unit` (`units.rs`):
    /// `(value * num + add) / den`.
    pub convert: Option<(i64, i64, i64)>,
}

impl HolePart {
    /// The holes of a literal's parts, in order.
    pub fn values(parts: &[HolePart]) -> impl Iterator<Item = &Expr> {
        parts.iter().filter_map(|p| match p {
            HolePart::Value(e) | HolePart::Formatted(e, _) | HolePart::Fixed(e, _) => Some(e),
            HolePart::Text(_) => None,
        })
    }

    pub fn values_mut(parts: &mut [HolePart]) -> impl Iterator<Item = &mut Expr> {
        parts.iter_mut().filter_map(|p| match p {
            HolePart::Value(e) | HolePart::Formatted(e, _) | HolePart::Fixed(e, _) => Some(e),
            HolePart::Text(_) => None,
        })
    }

    /// The format a hole names, if any (`None` for text too).
    pub fn format(&self) -> Option<&HoleFormat> {
        match self {
            HolePart::Formatted(_, f) => Some(f),
            _ => None,
        }
    }

    /// The N of each hole's delta 1/N, in order: 0 for a hole that isn't
    /// fixed point.
    pub fn dens(parts: &[HolePart]) -> Vec<u64> {
        parts
            .iter()
            .filter_map(|p| match p {
                HolePart::Value(_) | HolePart::Formatted(..) => Some(0),
                HolePart::Fixed(_, den) => Some(*den),
                HolePart::Text(_) => None,
            })
            .collect()
    }
}

/// One `field := value,` line of a record literal.
#[derive(Debug, Clone)]
pub struct FieldInit {
    pub name: Name,
    pub init: Init,
    pub span: Span,
}

/// A bracket of a view after its first range (R84): an index, which drops
/// that dimension (`grid[all][first + 2__count_i]`, a column), or a range,
/// which keeps it (`grid[first + 2__count_i .. first + 4__count_i][first + 4__count_i .. first + 8__count_i]`, a block).
#[derive(Debug, Clone)]
pub struct ViewPart {
    pub start: Expr,
    /// `None`: an index. `Some(None)`: `for all`. `Some(Some(n))`: `for n`.
    pub length: Option<Option<Expr>>,
}

impl ViewPart {
    pub fn is_range(&self) -> bool {
        self.length.is_some()
    }

    /// The length, for a range with one.
    pub fn count(&self) -> Option<&Expr> {
        self.length.as_ref().and_then(|l| l.as_ref())
    }
}

/// One `name: ...` of a named index or view (R56).
#[derive(Debug, Clone)]
pub struct NamedPart {
    pub name: Name,
    pub kind: NamedKind,
    /// From the name to the end of the part.
    pub span: Span,
}

/// What a named part does to its dimension (R56, R84).
#[derive(Debug, Clone)]
pub enum NamedKind {
    /// `x: first + 3__count_i`: a position, which drops the dimension.
    Index(Expr),
    /// `x: first + 2__count_i for 3__count_i` (`Some`) or `x: first + 2__count_i for all` (`None`): a
    /// range, which keeps it.
    Range(Expr, Option<Expr>),
    /// `x: all`: the whole dimension.
    All(Span),
    /// `x is row`: the whole dimension, called `row` where the array is
    /// passed (LN-475). Only in an argument, and only with other mappings.
    Rename(Name),
}

impl NamedPart {
    /// The expressions the part holds, in order.
    pub fn exprs(&self) -> Vec<&Expr> {
        match &self.kind {
            NamedKind::Index(e) => vec![e],
            NamedKind::Range(s, l) => std::iter::once(s).chain(l.iter()).collect(),
            NamedKind::All(_) | NamedKind::Rename(_) => Vec::new(),
        }
    }

    pub fn exprs_mut(&mut self) -> Vec<&mut Expr> {
        match &mut self.kind {
            NamedKind::Index(e) => vec![e],
            NamedKind::Range(s, l) => std::iter::once(s).chain(l.iter_mut()).collect(),
            NamedKind::All(_) | NamedKind::Rename(_) => Vec::new(),
        }
    }
}

/// The name a `last` inside a named part stands for until `dims::resolve`
/// knows which dimension it belongs to (R56, R99).
pub const DIMENSION_PLACEHOLDER: &str = "#dimension";

#[derive(Debug)]
pub struct Expr {
    pub kind: ExprKind,
    pub span: Span,
    /// The expression's node: `typed::Table::ty` gives its static type.
    pub id: NodeId,
}

/// A chain (`a + b + c`) is a tree leaning left, so cloning or dropping it
/// the usual way recurses once per operator (LN-758): these go down the left
/// side in a loop.
impl Clone for Expr {
    fn clone(&self) -> Expr {
        let ExprKind::Binary { .. } = &self.kind else {
            return Expr {
                kind: self.kind.clone(),
                span: self.span,
                id: self.id,
            };
        };
        let mut nodes = Vec::new();
        let mut cur = self;
        while let ExprKind::Binary { lhs, .. } = &cur.kind {
            nodes.push(cur);
            cur = lhs;
        }
        let mut done = cur.clone();
        while let Some(node) = nodes.pop() {
            let ExprKind::Binary { op, rhs, .. } = &node.kind else {
                unreachable!();
            };
            done = Expr {
                kind: ExprKind::Binary {
                    op: *op,
                    lhs: Box::new(done),
                    rhs: rhs.clone(),
                },
                span: node.span,
                id: node.id,
            };
        }
        done
    }
}

impl Drop for Expr {
    fn drop(&mut self) {
        let ExprKind::Binary { lhs, .. } = &mut self.kind else {
            return;
        };
        if !matches!(lhs.kind, ExprKind::Binary { .. }) {
            return;
        }
        let span = self.span;
        let mut cur = std::mem::replace(lhs, Box::new(Expr::new(ExprKind::Null, span)));
        while let ExprKind::Binary { lhs, .. } = &mut cur.kind {
            if !matches!(lhs.kind, ExprKind::Binary { .. }) {
                break;
            }
            let below = std::mem::replace(lhs, Box::new(Expr::new(ExprKind::Null, span)));
            cur = below;
        }
    }
}

impl Expr {
    /// A chain of one operator (`a + b + c`) is a tree leaning left, as
    /// deep as it is long, and a pass that recurses once per operator needs
    /// a stack as long as the chain (LN-758, LN-474). A pass reads a chain
    /// with this instead: the leftmost operand, then the chain's nodes, the
    /// bottom one first and `self` last. A node that is not a binary
    /// operator is its own operand, with no nodes.
    pub fn chain(&self) -> (&Expr, Vec<&Expr>) {
        let mut nodes = Vec::new();
        let mut cur = self;
        while let ExprKind::Binary { op, lhs, .. } = &cur.kind {
            nodes.push(cur);
            if !matches!(&lhs.kind, ExprKind::Binary { op: o, .. } if o == op) {
                nodes.reverse();
                return (lhs, nodes);
            }
            cur = lhs;
        }
        (self, nodes)
    }

    /// The operands of a chain, left to right: for a pass that only visits
    /// each in turn (see `chain`).
    pub fn operands(&self) -> Vec<&Expr> {
        let (base, nodes) = self.chain();
        let mut out = vec![base];
        for n in nodes {
            if let ExprKind::Binary { rhs, .. } = &n.kind {
                out.push(rhs);
            }
        }
        out
    }

    /// `chain` for a pass that changes the tree: `f` is called on the
    /// leftmost operand (with `true`), then on each node of the chain, the
    /// bottom one first and `self` last (with `false`), each with its left
    /// side in place and already done. The nodes keep their allocations, so
    /// a pass that keys on a node's address still finds it.
    pub fn chain_mut(&mut self, mut f: impl FnMut(&mut Expr, bool)) {
        let top_op = match &self.kind {
            ExprKind::Binary { op, .. } => *op,
            _ => return f(self, true),
        };
        let same = |e: &Expr| matches!(&e.kind, ExprKind::Binary { op, .. } if *op == top_op);
        let mut spine: Vec<Box<Expr>> = Vec::new();
        let mut next = Self::take_left(self);
        while same(&next) {
            let below = Self::take_left(&mut next);
            spine.push(next);
            next = below;
        }
        f(&mut next, true);
        let mut done = next;
        while let Some(mut node) = spine.pop() {
            Self::put_left(&mut node, done);
            f(&mut node, false);
            done = node;
        }
        Self::put_left(self, done);
        f(self, false);
    }

    /// The left side of a binary node, leaving a placeholder.
    fn take_left(node: &mut Expr) -> Box<Expr> {
        let span = node.span;
        match &mut node.kind {
            ExprKind::Binary { lhs, .. } => {
                std::mem::replace(lhs, Box::new(Expr::new(ExprKind::Null, span)))
            }
            _ => unreachable!("only a binary node has a left side"),
        }
    }

    fn put_left(node: &mut Expr, left: Box<Expr>) {
        if let ExprKind::Binary { lhs, .. } = &mut node.kind {
            *lhs = left;
        }
    }

    /// Whether the value is a position held in a name, a field, an
    /// element, or a call whose name says `index` (LN-1013): an anchor of
    /// its own, as `first` and `last` are (R99).
    pub fn is_index_value(&self) -> bool {
        match &self.kind {
            ExprKind::Name(n) | ExprKind::Field { field: n, .. } => {
                crate::names::is_index_name(&n.norm)
            }
            ExprKind::Index { base: n, .. } | ExprKind::Call { callee: n, .. } => {
                crate::names::is_index_name(&n.norm)
            }
            ExprKind::MethodCall { method, .. } => crate::names::is_index_name(&method.norm),
            ExprKind::Element { base, .. } => base.is_index_value(),
            _ => false,
        }
    }

    /// A new node, not numbered yet.
    pub fn new(kind: ExprKind, span: Span) -> Expr {
        Expr {
            kind,
            span,
            id: NodeId::NONE,
        }
    }
}

#[derive(Debug, Clone)]
pub enum Init {
    Expr(Expr),
    /// `{ item, item, }`; nested for multi-dimensional arrays. For an
    /// array indexed by a choice (R102), each item names its member,
    /// `{ NORTH__HEADING := EAST__HEADING, ... }`, and `keys` holds the
    /// members as written (empty for a plain list). After checking, the
    /// items are put in member order and `keys` is emptied
    /// (`check::lower_choice_arrays`), so the engines see a plain list.
    List {
        items: Vec<Init>,
        keys: Vec<Name>,
        open: Span,
        close: Span,
    },
    /// `{ all := value }`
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

/// The range a whole number declares (R22, R98), written after its name
/// and any array sizes: `range LOW .. HIGH` with constant bounds, or
/// `range ?`, which asks the compiler to calculate it (local variables
/// only). For an array it is each element's range; for a collection, the
/// range of every whole number it holds. `wrapping` after the bounds
/// (LN-028) makes it a wrapping range, a circle of `high - low + 1`
/// values whose arithmetic is written `+%`, `-%`, `*%` (`wrapping.rs`).
#[derive(Debug, Clone)]
#[allow(clippy::large_enum_variant)] // one per declaration; boxing buys nothing
pub enum RangeSpec {
    Bounds {
        low: Expr,
        high: Expr,
        span: Span,
        /// The word `wrapping`, if written (LN-028).
        wrapping: Option<Span>,
        /// A bounded fraction's `denominator D` (LN-066), if written.
        denominator: Option<Box<Expr>>,
    },
    Calculated {
        span: Span,
    },
}

impl RangeSpec {
    pub fn span(&self) -> Span {
        match self {
            RangeSpec::Bounds { span, .. } | RangeSpec::Calculated { span } => *span,
        }
    }
}

/// A fixed-point value's delta (LN-108), the step between its values:
/// `delta 0.01` or `delta 1/256`, after its range (a constant's after its
/// name and sizes, since a constant takes no range). The value is a stored
/// whole number times the delta; `fixed::den` gives the N of its 1/N, and
/// the unit checker reports one that isn't a delta (L0304).
#[derive(Debug, Clone)]
pub struct Delta {
    pub value: Expr,
    pub span: Span,
}

/// A set's sort order (R103), after its name and capacity:
/// `order (count__count_i descending, letter__character ascending)` for a
/// set of records (every field once, each with a direction), or
/// `order (descending)` for a set of single values.
#[derive(Debug, Clone)]
pub struct OrderSpec {
    pub keys: Vec<OrderKey>,
    pub span: Span,
}

#[derive(Debug, Clone)]
pub struct OrderKey {
    /// The record field, or `None` for the item itself (a set of single
    /// values).
    pub field: Option<Name>,
    /// `Some(true)` for `descending`, `Some(false)` for `ascending`; `None`
    /// if the direction is missing (an error the checker reports).
    pub descending: Option<bool>,
    pub span: Span,
}

impl OrderSpec {
    /// The order as one canonical text, independent of how names are
    /// capitalized: `count__count_i descending, letter__character
    /// ascending`, or `descending`. Two sets have the same order exactly
    /// when these are equal.
    pub fn canonical(&self) -> String {
        self.keys
            .iter()
            .map(|k| {
                let dir = match k.descending {
                    Some(true) => "descending",
                    Some(false) => "ascending",
                    None => "?",
                };
                match &k.field {
                    Some(f) => format!("{} {dir}", f.norm),
                    None => dir.to_string(),
                }
            })
            .collect::<Vec<_>>()
            .join(", ")
    }

    /// The canonical text of an optional order (`None`: the default).
    pub fn text(order: &Option<OrderSpec>) -> Option<String> {
        order.as_ref().map(OrderSpec::canonical)
    }
}

#[derive(Debug, Clone)]
pub struct Decl {
    pub is_const: bool,
    pub name: Name,
    /// Sizes, one per dimension. A dimension may name a choice
    /// (`[heading]`, R102); after checking it is replaced by the number of
    /// members.
    pub dims: Vec<Expr>,
    /// The dimensions' names, in declaration order (R56): `grid__flag[x:
    /// 140, y: 140]` names `x` and `y`. Empty for a single value and for a
    /// one-dimensional array, whose one dimension has no name.
    pub names: Vec<Name>,
    /// `range LOW .. HIGH` or `range ?` (R22, R98).
    pub range: Option<RangeSpec>,
    /// A fixed-point value's `delta 0.01` (LN-108).
    pub delta: Option<Delta>,
    /// A set's `order (...)` (R103).
    pub order: Option<OrderSpec>,
    /// The starting value; `None` for a variable declared with no value
    /// (`variable space__count_i_n;`, R112), which the checker proves is
    /// assigned before anything reads it (`definite.rs`). Before the
    /// engines run, `definite::lower` gives such a variable a starting
    /// value of its type that is never read, and sets `no_value`.
    pub init: Option<Init>,
    /// Declared with no value (R112): the native back end reserves its
    /// storage without writing it.
    pub no_value: bool,
    /// A constant written without a size whose value is a view (LN-1103,
    /// set by `sizes.rs`): it holds the view for the rest of its block, a
    /// snapshot of it, its lengths evaluated once. `dims` holds one size
    /// per dimension the view keeps: a constant where the length is known
    /// when compiling, otherwise a placeholder (`Expr::view_length`) that
    /// no pass evaluates, as a parameter's `[]` has no size.
    pub holds_view: bool,
    /// A local the shape of an array parameter, `[same as xs__count_i]`
    /// (LN-058), set by `same_as::lower`: it holds a copy of the
    /// parameter (`holds_view`, its lengths the parameter's), in storage
    /// of this many elements, the most the routine's `-- requires` lets
    /// the parameter hold.
    pub copy_room: Option<u64>,
    pub span: Span,
}

/// The name of the placeholder size of a dimension whose length a view
/// gives only when the program runs (LN-1103). It can't be written.
pub const VIEW_LENGTH: &str = "#view";

impl Expr {
    /// The placeholder size of a dimension a constant's view gives when
    /// the program runs (LN-1103).
    pub fn view_length(span: Span) -> Expr {
        Expr {
            kind: ExprKind::Name(Name {
                text: VIEW_LENGTH.to_string(),
                norm: VIEW_LENGTH.to_string(),
                span,
                id: NodeId::NONE,
            }),
            span,
            id: NodeId::NONE,
        }
    }

    /// Is this the placeholder size of `Expr::view_length`?
    pub fn is_view_length(&self) -> bool {
        matches!(&self.kind, ExprKind::Name(n) if n.norm == VIEW_LENGTH)
    }
}

impl Decl {
    /// Does it hold a view whose lengths are known only when the program
    /// runs, some or all of them (LN-1103)?
    pub fn view_lengths_unknown(&self) -> bool {
        self.holds_view && self.dims.iter().any(Expr::is_view_length)
    }

    /// The starting value, for the engines: every declaration has one
    /// after `definite::lower`.
    pub fn value(&self) -> &Init {
        self.init
            .as_ref()
            .expect("a variable with no value is given one by definite::lower")
    }
}

/// Parameters are always passed by value and are read-only (R37).
#[derive(Debug, Clone)]
pub struct Param {
    pub name: Name,
    /// Array dimensions (R75): `[]` is any length (known at run time),
    /// `[32]` is exactly 32. Empty for a single value.
    pub dims: Vec<Option<Expr>>,
    /// The dimensions' names (R56): `grid__flag[x:][y:]`. Empty for one
    /// dimension or none. An argument names the same dimensions, in order.
    pub names: Vec<Name>,
    /// A whole number's declared range (R22): `x__count_i range 0 .. 100__count_i`.
    pub range: Option<RangeSpec>,
    /// A fixed-point parameter's `delta 0.01` (LN-108).
    pub delta: Option<Delta>,
    /// A set parameter's `order (...)` (R103): part of its type.
    pub order: Option<OrderSpec>,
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
    /// Its proof lines (LN-206): a loop's `-- decreases` and
    /// `-- invariant` first in its block, and a declaration's
    /// `-- invariant` (its predicate, LN-546) right after it.
    pub proofs: Vec<Proof>,
}

impl Block {
    /// A loop's proof lines, first in its block.
    pub fn loop_proofs(&self) -> impl Iterator<Item = &Proof> {
        self.proofs.iter().filter(|p| p.of.is_none())
    }

    /// The predicates of the variable `d` declares (LN-546), which follow
    /// its declaration.
    pub fn predicates_of<'a>(&'a self, d: &'a Decl) -> impl Iterator<Item = &'a Proof> {
        self.proofs
            .iter()
            .filter(move |p| p.of.as_ref().is_some_and(|n| n.norm == d.name.norm))
    }
}

impl Function {
    /// The expressions of the proof lines after the signature that name
    /// only parameters and constants: `-- requires`, the recursion's
    /// measure, and its depth.
    pub fn entry_proofs(&self) -> impl Iterator<Item = &Expr> {
        self.requires
            .iter()
            .chain(self.decreases.iter())
            .chain(self.recursion.iter())
    }
}

/// What a proof line in a block says (LN-206).
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum ProofKind {
    /// `-- decreases e;`: a loop's measure, at least 0 on each pass and
    /// smaller at each `restart` (LN-012).
    Decreases,
    /// `-- invariant c;`: true each time the loop's block starts, or,
    /// after a declaration, each time the value is read (LN-546).
    Invariant,
}

/// A proof line in a block: `-- decreases e;` or `-- invariant c;`.
#[derive(Debug, Clone)]
pub struct Proof {
    pub kind: ProofKind,
    pub expr: Expr,
    /// The whole line, from `--` to `;`.
    pub span: Span,
    /// For a declaration's predicate, the name it follows; `None` for a
    /// loop's line.
    pub of: Option<Name>,
}

/// One side of a `-- derives` line (LN-543): a result, a parameter, or
/// one field of either (`brake__brake_state.force__newtons_i`).
#[derive(Debug, Clone)]
pub struct ProofPath {
    pub base: Name,
    pub field: Option<Name>,
}

impl ProofPath {
    pub fn show(&self) -> String {
        match &self.field {
            Some(f) => format!("{}.{}", self.base.text, f.text),
            None => self.base.text.clone(),
        }
    }

    pub fn span(&self) -> Span {
        match &self.field {
            Some(f) => self.base.span.to(f.span),
            None => self.base.span,
        }
    }
}

/// `-- derives x from (a, b);` (LN-543, SPARK 2005's form): the inputs
/// the output may be computed from, by data or by control. No inputs is
/// `from (void)`.
#[derive(Debug, Clone)]
pub struct Derives {
    pub output: ProofPath,
    pub inputs: Vec<ProofPath>,
    pub span: Span,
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
    /// `grid := { all := 0 };` or `row := { 1__count_i, 2__count_i, 3__count_i, };`: a whole array (a
    /// variable, a record's array field, or a row) assigned in the form a
    /// declaration uses (R113). `init` is a fill or a list, never a plain
    /// expression (that is `Assign`).
    AssignList {
        target: Expr,
        init: Init,
    },
    Call(Expr),
    /// `return;`, `return value;`, or a guard with a trailing condition:
    /// `return null if x__count_i_n is null;` (R91), after which `x` is
    /// known present.
    Return {
        value: Option<Expr>,
        cond: Option<Expr>,
    },
    Leave {
        target: Name,
        cond: Option<Expr>,
    },
    Restart {
        target: Name,
        cond: Option<Expr>,
    },
    /// `start context_x { ... } end context_x;`, or with conditional arms:
    /// `start context_x if a { ... } else if b { ... } else { ... } end context_x;`.
    /// Arms are checked on every entry, including after `restart`. If no arm
    /// is true and there is no `else`, the context is skipped.
    Context {
        name: Name,
        each: Option<ForEach>,
        arms: Vec<Branch>,
        default: Option<Block>,
        end_name: Name,
    },
    /// `start context_x on value { A { ... } B, C { ... } } end context_x;`
    /// (R81): exactly one branch per choice member, or `null` and
    /// `not null` for a nullable value. `restart` re-evaluates the value.
    On {
        name: Name,
        value: Expr,
        branches: Vec<OnBranch>,
        end_name: Name,
    },
    /// `null := f(args);` deliberately ignores a function's result.
    Discard(Expr),
}

#[derive(Debug, Clone)]
pub struct OnBranch {
    pub labels: Vec<OnLabel>,
    pub body: Block,
}

#[derive(Debug, Clone)]
pub enum OnLabel {
    /// A choice member, e.g. `AND__GATE`.
    Member(Name),
    Null(Span),
    NotNull(Span),
}

impl OnLabel {
    pub fn span(&self) -> Span {
        match self {
            OnLabel::Member(n) => n.span,
            OnLabel::Null(s) | OnLabel::NotNull(s) => *s,
        }
    }
}

#[derive(Debug, Clone)]
pub struct Stmt {
    pub kind: StmtKind,
    pub span: Span,
}

#[derive(Debug, Clone)]
pub struct Function {
    /// A procedure (R37): it may have effects. A function is pure.
    pub is_procedure: bool,
    /// The result's name, which is the function's or procedure's own name
    /// (R66); `None` for a procedure with no result (its name has no unit).
    pub result: Option<Name>,
    pub name: Name,
    pub params: Vec<Param>,
    /// A whole-number result's range, after the parameter list (R22):
    /// `function lights__count_i(grid__flag[][]) range 0 .. 1_000_000__count_i`.
    pub result_range: Option<RangeSpec>,
    /// A fixed-point result's `delta 0.01` (LN-108), after its range.
    pub result_delta: Option<Delta>,
    /// A set result's `order (...)` (R103), after the parameter list.
    pub result_order: Option<OrderSpec>,
    /// Contracts, the proof lines `-- requires` and `-- ensures` after the
    /// signature (LN-206): checked when a development build runs; a
    /// `-- requires` is proved at each call by the ranges (`ranges.rs`).
    pub requires: Vec<Expr>,
    pub ensures: Vec<Expr>,
    /// `-- decreases e;` after the signature: a recursion's measure
    /// (LN-550), or a list of them compared in order,
    /// `-- decreases m__count_i, n__count_i;` (LN-773): each recursive
    /// call makes the first smaller, or keeps it and makes the next
    /// smaller, and so on. Empty when there is no such line.
    pub decreases: Vec<Expr>,
    /// `-- recursion <= N;` (LN-550): the cycle's depth.
    pub recursion: Option<Expr>,
    /// `-- derives x from (a, b);` lines (LN-543), checked against the
    /// flow the compiler derives (`flow.rs`).
    pub derives: Vec<Derives>,
    pub body: Block,
    pub span: Span,
    /// The sizes of an array result known when compiling, worked out from
    /// its `return`s (`sizes.rs`, R109), so a constant takes its size from
    /// a call. `None` for a single value or a size known only when the
    /// program runs. Imported functions carry theirs from their module.
    pub result_dims: Option<Vec<Expr>>,
    /// The names of a multi-dimensional result's dimensions (R56), from
    /// its `return`s (`dims.rs`); empty otherwise. Imported functions
    /// carry theirs from their module.
    pub result_names: Vec<Name>,
    /// Written by the compiler, not the programmer: a function `encoded`
    /// or `decoded` calls (`bitpack.rs`), every token at the call's span.
    /// Holds what a failed precondition says, for the call's line.
    pub generated: Option<String>,
    /// For a function as an importer sees it (LN-862): the functions of
    /// its module that its contracts call, and that their `-- ensures`
    /// call in turn, each with its signature and `-- ensures` only (no
    /// body, the module's constants folded, `ranges::fold_signatures`), so
    /// the importer's prover reads them at those calls whether it imports
    /// them or not. Empty otherwise.
    pub contract_fns: Vec<Function>,
}

/// A field of a record: a value name, with constant array sizes.
#[derive(Debug, Clone)]
pub struct FieldDecl {
    pub name: Name,
    pub dims: Vec<Expr>,
    /// The dimensions' names (R56), as a declaration's.
    pub names: Vec<Name>,
    /// A whole number's range (R22): `speed__count_i range 0 .. 300__count_i;`.
    pub range: Option<RangeSpec>,
    /// A fixed-point field's `delta 0.01` (LN-108).
    pub delta: Option<Delta>,
    pub span: Span,
}

/// `record wheel_state { speed__count_i; ... }`, declared in a recipe (R79).
#[derive(Debug, Clone)]
pub struct RecordDecl {
    pub name: Name,
    pub fields: Vec<FieldDecl>,
    /// The recipe file it came from (`None` if written in a `.lane` file,
    /// which is an error).
    pub file: Option<String>,
    pub span: Span,
}

/// `choice gate { AND__GATE, OR__GATE, }`, declared in a recipe (R80).
/// Members are numbered in order.
#[derive(Debug, Clone)]
pub struct ChoiceDecl {
    pub name: Name,
    pub members: Vec<Name>,
    /// `ordered choice ...` (LN-300): its members compare by their order
    /// with `<`, `<=`, `>`, `>=`, `minimum` and `maximum`.
    pub ordered: bool,
    pub file: Option<String>,
    pub span: Span,
}

/// An encoding, declared in a recipe (R80, R122, LN-301): what a Lane
/// value is at one boundary, apart from its type.
///
/// Of a choice: each member's outside value, and in a bit encoding the
/// codes that mean `null`:
/// `encoding head_status exit_code { SUCCESS__HEAD_STATUS := 0, }`.
/// The boundary `exit_code` is the process's exit status, read when the
/// start gives a member of the choice.
///
/// Of a record: a bit layout (LN-207, LN-273 to LN-279). The frame's shape,
/// byte order, and bit numbering, then where each field's bits are:
/// `encoding wheel_speed chassis_can { byte[8],
/// LEAST_SIGNIFICANT_FIRST__BYTE_ORDER,
/// ZERO_IS_LEAST_SIGNIFICANT__BIT_NUMBERING,
/// speed__sixteenth_kilometres_per_hour_i := bits[first + 3 .. first + 14],
/// unused := bits[first + 15 .. last], }`. `bitpack.rs` checks it and
/// writes the functions that `encoded` and `decoded` call.
#[derive(Debug, Clone)]
pub struct EncodingDecl {
    /// The boundary: `exit_code`, `chassis_can`.
    pub target: Name,
    /// The choice or record it encodes.
    pub of: Name,
    /// Each choice member with its value, as written: `NAME := 0,`.
    pub members: Vec<EncodedMember>,
    /// The codes that decode to `null`: `null := 3__count_i,`.
    pub nulls: Vec<EncodedNull>,
    /// The lines about the whole frame, in the order written: its shape
    /// (`byte[8]`), byte order, and bit numbering.
    pub frame: Vec<FrameWord>,
    /// Each field's place, and each run of reserved bits, in the order
    /// written.
    pub fields: Vec<PlacedField>,
    pub file: Option<String>,
    pub span: Span,
}

/// `PARK__GEAR_STATE := 0b00,` (a raw code) or `SUCCESS__HEAD_STATUS :=
/// 0,` (an exit code) in an encoding.
#[derive(Debug, Clone)]
pub struct EncodedMember {
    pub name: Name,
    /// The value, a whole number written in the recipe (recipes have no
    /// constants), or `None` when it doesn't fit 128 bits.
    pub value: Option<i128>,
    pub value_span: Span,
    /// Whether it is written in decimal, which only an exit code is
    /// (LN-985); otherwise in binary or hex.
    pub decimal: bool,
}

/// `null := 0b11,` in a choice's encoding: a raw code that decodes to
/// `null` (LN-276).
#[derive(Debug, Clone)]
pub struct EncodedNull {
    pub span: Span,
    pub value: Option<i128>,
    pub value_span: Span,
    /// Whether it is written in decimal (LN-985).
    pub decimal: bool,
}

/// A line of a bit encoding that is one word, perhaps with a size:
/// `byte[8],`, `LEAST_SIGNIFICANT_FIRST__BYTE_ORDER,`.
#[derive(Debug, Clone)]
pub struct FrameWord {
    pub name: Name,
    /// The size in brackets as written (`None` inside when it doesn't fit
    /// 128 bits), and where.
    pub size: Option<(Option<i128>, Span)>,
}

/// `speed__sixteenth_kilometres_per_hour_i := bits[first + 3 .. first + 14],` or
/// `unused := bits[first + 15 .. last],` in a record's bit encoding.
#[derive(Debug, Clone)]
pub struct PlacedField {
    /// The record's field, or `None` for reserved bits (LN-278).
    pub name: Option<Name>,
    pub place: BitPlace,
    /// A signedness written after the place: `TWOS_COMPLEMENT__SIGNEDNESS`.
    pub signedness: Option<Name>,
    /// `offset 1` or `offset -40`: the value a raw 0 stands for (a bias,
    /// LN-277), and where it is written.
    pub offset: Option<(Option<i128>, Span)>,
    /// The whole line.
    pub span: Span,
}

/// `bits[first + 3 .. first + 14]`, `bits[last]`, `bits[first + 15 .. last]`: a
/// run of positions in the frame, from an anchor (R99).
#[derive(Debug, Clone)]
pub struct BitPlace {
    /// Counted from `last` rather than `first`.
    pub from_last: bool,
    /// The count added to the anchor: 0 when none is written, negative
    /// after `-`. A number too long for 128 bits reads as the largest.
    pub plus: i128,
    /// The run's last bit (LN-010), counted from `last` (`true`) or
    /// `first`, plus a count: `None` for a run of one bit, `Some((true,
    /// 0))` for `.. last`, `Some((false, 14))` for `.. first + 14`.
    pub end: Option<(bool, i128)>,
    pub span: Span,
}

/// `type wire_name is text[2];`, declared in a recipe (R95): a value whose
/// unit is `wire_name` is text of exactly that many characters.
#[derive(Debug, Clone)]
pub struct TextTypeDecl {
    pub name: Name,
    /// The type it is made from; only `text` for now.
    pub base: Name,
    pub size: Expr,
    pub file: Option<String>,
    pub span: Span,
}

/// `unit metres;` (a base unit, its own dimension),
/// `unit metres_per_second is metres / seconds;` (a compound unit),
/// `unit feet equals 381/1_250 * metres;` (a scaled unit, R25), or
/// `unit celsius is reading of kelvin offset 27_315/100;` (a reading scale,
/// R101), declared in a recipe (R96).
#[derive(Debug, Clone)]
pub struct UnitDecl {
    pub name: Name,
    /// For a compound or scaled unit: declared units joined by `*` and `/`.
    pub definition: Option<Expr>,
    /// For a scaled unit (`equals`): the exact factor before the units
    /// (`381/1_250`, `1_000`, `0.304_8`).
    pub factor: Option<Expr>,
    /// For a reading scale (`is reading of kelvin`): its difference unit.
    pub reading_of: Option<Name>,
    /// A reading scale's offset (`offset 27_315/100`): where the reading's
    /// zero is, in its difference unit. Absent is 0.
    pub offset: Option<Expr>,
    /// `float 32` or `float 64` before the `;` (LN-620): the width of
    /// every float in this unit, binary64 if not written. The checker
    /// allows only 32 and 64 (L0711).
    pub float_bits: Option<(u64, Span)>,
    pub file: Option<String>,
    pub span: Span,
}

/// One member of an outcome: `WIRE__PARSED_LINE gives instruction__instruction,`
/// carries one payload value; `DATA__READ_RESULT gives (data__byte[65_536],
/// size__count_i range 1__count_i .. 65_536__count_i),` carries two; `MALFORMED__PARSED_LINE,`
/// carries none (R38).
#[derive(Debug, Clone)]
pub struct OutcomeMember {
    pub name: Name,
    /// The payloads, in order: each read as a field of the outcome value
    /// inside the member's `on` branch (`line__parsed_line.instruction__instruction`).
    pub payloads: Vec<Payload>,
}

/// A payload of an outcome member: a name, constant array sizes, and a
/// whole number's range (R22), as a record field has.
#[derive(Debug, Clone)]
pub struct Payload {
    pub name: Name,
    pub dims: Vec<Expr>,
    /// The dimensions' names (R56), as a declaration's.
    pub names: Vec<Name>,
    pub range: Option<RangeSpec>,
    /// A fixed-point payload's `delta 0.01` (LN-108).
    pub delta: Option<Delta>,
}

/// `outcome parsed_line { WIRE__PARSED_LINE gives instruction__instruction,
/// MALFORMED__PARSED_LINE, }`, declared in a recipe (R38): a choice whose
/// members may carry a value. It is handled only with `on`, and a payload
/// is readable only inside its member's branch. After checking, it is
/// lowered to a record and a choice (`outcomes.rs`), so the engines and the
/// native back end never see it.
#[derive(Debug, Clone)]
pub struct OutcomeDecl {
    pub name: Name,
    pub members: Vec<OutcomeMember>,
    pub file: Option<String>,
    pub span: Span,
}

#[derive(Debug, Clone)]
pub enum Item {
    Decl(Decl),
    Function(Function),
    Record(RecordDecl),
    Choice(ChoiceDecl),
    TextType(TextTypeDecl),
    Unit(UnitDecl),
    Outcome(OutcomeDecl),
    Encoding(EncodingDecl),
}

/// Where an import comes from: `local` (a module of this project, under the
/// folder holding `lane.bakery`) or `lib` (a library the bakery pins; not
/// supported yet).
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum UseKind {
    Local,
    Lib,
}

/// `use local common::parsing { line_length__count_i, digit_value__count_i };`
/// (R26): every imported item is listed. `use` lines come first in a file.
#[derive(Debug, Clone)]
pub struct Use {
    pub kind: UseKind,
    /// The module's path from the project root: `common::parsing` is
    /// `common/parsing.lane` and `common/parsing.liner`.
    pub path: Vec<Name>,
    pub items: Vec<Name>,
    /// Each item's new name in this file, `{ text_width__count_i as
    /// width__count_i }` (R119, LN-668), or `None`: one per item.
    pub aliases: Vec<Option<Name>>,
    pub span: Span,
}

impl Use {
    /// The module's key in the loader, `common.parsing` for the path
    /// `common::parsing` (`project::shown` gives the path as written).
    pub fn module(&self) -> String {
        self.path
            .iter()
            .map(|n| n.norm.as_str())
            .collect::<Vec<_>>()
            .join(".")
    }
}

#[derive(Debug, Clone, Default)]
pub struct Program {
    /// The file's `use` lines (R26).
    pub uses: Vec<Use>,
    pub items: Vec<Item>,
    /// The public functions, procedures, and constants this program imports
    /// from its modules, already checked there (R43). The checker and the
    /// unit checker read their signatures and never check them again; the
    /// loader then merges every module's items into `items` to run them.
    pub imported: Vec<Imported>,
    /// The ranges of this program's whole numbers and its run-time range
    /// checks, for `lane ranges` (R22, R98).
    pub ranges: crate::ranges::Report,
    /// Every name's symbol and every expression's static type, by node
    /// (`typed::analyse`), for the program as the engines see it.
    pub typed: crate::typed::Table,
    /// For a module's body: its public functions and procedures, which
    /// callers outside it may call (R43). `None` for a program, whose every
    /// call is its own.
    pub public: Option<std::collections::HashSet<String>>,
    /// The routines of the program's modules that their `.liner`s make
    /// public, by their final names: a proven build needs a `-- derives`
    /// line on each it compiles (LN-544, L0916).
    pub public_routines: std::collections::HashSet<String>,
    /// Lowered for a proven build (`--proven`, R115): the proof lines get
    /// no code, since each is proved instead (LN-150, LN-542); a
    /// development build checks each one when it runs.
    pub proven: bool,
    /// The clock unit of the program with tasks being built (LN-509):
    /// what `release_time()` and `clock_time()` give.
    pub clock: Option<String>,
    /// The members of its `task_part` choice, sorted (LN-1301): one per
    /// task, interrupt, health step, and channel, named from the bakery.
    pub task_parts: Vec<String>,
    /// For a test program (LN-1265), its own file: only that file's
    /// routines call the scenario built-ins.
    pub test_file: Option<u16>,
    /// The devices of the program with tasks being built, as its bakery
    /// wires them (LN-561): what `read_device` and `write_device` become
    /// (`devices/expand.rs`).
    pub devices: Vec<crate::devices::wire::Wired>,
    /// The expression `lane debug` evaluates (LN-1591), where it stands:
    /// the value of the one `null := e;` it puts in the routine it makes
    /// up. That value is shown, not discarded, so it may be any
    /// expression; it is checked as a function's body is (R37), so it
    /// calls no procedure and changes nothing outside the program.
    pub evaluate: Option<Span>,
    /// Its unit and its delta's N (0 if not fixed point), as the unit
    /// checker found them (`units::apply`).
    pub evaluated: Option<(String, u64)>,
    /// The program's name and its project's version, from the bakery, for
    /// a declared command's messages, `--help`, and `--version` (LN-198).
    pub command_program: Option<crate::command::About>,
    /// The `range ?` locals (their names' spans) whose calculated range
    /// passes what they hold (LN-1753, LN-1940), with the narrowest width
    /// that holds it: they hold that many bits, and the calculations
    /// stored into them are done in as many (LN-1572). Found by
    /// the ranges (`ranges::Report::widen`), then the program is checked
    /// again from the start with them (`check_parsed_in`).
    pub wide_calculated: std::collections::HashMap<Span, crate::types::Width>,
}

/// An item imported from a module, with the module's path for messages.
#[derive(Debug, Clone)]
pub struct Imported {
    /// `common.parsing`.
    pub module: String,
    pub item: Item,
}
