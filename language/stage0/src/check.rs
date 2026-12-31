//! Semantic checks for stage 0: names, scopes, control flow, arrays, calls,
//! records, choices, outcomes, nullable values, and imported signatures.
//! Units are checked in `units.rs`;
//! proofs are not checked yet.
//!
//! Types come from names (R1, R3): a value whose unit (after `__`) is a
//! record or choice from a recipe holds that record or choice, and a unit
//! that ends in `_n`, after everything else (`_i_n`, `flag_n`), is
//! nullable (R82, LN-005). Any other value is a single value (`kind::Scalar`): a
//! whole number, a flag, a character, a bit pattern, or a byte, with the
//! type its unit or literal gives (`types.rs`). This checker works on the
//! program as written, before lowering; the type table of the lowered
//! program (`typed.rs`) has every expression's type, and the type errors
//! of single values are reported from it (`scalars.rs`).
//!
//! Nullable values: a nullable value may be used only where it is known to
//! be present. The analysis is deliberately simple (see `lane explain
//! L0815`): a value is known present inside the `not null` branch of an
//! `on` over it, inside a context arm whose condition proves
//! `x is not null` (through `and`, or through earlier arms that tested
//! `x is null`), and on the right of `x is not null and ...`. A proof covers
//! a variable or a field path (`route.best__cost_i_n`), never an array
//! element or a call. It holds, statement by statement, until the first
//! statement of the branch that may assign to that variable (anywhere
//! inside it, including a nested context or `x.f();`), or, for a
//! module-level variable, that may call one of the program's procedures
//! (built-ins such as `write_output` write no variables); it ends before that
//! statement, so none of its reads are covered, except the right side of a
//! plain assignment to the variable (`x := f(x);`, `x.f();`), which is
//! evaluated before the store. Everything else is rejected.

use std::collections::{HashMap, HashSet};

use crate::ast::*;
use crate::builtins::{self, Method};
use crate::diag::Diagnostic;
use crate::names::{self, CollKind};
use crate::semantics::Huge;
use crate::span::Span;
use crate::start::EXIT_CODE;
use crate::types::Type;

mod array_ops;

/// The single-value type a plain unit gives (an element's, for text).
fn scalar_of_unit(unit: &str) -> Type {
    match unit {
        "flag" => Type::Flag,
        "character" | "text" => Type::Character,
        "bits8" => Type::Bits(8),
        "bits16" => Type::Bits(16),
        "bits32" => Type::Bits(32),
        "bits64" => Type::Bits(64),
        "byte" => Type::Byte,
        // A fixed-point value is its stored whole number (LN-108).
        u if u.ends_with("_i") || u.ends_with("_q") => Type::Whole,
        u if u.ends_with("_f") => Type::Float,
        _ => Type::Unknown,
    }
}

/// L0603's message for a list written all on one line (LN-1494), whose
/// numbers and commas aren't reported again.
pub const ONE_LINE_LIST: &str = "a list's items go one per line, and this one is on one line";

/// The call-graph node of module-level initializers (`constant X :=
/// f(3);`). It can't be a function's name, and it is never a root of the
/// recursion check, since nothing calls it.
const MODULE_INIT: &str = "(module initializers)";

/// Why a float has no plain form (LN-960, L0860), and the fix: a format
/// that names its places and rounding. A float's exact value has up to
/// 1074 digits after the point (`0.1f` is 0.1000000000000000055...), and
/// any shorter text rounds, so the program says how.
const FLOAT_WHY: &str =
    "a float has no plain form (its exact value can run to hundreds of digits, and any shorter text is rounded), so it names a format that says how";
fn float_help(e: &Expr) -> String {
    let name = match &e.kind {
        ExprKind::Name(_) | ExprKind::Field { .. } => expr_text(e),
        _ => "x__metres_f".to_string(),
    };
    format!("declare a format in the project's bakery, `lane.bakery`: `format two_places {{` on a line, then `places: 2,` and `rounding: nearest_even,` on lines of their own, then `}}`; then name it in a hole, `\"{{{name}:two_places}}\"` (LN-960)")
}

/// L0250's fix (LN-292): a name or a field path goes in a hole as it is;
/// anything else is named first, by a constant of its unit.
pub(crate) fn number_hole_help(write: &str, e: &Expr, unit: Option<&str>) -> String {
    // A name, a field, an element, or a call, of one another (LN-1240).
    fn holds(e: &Expr) -> bool {
        match &e.kind {
            ExprKind::Name(_)
            | ExprKind::Index { .. }
            | ExprKind::Call { .. }
            | ExprKind::View { .. } => true,
            ExprKind::Field { base, .. } | ExprKind::Element { base, .. } => holds(base),
            ExprKind::MethodCall { receiver, .. } => holds(receiver),
            // `xs__count_i.capacity()`, `grid__count_i.x.capacity()`, `.used()`.
            ExprKind::Length { base, .. } | ExprKind::DimLength { base, .. } => holds(base),
            ExprKind::Restarts(_) => true,
            _ => false,
        }
    }
    let shown = crate::units::show(e);
    match &e.kind {
        // A text literal can't stand inside a hole's braces.
        _ if holds(e) && !shown.contains(['"', '{']) => {
            format!("write it in a hole: `{write}(\"{{{shown}}}\");`")
        }
        ExprKind::Int(s) => format!("write it as text: `{write}(\"{s}\");`"),
        _ => {
            let unit = unit.unwrap_or("count_i").to_ascii_uppercase();
            format!(
                "a hole holds no operator, no text literal and no record literal, so name the value first, then write it in one: `constant VALUE__{unit} := {shown};` and `{write}(\"{{VALUE__{unit}}}\");`"
            )
        }
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum SymKind {
    Constant,
    Variable,
    Param,
    Function,
}

/// What a value is, as far as the checker knows.
#[derive(Debug, Clone, PartialEq, Eq)]
enum Kind {
    /// Not known (a name without a unit, a built-in's result).
    Unknown,
    /// A single value (an element, for text and other arrays): a whole
    /// number, a flag, a character, a bit pattern, or a byte, with its type
    /// as the name's unit or the literal gives it (`Type::Unknown` where
    /// this checker doesn't work it out). Single values of any two types
    /// meet the same rules here; `scalars.rs` checks their types.
    Scalar(Type),
    Record(String),
    Choice(String),
    /// An outcome (R38): handled only with `on`.
    Outcome(String),
    /// A queue, set, or map (R92), by its full unit (`point_queue`), and a
    /// set's order if it declares one (R103, `OrderSpec::canonical`): the
    /// order is part of the type, so sets with different orders differ.
    Collection(String, Option<String>),
    /// A connection between tasks (LN-502), by its full unit
    /// (`fault_event_channel`): never a value, only a step's parameter
    /// (`tasks.rs` checks where one may stand).
    Connection(String),
    /// The `null` literal.
    Null,
}

/// The static type of a value or expression.
#[derive(Debug, Clone)]
struct Ty {
    kind: Kind,
    nullable: bool,
    /// Array dimensions, if known.
    dims: Option<usize>,
    /// The unit from the name, without the nullable mark (`count_i`).
    unit: Option<String>,
}

impl Ty {
    fn scalar(t: Type, dims: usize) -> Ty {
        Ty {
            kind: Kind::Scalar(t),
            nullable: false,
            dims: Some(dims),
            unit: None,
        }
    }
    fn unknown() -> Ty {
        Ty {
            kind: Kind::Unknown,
            nullable: false,
            dims: None,
            unit: None,
        }
    }
}

#[derive(Debug, Clone)]
struct Sym {
    kind: SymKind,
    dims: usize,
    is_global: bool,
    /// For functions and procedures.
    is_procedure: bool,
    /// For functions and procedures: whether a call gives a value (every
    /// function; a procedure whose name carries a unit, R37).
    gives: bool,
    arity: usize,
    /// For user functions: each parameter's name and type (empty for
    /// built-ins, whose arguments aren't checked this way).
    params: Vec<(String, Ty)>,
    /// For integer constants: the value (used for array sizes).
    int_value: Option<Huge>,
    /// The value's type (for a function: its result's type).
    ty: Kind,
    nullable: bool,
    unit: Option<String>,
    /// For an array: the choice that indexes each declared dimension
    /// (`[heading]`, R102), or `None` for a dimension indexed by position.
    /// Empty when no dimension is a choice.
    choice_dims: Vec<Option<String>>,
    /// For a declared array: the size of each dimension (a named text
    /// type's characters last), for `grid := { all := 0 };` (R113). Empty if
    /// not known.
    sizes: Vec<usize>,
    /// The name as declared, so a clash that differs only in case can
    /// say so (LN-982).
    spelling: String,
}

impl Sym {
    fn value(kind: SymKind, dims: usize, is_global: bool, int_value: Option<Huge>) -> Sym {
        Sym {
            kind,
            dims,
            is_global,
            is_procedure: false,
            gives: false,
            arity: 0,
            params: Vec::new(),
            int_value,
            ty: Kind::Unknown,
            nullable: false,
            unit: None,
            choice_dims: Vec::new(),
            sizes: Vec::new(),
            spelling: String::new(),
        }
    }
    fn callable(is_procedure: bool, gives: bool, arity: usize) -> Sym {
        Sym {
            kind: SymKind::Function,
            dims: 0,
            is_global: true,
            is_procedure,
            gives,
            arity,
            params: Vec::new(),
            int_value: None,
            ty: Kind::Unknown,
            nullable: false,
            unit: None,
            choice_dims: Vec::new(),
            sizes: Vec::new(),
            spelling: String::new(),
        }
    }
    fn typed(mut self, (ty, nullable, unit): (Kind, bool, Option<String>)) -> Sym {
        self.ty = ty;
        self.nullable = nullable;
        self.unit = unit;
        self
    }
    fn indexed_by(mut self, choice_dims: Vec<Option<String>>) -> Sym {
        self.choice_dims = choice_dims;
        self
    }
    fn sized(mut self, sizes: Vec<usize>) -> Sym {
        self.sizes = sizes;
        self
    }
}

#[derive(Debug, Clone)]
struct FieldTy {
    name: Name,
    dims: usize,
    /// The constant size of each dimension.
    sizes: Vec<usize>,
    /// The choice that indexes each dimension, if any (R102).
    choices: Vec<Option<String>>,
    kind: Kind,
    nullable: bool,
    unit: Option<String>,
}

#[derive(Debug, Clone)]
struct RecordTy {
    text: String,
    fields: Vec<FieldTy>,
}

#[derive(Debug, Clone)]
struct ChoiceTy {
    text: String,
    members: Vec<Name>,
    /// `ordered choice` (LN-300): members compare by their order.
    ordered: bool,
}

/// An outcome (R38): its members, and each member's payloads, if any.
#[derive(Debug, Clone)]
struct OutcomeTy {
    text: String,
    members: Vec<Name>,
    payloads: Vec<Vec<FieldTy>>,
}

pub struct Checker {
    /// The build's limits: the bakery's, or the defaults (LN-525).
    pub limits: crate::limits::Limits,
    /// The bakery's clock unit (LN-509), the unit of `release_time()`.
    pub clock: Option<String>,
    globals: HashMap<String, Sym>,
    scopes: Vec<HashMap<String, Sym>>,
    contexts: Vec<String>,
    /// Inside a function (it must be free of side effects, R37).
    in_function: bool,
    /// Inside a proof line (LN-206): free of side effects too, whatever
    /// the routine.
    in_proof: bool,
    /// The block a loop's proof lines may stand first in: the one block
    /// of the restarting context being checked (L0910).
    loop_block: Option<*const Block>,
    /// Every declaration in the current routine's body, in order: its
    /// name, where it is, and its value if it is a single one, for a
    /// loop's proof line that names one out of scope (LN-1646).
    body_decls: Vec<(String, Span, Option<Expr>)>,
    /// The routines with a call of a name not declared (L0605), which may
    /// be the self-call L0912 looks for (LN-1649).
    unresolved_calls: HashSet<String>,
    /// The call that is the whole value of the statement being checked (a
    /// declaration, an assignment, a `return`, or `null :=`): the one place
    /// a procedure's result may be read (R37).
    whole_call: Option<Span>,
    current: String,
    /// The current function was written by the compiler (`bitpack.rs`):
    /// every token shares one span, so layout rules have nothing to check.
    generated: bool,
    /// The type of the current function's result.
    result: Option<Ty>,
    calls: HashMap<String, Vec<(String, Span)>>,
    /// Each routine's stated recursion depth (`-- recursion <= N;`),
    /// folded: `None` when it isn't a constant (L0908).
    depths: HashMap<String, Option<i128>>,
    comment_lines: Vec<u32>,
    records: HashMap<String, RecordTy>,
    choices: HashMap<String, ChoiceTy>,
    outcomes: HashMap<String, OutcomeTy>,
    /// Each outcome member: its outcome and its position.
    outcome_members: HashMap<String, (String, usize)>,
    /// Names imported from modules, with the module each comes from
    /// (R26), for the message when a local name clashes with one.
    imported: HashMap<String, String>,
    /// Nullable paths known to be present here (`x`, `route.best__cost_i_n`).
    proven: Vec<String>,
    /// Paths whose proof ended at an assignment earlier in the branch
    /// (for the help of L0815). An ended proof leaves an empty entry in
    /// `proven`, so the marks of enclosing regions stay valid.
    killed: Vec<String>,
    /// The proofs that hold where each enclosing context is left, by its
    /// name, innermost last (LN-1522, LN-1523): what every `leave` of it
    /// knows, so far, or `None` before its first `leave`. Where every path
    /// out of a context knows a value present, the lines after it do.
    exits: Vec<(String, Option<Vec<String>>)>,
    /// The proofs that held before the statement being checked, before
    /// those its assignments end: what holds where a context that doesn't
    /// loop is passed by, with no arm taken.
    entry: Vec<String>,
    /// What the context just checked leaves known present after it: the
    /// proofs common to every path out of it (LN-1522).
    joined: Option<Vec<String>>,
    /// The contexts named so far in the routine being checked, with where
    /// each is (LN-1527, L0414).
    routine_contexts: HashMap<String, Span>,
    /// The value of `m := m.add(key, value);` being checked, the one place
    /// a map's `add` stands (LN-1524).
    map_add: Option<Span>,
    /// Named text types (R95) and their sizes.
    texts: HashMap<String, usize>,
    /// Value names reported as clashing with a function (L0410). They are
    /// not declared, so their uses find the function; the follow-on errors
    /// that only come from that (L0608, L0614) are not reported.
    clashed: HashSet<String>,
    /// The array operation that may stand where it is being checked (the
    /// right side of an assignment, an operand, a reduction's array), by
    /// its node's address (LN-590, `array_ops.rs`).
    array_at: Option<usize>,
    /// Operators known to work on single values, by node address and
    /// place, so a long chain is asked once (`array_ops.rs`).
    single_ops: std::cell::RefCell<HashSet<(usize, Span)>>,
    /// The expression `lane debug` evaluates (LN-1591,
    /// `Program::evaluate`): the value of a `null :=` that is shown, not
    /// discarded.
    evaluate: Option<Span>,
    pub diags: Vec<Diagnostic>,
}

impl Checker {
    pub fn new(comment_lines: Vec<u32>) -> Self {
        let mut globals = HashMap::new();
        for b in builtins::ALL {
            globals.insert(
                b.name.to_string(),
                Sym::callable(b.is_procedure, b.gives(), b.arity),
            );
        }
        Checker {
            limits: crate::limits::Limits::default(),
            clock: None,
            globals,
            scopes: Vec::new(),
            contexts: Vec::new(),
            in_function: false,
            in_proof: false,
            loop_block: None,
            body_decls: Vec::new(),
            unresolved_calls: HashSet::new(),
            whole_call: None,
            current: String::new(),
            generated: false,
            result: None,
            calls: HashMap::new(),
            depths: HashMap::new(),
            comment_lines,
            records: HashMap::new(),
            choices: HashMap::new(),
            outcomes: HashMap::new(),
            outcome_members: HashMap::new(),
            imported: HashMap::new(),
            proven: Vec::new(),
            killed: Vec::new(),
            exits: Vec::new(),
            entry: Vec::new(),
            joined: None,
            routine_contexts: HashMap::new(),
            map_add: None,
            texts: HashMap::new(),
            clashed: HashSet::new(),
            array_at: None,
            single_ops: std::cell::RefCell::new(HashSet::new()),
            evaluate: None,
            diags: Vec::new(),
        }
    }

    fn has_comment(&self, b: &Block) -> bool {
        self.comment_lines
            .iter()
            .any(|&l| l >= b.open.line && l <= b.close.line)
    }

    fn err(&mut self, code: &'static str, span: Span, msg: impl Into<String>) {
        self.diags.push(Diagnostic::error(code, span, msg));
    }

    fn err_help(
        &mut self,
        code: &'static str,
        span: Span,
        msg: impl Into<String>,
        help: impl Into<String>,
    ) {
        self.diags
            .push(Diagnostic::error(code, span, msg).with_help(help));
    }

    fn lookup(&self, norm: &str) -> Option<&Sym> {
        for scope in self.scopes.iter().rev() {
            if let Some(s) = scope.get(norm) {
                return Some(s);
            }
        }
        self.globals.get(norm)
    }

    // ----- types from names -------------------------------------------------

    fn type_kind(&self, unit: &str) -> Option<Kind> {
        if self.records.contains_key(unit) {
            Some(Kind::Record(unit.to_string()))
        } else if self.choices.contains_key(unit) {
            Some(Kind::Choice(unit.to_string()))
        } else if self.outcomes.contains_key(unit) {
            Some(Kind::Outcome(unit.to_string()))
        } else {
            None
        }
    }

    fn is_type(&self, unit: &str) -> bool {
        self.records.contains_key(unit)
            || self.choices.contains_key(unit)
            || self.outcomes.contains_key(unit)
            || self.texts.contains_key(unit)
    }

    /// Does a value of this kind hold an outcome, itself or in a record
    /// field (at any depth)? Such a value is never compared, printed, or
    /// kept in a collection: an outcome is read only with `on` (R38).
    fn holds_outcome(&self, kind: &Kind) -> bool {
        let mut seen = Vec::new();
        self.holds_outcome_in(kind, &mut seen)
    }

    fn holds_outcome_in(&self, kind: &Kind, seen: &mut Vec<String>) -> bool {
        match kind {
            Kind::Outcome(_) => true,
            Kind::Record(r) => {
                if seen.contains(r) {
                    return false;
                }
                seen.push(r.clone());
                self.records.get(r).is_some_and(|t| {
                    t.fields
                        .iter()
                        .any(|f| self.holds_outcome_in(&f.kind, seen))
                })
            }
            _ => false,
        }
    }

    /// The outcome member a name is, with its outcome and position. A
    /// local that clashes with the member (L0607) hides it in its block,
    /// so its uses are the local's, with no follow-on errors (L0830).
    fn outcome_member(&self, norm: &str) -> Option<(String, usize)> {
        if self.scopes.iter().any(|s| s.contains_key(norm)) {
            return None;
        }
        self.outcome_members.get(norm).cloned()
    }

    /// If `norm` is the name of an outcome or choice member (names ignore
    /// case), the member as declared and what it belongs to:
    /// ("LENGTH__MEASURED_LENGTH", "the outcome `measured_length`").
    fn member_named(&self, norm: &str) -> Option<(String, String)> {
        let in_outcome = self.outcomes.values().find_map(|t| {
            let m = t.members.iter().find(|m| m.norm == norm)?;
            Some((m.text.clone(), format!("the outcome `{}`", t.text)))
        });
        in_outcome.or_else(|| {
            self.choices.values().find_map(|t| {
                let m = t.members.iter().find(|m| m.norm == norm)?;
                Some((m.text.clone(), format!("the choice `{}`", t.text)))
            })
        })
    }

    /// L0607 or L0604 for a value named like an outcome or choice member:
    /// the message names the member, since nothing else in the name says
    /// why it clashes.
    fn member_clash(&mut self, code: &'static str, name: &Name) -> bool {
        let Some((member, owner)) = self.member_named(&name.norm) else {
            return false;
        };
        let unit = names::unit(&name.norm).unwrap_or("");
        self.err_help(
            code,
            name.span,
            format!(
                "`{}` is the name of `{member}`, a member of {owner} (names ignore case)",
                name.text
            ),
            format!(
                "a value can't share its name with a member: name it after what it holds instead, e.g. `result__{unit}`"
            ),
        );
        true
    }

    /// The size of the named text type a value name holds
    /// (`name__wire_name`, or nullable `name__wire_name_n`).
    fn text_size(&self, norm: &str) -> Option<usize> {
        let unit = names::unit(norm)?;
        let base = unit.strip_suffix("_n").unwrap_or(unit);
        self.texts.get(base).copied()
    }

    /// How many array dimensions a value named `norm` has, given its
    /// `declared` sizes: a named text type adds its characters, and a
    /// collection's one size is its capacity, not a dimension.
    fn value_dims(&self, norm: &str, declared: usize) -> usize {
        if names::collection_of(norm).is_some() {
            return 0;
        }
        declared + usize::from(self.text_size(norm).is_some())
    }

    /// The type of a value whose unit is `unit` (a collection's item).
    fn unit_ty(&self, unit: &str) -> Ty {
        let norm = format!("x__{unit}");
        self.name_full_ty(&norm, self.value_dims(&norm, 0))
    }

    /// A collection unit's kind, item type (a map: key type), and a map's
    /// value type.
    fn coll_parts(&self, unit: &str) -> Option<(CollKind, Ty, Option<Ty>)> {
        let (kind, inner) = names::collection(unit)?;
        if kind == CollKind::Map {
            let (key, value) = names::map_parts(inner)?;
            return Some((kind, self.unit_ty(key), Some(self.unit_ty(value))));
        }
        Some((kind, self.unit_ty(inner), None))
    }

    fn coll_of(&self, ty: &Ty) -> Option<(CollKind, Ty, Option<Ty>)> {
        match &ty.kind {
            Kind::Collection(unit, _) => self.coll_parts(unit),
            _ => None,
        }
    }

    /// An array by name whose `n` is its elements' (`starts__count_i_n[8__count_i]`,
    /// `names__text_n[4__count_i][20__count_i]`): the array itself is never null. A text's
    /// `n` (`name__text_n[20__count_i]`) is the whole text's.
    fn nullable_elements(&self, e: &Expr) -> bool {
        let ExprKind::Name(n) = &e.kind else {
            return false;
        };
        self.lookup(&n.norm)
            .is_some_and(|s| s.dims > 0 && s.dims != usize::MAX && s.kind != SymKind::Function)
            && !self.is_text(&self.ty_of(e, true))
    }

    /// Text (LN-195): `name__text[N]`, a named text type, or a view of
    /// one. A character array is a plain array. A call's result has no
    /// static shape here, so its unit decides: a function named `__text`
    /// or with a named text type gives text.
    fn is_text(&self, ty: &Ty) -> bool {
        let texty = |u: &str| u == "text" || self.texts.contains_key(u);
        matches!(ty.kind, Kind::Scalar(_) | Kind::Unknown)
            && match ty.dims {
                Some(1) => ty.unit.as_deref().is_none_or(texty),
                None => ty.unit.as_deref().is_some_and(texty),
                _ => false,
            }
    }

    /// The type a name gives its value: (kind, nullable, unit).
    fn name_ty(&self, norm: &str) -> (Kind, bool, Option<String>) {
        let Some(unit) = names::unit(norm) else {
            return (Kind::Unknown, false, None);
        };
        if names::collection(unit).is_some() {
            return (
                Kind::Collection(unit.to_string(), None),
                false,
                Some(unit.to_string()),
            );
        }
        if names::connection(unit).is_some() {
            return (
                Kind::Connection(unit.to_string()),
                false,
                Some(unit.to_string()),
            );
        }
        if let Some(k) = self.type_kind(unit) {
            return (k, false, Some(unit.to_string()));
        }
        if let Some(base) = names::nullable_base(unit) {
            let kind = self
                .type_kind(&base)
                .unwrap_or_else(|| Kind::Scalar(scalar_of_unit(&base)));
            return (kind, true, Some(base));
        }
        (
            Kind::Scalar(scalar_of_unit(unit)),
            false,
            Some(unit.to_string()),
        )
    }

    fn name_full_ty(&self, norm: &str, dims: usize) -> Ty {
        let (kind, nullable, unit) = self.name_ty(norm);
        Ty {
            kind,
            nullable,
            dims: Some(dims),
            unit,
        }
    }

    /// A name's type with the order its declaration gives a set (R103):
    /// the order is part of the set's type, so it travels with the name.
    fn ordered(
        &self,
        (kind, nullable, unit): (Kind, bool, Option<String>),
        order: &Option<OrderSpec>,
    ) -> (Kind, bool, Option<String>) {
        let kind = match kind {
            Kind::Collection(u, _) => Kind::Collection(u, OrderSpec::text(order)),
            other => other,
        };
        (kind, nullable, unit)
    }

    fn ordered_ty(&self, t: Ty, order: &Option<OrderSpec>) -> Ty {
        let (kind, nullable, unit) = self.ordered((t.kind, t.nullable, t.unit), order);
        Ty {
            kind,
            nullable,
            unit,
            ..t
        }
    }

    /// `order (...)` after a name (R103): only a set takes one. A set of
    /// records names every field exactly once, each with a direction; a
    /// set of single values gives one direction, `order (descending)`.
    /// Writing the default order (all ascending, in declaration order) is
    /// an error, so an `order` clause always says something.
    fn check_order(&mut self, name: &Name, order: &Option<OrderSpec>) {
        let Some(order) = order else {
            return;
        };
        let example = "e.g. `variable common__letter_count_set[26__count_i] order (count__count_i descending, letter__character ascending) := {};`";
        let inner = match names::collection_of(&name.norm) {
            Some((CollKind::Set, inner)) => inner,
            Some((CollKind::Map, _)) => {
                self.err_help(
                    "L0833",
                    order.span,
                    format!("`{}` is a map, and a map takes no `order`", name.text),
                    "a map's keys are always sorted ascending (R88); to visit entries in another order, keep a set with the order you want beside it",
                );
                return;
            }
            Some((CollKind::Queue, _)) => {
                self.err_help(
                    "L0833",
                    order.span,
                    format!("`{}` is a queue, and a queue takes no `order`", name.text),
                    "a queue keeps its items in the order they were added; a set with an `order` is a priority queue",
                );
                return;
            }
            None => {
                self.err_help(
                    "L0833",
                    order.span,
                    format!("`{}` is not a set, so it takes no `order`", name.text),
                    "only a set chooses its sort order (R103)",
                );
                return;
            }
        };
        for k in &order.keys {
            if k.descending.is_none() {
                let what = k
                    .field
                    .as_ref()
                    .map_or(String::new(), |f| format!(" `{}`", f.text));
                self.err_help(
                    "L0833",
                    k.span,
                    format!("the order of `{}` needs a direction for{what}", name.text),
                    "write `ascending` or `descending` after each field; neither is assumed",
                );
                return;
            }
        }
        let fields = match self.type_kind(inner) {
            Some(Kind::Record(r)) => self
                .records
                .get(&r)
                .map(|t| (t.text.clone(), t.fields.clone())),
            _ => None,
        };
        let Some((record, fields)) = fields else {
            // A set of single values: one direction, no field.
            let ok = match order.keys.as_slice() {
                [k] => k.field.is_none(),
                _ => false,
            };
            if !ok {
                self.err_help(
                    "L0833",
                    order.span,
                    format!(
                        "the items of `{}` are single values (`{inner}`), so its order is one direction",
                        name.text
                    ),
                    "write `order (descending)`; without an `order`, the items are ascending",
                );
            } else if order.keys[0].descending == Some(false) {
                self.err_help(
                    "L0833",
                    order.span,
                    format!(
                        "`order (ascending)` is the order `{}` has without it",
                        name.text
                    ),
                    "leave the `order` out, or write `order (descending)`",
                );
            }
            return;
        };
        let mut seen: Vec<String> = Vec::new();
        for k in &order.keys {
            let Some(f) = &k.field else {
                self.err_help(
                    "L0833",
                    k.span,
                    format!("the items of `{}` are `{record}` records, so each part of the order names a field", name.text),
                    example,
                );
                return;
            };
            if !fields.iter().any(|x| x.name.norm == f.norm) {
                let list: Vec<String> = fields
                    .iter()
                    .map(|x| format!("`{}`", x.name.text))
                    .collect();
                self.err_help(
                    "L0833",
                    f.span,
                    format!("`{record}` has no field `{}`", f.text),
                    format!("its fields are {}", list.join(", ")),
                );
                return;
            }
            if seen.contains(&f.norm) {
                self.err_help(
                    "L0833",
                    f.span,
                    format!(
                        "`{}` is named twice in the order of `{}`",
                        f.text, name.text
                    ),
                    "name each field exactly once",
                );
                return;
            }
            seen.push(f.norm.clone());
        }
        let missing: Vec<String> = fields
            .iter()
            .filter(|x| !seen.contains(&x.name.norm))
            .map(|x| format!("`{}`", x.name.text))
            .collect();
        if !missing.is_empty() {
            self.err_help(
                "L0833",
                order.span,
                format!(
                    "the order of `{}` leaves out {}: it names every field of `{record}` exactly once",
                    name.text,
                    missing.join(", ")
                ),
                "so items that differ in any field are different items; give each field a direction",
            );
            return;
        }
        let default = order.keys.iter().all(|k| k.descending == Some(false))
            && order
                .keys
                .iter()
                .zip(&fields)
                .all(|(k, f)| k.field.as_ref().is_some_and(|n| n.norm == f.name.norm));
        if default {
            self.err_help(
                "L0833",
                order.span,
                format!(
                    "this is the order `{}` has without it: every field ascending, in declaration order",
                    name.text
                ),
                "leave the `order` out, or give the order you want",
            );
        }
    }

    fn describe(&self, ty: &Ty) -> String {
        let base = match &ty.kind {
            Kind::Record(r) => format!(
                "`{}` record",
                self.records.get(r).map_or(r.as_str(), |t| t.text.as_str())
            ),
            Kind::Choice(c) => format!(
                "`{}` choice",
                self.choices.get(c).map_or(c.as_str(), |t| t.text.as_str())
            ),
            Kind::Outcome(o) => format!(
                "`{}` outcome",
                self.outcomes.get(o).map_or(o.as_str(), |t| t.text.as_str())
            ),
            Kind::Null => return "`null`".into(),
            Kind::Collection(unit, order) => match (names::collection(unit), self.coll_parts(unit))
            {
                (Some((CollKind::Map, inner)), _) => match names::map_parts(inner) {
                    Some((k, v)) => format!("map from `{k}` to `{v}`"),
                    None => "map".into(),
                },
                (Some((kind, inner)), _) => match order {
                    Some(o) => format!("{} of `{inner}` in `order ({o})`", kind.word()),
                    None => format!("{} of `{inner}`", kind.word()),
                },
                _ => "collection".into(),
            },
            Kind::Connection(unit) => match names::connection(unit) {
                Some((kind, inner)) => format!("{} of `{inner}`", kind.noun()),
                None => "connection".into(),
            },
            Kind::Scalar(_) => match &ty.unit {
                Some(u) => format!("`__{u}` value"),
                None => "plain value".into(),
            },
            Kind::Unknown => "value".into(),
        };
        let base = if ty.nullable {
            format!("nullable {base}")
        } else {
            base
        };
        match ty.dims {
            Some(0) | None => base,
            Some(1) => format!("array of {base}s"),
            Some(n) => format!("{n}-dimensional array of {base}s"),
        }
    }

    /// The static type of an expression. With `proofs`, a nullable path
    /// that is known present here counts as present.
    fn ty_of(&self, e: &Expr, proofs: bool) -> Ty {
        let proven = |e: &Expr| proofs && path_of(e).is_some_and(|p| self.proven.contains(&p));
        match &e.kind {
            ExprKind::Named { .. } => unreachable!("dims::resolve lowers every named index first"),
            ExprKind::Stop { .. } => Ty::unknown(),
            // Units are checked after this checker (a conversion is never
            // written, R25).
            ExprKind::Convert { value, .. } | ExprKind::RangeCheck { value, .. } => {
                self.ty_of(value, proofs)
            }
            // An array passed with its dimensions mapped (LN-475): the
            // same elements and as many dimensions.
            ExprKind::Transposed { base, .. } => self.ty_of(base, proofs),
            // An array operation (LN-590) and `.each` (LN-599): an array.
            ExprKind::Unary { .. } | ExprKind::Binary { .. } | ExprKind::MethodCall { .. }
                if self.array_op_rank(e).is_some() =>
            {
                let rank = self.array_op_rank(e).expect("checked");
                self.array_op_ty(e, rank)
            }
            // A reduction (LN-592): one value.
            ExprKind::MethodCall {
                receiver,
                method,
                args,
            } if self.reduction_ty(receiver, method, args).is_some() => {
                self.reduction_ty(receiver, method, args).expect("checked")
            }
            ExprKind::Int(_) => Ty::scalar(Type::Whole, 0),
            ExprKind::Bits(_) => Ty::scalar(Type::Bits(0), 0),
            ExprKind::Bool(_) => Ty::scalar(Type::Flag, 0),
            ExprKind::Decimal(_) => Ty::scalar(Type::Unknown, 0),
            ExprKind::Float { .. } => Ty::scalar(Type::Float, 0),
            ExprKind::Str(s) => Ty::scalar(Type::Character, if s.len() == 1 { 0 } else { 1 }),
            // Never a character, even with one hole (LN-253).
            ExprKind::Holes { .. } => Ty::scalar(Type::Character, 1),
            ExprKind::Null => Ty {
                kind: Kind::Null,
                nullable: true,
                dims: Some(0),
                unit: None,
            },
            ExprKind::Name(n) => match self.lookup(&n.norm) {
                Some(sym) if sym.kind != SymKind::Function => Ty {
                    kind: sym.ty.clone(),
                    nullable: sym.nullable && !proven(e),
                    dims: (sym.dims != usize::MAX).then_some(sym.dims),
                    unit: sym.unit.clone(),
                },
                _ => Ty::unknown(),
            },
            ExprKind::Index { base, .. }
                if self
                    .lookup(&base.norm)
                    .is_some_and(|s| matches!(s.ty, Kind::Collection(..))) =>
            {
                // `m[key]`: the value, or null if the key is missing.
                let unit = self.lookup(&base.norm).and_then(|s| s.unit.clone());
                match unit.and_then(|u| self.coll_parts(&u)) {
                    Some((CollKind::Map, _, Some(value))) => Ty {
                        nullable: !proven(e),
                        ..value
                    },
                    _ => Ty::unknown(),
                }
            }
            ExprKind::Index { base, indices } => match self.lookup(&base.norm) {
                Some(sym) if sym.kind != SymKind::Function => Ty {
                    kind: sym.ty.clone(),
                    nullable: sym.nullable,
                    dims: (sym.dims != usize::MAX)
                        .then(|| sym.dims.checked_sub(indices.len()))
                        .flatten(),
                    unit: sym.unit.clone(),
                },
                _ => Ty::unknown(),
            },
            ExprKind::Field { base, field } => {
                let b = self.ty_of(base, proofs);
                match (&b.kind, b.dims) {
                    (Kind::Record(r), Some(0) | None) => {
                        match self
                            .records
                            .get(r)
                            .and_then(|t| t.fields.iter().find(|f| f.name.norm == field.norm))
                        {
                            Some(f) => Ty {
                                kind: f.kind.clone(),
                                nullable: f.nullable && !proven(e),
                                dims: Some(f.dims),
                                unit: f.unit.clone(),
                            },
                            None => Ty::unknown(),
                        }
                    }
                    // A payload (R38), read inside its member's branch.
                    (Kind::Outcome(o), Some(0) | None) => {
                        match self.outcomes.get(o).and_then(|t| {
                            t.payloads
                                .iter()
                                .flatten()
                                .find(|f| f.name.norm == field.norm)
                        }) {
                            Some(f) => Ty {
                                kind: f.kind.clone(),
                                nullable: f.nullable && !proven(e),
                                dims: Some(f.dims),
                                unit: f.unit.clone(),
                            },
                            None => Ty::unknown(),
                        }
                    }
                    _ => Ty::unknown(),
                }
            }
            ExprKind::Element { base, indices } => {
                let b = self.ty_of(base, proofs);
                Ty {
                    dims: b.dims.and_then(|d| d.checked_sub(indices.len())),
                    ..b
                }
            }
            ExprKind::MethodCall {
                receiver, method, ..
            } if Method::find(&method.norm).is_some() => {
                self.lang_method_ty(receiver, Method::find(&method.norm).expect("checked"))
            }
            // A float rounded: a whole number in its unit (LN-202).
            ExprKind::MethodCall {
                receiver, method, ..
            } if Rounding::from_method(&method.norm).is_some()
                && crate::floats::written_float(receiver) =>
            {
                let r = self.ty_of(receiver, proofs);
                Ty {
                    kind: Kind::Scalar(Type::Whole),
                    nullable: false,
                    dims: Some(0),
                    unit: r
                        .unit
                        .map(|u| format!("{}_i", u.strip_suffix("_f").unwrap_or(&u))),
                }
            }
            // `x.round_toward_negative()`: `x`, rounded where it converts (R25).
            ExprKind::MethodCall {
                receiver, method, ..
            } if Rounding::from_method(&method.norm).is_some() => self.ty_of(receiver, proofs),
            // A view of an array of nullable values holds nullable values,
            // as the array does; any other view is present once checked.
            // An index after the first range drops a dimension (R84).
            ExprKind::View { base, rest, .. } => {
                let b = self.ty_of(base, proofs);
                let dropped = rest.iter().filter(|p| !p.is_range()).count();
                Ty {
                    nullable: self.nullable_elements(base) && b.nullable,
                    dims: b.dims.map(|d| d.saturating_sub(dropped)),
                    ..b
                }
            }
            // `WIRE__PARSED_LINE(next__instruction)`: an outcome (R38).
            ExprKind::Call { callee, .. } if self.outcome_member(&callee.norm).is_some() => {
                let (o, _) = self.outcome_member(&callee.norm).expect("checked");
                Ty {
                    kind: Kind::Outcome(o.clone()),
                    nullable: false,
                    dims: Some(0),
                    unit: Some(o),
                }
            }
            // A built-in that gives a type of the language's recipe
            // (provisional, 13.10).
            ExprKind::Call { callee, .. } if builtins::typed_result(&callee.norm).is_some() => {
                let t = builtins::typed_result(&callee.norm).unwrap_or_default();
                Ty {
                    kind: self.type_kind(t).unwrap_or(Kind::Unknown),
                    nullable: false,
                    dims: Some(0),
                    unit: Some(t.to_string()),
                }
            }
            // `minimum` or `maximum` of two members of an ordered choice
            // (LN-300): one of them.
            ExprKind::Call { callee, args }
                if matches!(callee.norm.as_str(), "minimum" | "maximum")
                    && args
                        .first()
                        .is_some_and(|a| matches!(self.ty_of(a, proofs).kind, Kind::Choice(_))) =>
            {
                Ty {
                    nullable: false,
                    ..self.ty_of(&args[0], proofs)
                }
            }
            // LN-502: what a connection carries; a channel's oldest item,
            // or null when it is empty.
            ExprKind::Call { callee, args }
                if matches!(callee.norm.as_str(), "latest" | "received") =>
            {
                let carried = match args.first().map(|a| self.ty_of(a, proofs).kind) {
                    Some(Kind::Connection(unit)) => {
                        names::connection(&unit).map(|(_, inner)| inner.to_string())
                    }
                    _ => None,
                };
                match carried {
                    Some(inner) => Ty {
                        nullable: callee.norm == "received",
                        ..self.unit_ty(&inner)
                    },
                    None => Ty::unknown(),
                }
            }
            // LN-509: a time, in the clock's unit.
            ExprKind::Call { callee, .. }
                if matches!(callee.norm.as_str(), "release_time" | "clock_time") =>
            {
                Ty {
                    kind: Kind::Scalar(Type::Whole),
                    nullable: false,
                    dims: Some(0),
                    unit: self.clock.as_ref().map(|c| format!("{c}_i")),
                }
            }
            // A float in its argument's unit (LN-923, LN-1341): a hole that
            // holds `to_float(x)` names a float's format.
            ExprKind::Call { callee, args } if callee.norm == "to_float" && args.len() == 1 => {
                let unit = self.ty_of(&args[0], proofs).unit;
                Ty {
                    kind: Kind::Scalar(Type::Float),
                    nullable: false,
                    dims: Some(0),
                    unit: unit
                        .as_deref()
                        .and_then(names::number_unit)
                        .map(|u| format!("{u}_f")),
                }
            }
            // An argument's bytes, exactly as long as it is: an array of
            // `byte` whose length is known only when the program runs.
            ExprKind::Call { callee, .. }
                if callee.norm == "argument" || callee.norm == "read_device" =>
            {
                Ty {
                    kind: Kind::Scalar(Type::Byte),
                    nullable: false,
                    dims: Some(1),
                    unit: Some("byte".to_string()),
                }
            }
            ExprKind::Call { callee, .. } | ExprKind::MethodCall { method: callee, .. } => {
                match self.lookup(&callee.norm) {
                    Some(sym)
                        if sym.kind == SymKind::Function
                            && builtins::find(&callee.norm).is_none() =>
                    {
                        Ty {
                            kind: sym.ty.clone(),
                            nullable: sym.nullable,
                            dims: None,
                            unit: sym.unit.clone(),
                        }
                    }
                    // An undeclared function was already reported (L0605),
                    // so its result is unknown: no follow-on errors.
                    None => Ty::unknown(),
                    _ => Ty {
                        kind: Kind::Scalar(Type::Unknown),
                        ..Ty::unknown()
                    },
                }
            }
            ExprKind::RecordLit { ty, .. } => Ty {
                kind: self
                    .type_kind(&ty.norm)
                    .filter(|k| matches!(k, Kind::Record(_)))
                    .unwrap_or(Kind::Unknown),
                nullable: false,
                dims: Some(0),
                unit: Some(ty.norm.clone()),
            },
            ExprKind::Restarts(_)
            | ExprKind::Length { .. }
            | ExprKind::DimLength { .. }
            | ExprKind::First
            | ExprKind::Last { .. } => Ty::scalar(Type::Whole, 0),
            ExprKind::IsNull { .. } => Ty::scalar(Type::Flag, 0),
            // Their types are the rules' (`types.rs`), checked on the
            // lowered program (`scalars.rs`).
            ExprKind::Unary { .. } | ExprKind::Binary { .. } => Ty::scalar(Type::Unknown, 0),
        }
    }

    /// The type of a language-provided method's result.
    fn lang_method_ty(&self, receiver: &Expr, m: Method) -> Ty {
        let plain = |unit: Option<&str>, nullable: bool| Ty {
            kind: Kind::Scalar(unit.map_or(Type::Whole, scalar_of_unit)),
            nullable,
            dims: Some(0),
            unit: unit.map(str::to_string),
        };
        match m {
            // The receiver's collection, changed.
            Method::Add | Method::WithoutFirst | Method::WithoutLast => Ty {
                nullable: false,
                ..self.ty_of(receiver, true)
            },
            Method::First | Method::Last => {
                match self.coll_of(&self.ty_of(receiver, true)) {
                    // On a map they give the value (R92).
                    Some((CollKind::Map, _, Some(value))) => Ty {
                        nullable: true,
                        ..value
                    },
                    Some((_, item, _)) => Ty {
                        nullable: true,
                        ..item
                    },
                    None => Ty::unknown(),
                }
            }
            Method::IndexOf | Method::Find | Method::FindLast => plain(Some("index_i"), true),
            Method::StartsWith | Method::Contains => plain(Some("flag"), false),
            Method::ParseInteger => plain(None, true),
            // LN-504: a count of items dropped.
            Method::Dropped => plain(Some("count_i"), false),
            // LN-476: a match of the language's recipe, or null; a
            // backtracking search's outcome.
            // LN-1837: only whether it matched.
            Method::MatchesBasic | Method::MatchesExtended | Method::MatchesCompiled => {
                plain(Some("flag"), false)
            }
            Method::FindBasic
            | Method::FindExtended
            | Method::FindBacktrackingBasic
            | Method::FindBacktrackingExtended
            | Method::FindCompiled
            | Method::FindBacktrackingCompiled
            | Method::FindCompiledFrom
            | Method::FindBacktrackingCompiledFrom
            | Method::FindCompiledWithin
            | Method::FindBacktrackingCompiledWithin => {
                let t = if matches!(
                    m,
                    Method::FindBasic
                        | Method::FindExtended
                        | Method::FindCompiled
                        | Method::FindCompiledFrom
                        | Method::FindCompiledWithin
                ) {
                    "pattern_match"
                } else {
                    "backtracked_match"
                };
                Ty {
                    kind: self.type_kind(t).unwrap_or(Kind::Unknown),
                    nullable: t == "pattern_match",
                    dims: Some(0),
                    unit: Some(t.to_string()),
                }
            }
        }
    }

    // ----- names --------------------------------------------------------------

    fn check_value_name(&mut self, name: &Name, is_constant: bool) {
        let shaped = names::check_shape(&name.text, name.span, &mut self.diags);
        if let (true, Some(prefix)) = (shaped, names::context_prefix(&name.norm)) {
            self.err(
                "L0402",
                name.span,
                format!(
                    "`{}` uses the `{prefix}` prefix, which is reserved for contexts",
                    name.text
                ),
            );
        }
        if shaped && !name.norm.contains("__") {
            // LN-380: every value's name says its type and unit, so every
            // type is known from the names alone and a certain type error
            // is found when checking, never when running (R1, R96).
            let lower = name.text.to_ascii_lowercase();
            let example = if is_constant {
                format!("{}__COUNT_I", name.text.to_ascii_uppercase())
            } else {
                format!("{lower}__count_i")
            };
            self.err_help(
                "L0406",
                name.span,
                format!("`{}` has no unit: a value's name ends with `__` and its unit", name.text),
                format!(
                    "name its type and unit, e.g. `{example}` for a whole number, `{lower}__flag` for a condition, or `{lower}__text` for text (R1)"
                ),
            );
        }
        let (kind, nullable, _) = self.name_ty(&name.norm);
        if nullable && matches!(kind, Kind::Outcome(_)) {
            self.err_help(
                "L0832",
                name.span,
                format!("`{}` would be a nullable outcome", name.text),
                "an outcome is never null: give it a member for the missing case instead, and drop the `_n`",
            );
        }
        names::check_case(&name.text, is_constant, name.span, &mut self.diags);
        // A malformed name (L0403) has no unit to read a representation
        // letter from, so L0409 would only guess (`__lights__flag_i`).
        if shaped {
            self.check_representation(name);
        }
    }

    /// R70: numeric names carry a representation letter. A collection's
    /// name is checked part by part (R95).
    fn check_representation(&mut self, name: &Name) {
        if let Some((kind, inner)) = names::collection_of(&name.norm) {
            self.check_collection_name(name, kind, inner);
            return;
        }
        let problem = names::representation_problem(&name.norm, &|u| self.is_type(u));
        if let Some(msg) = problem {
            // A nullable collection: "a collection, or nothing" is an
            // outcome whose member carries the collection (LN-1105).
            let unit = names::unit(&name.norm).unwrap_or("");
            if let Some(stripped) = unit.strip_suffix("_n") {
                if let Some((kind, _)) = names::collection(stripped) {
                    let (head, _) = name.text.split_once("__").unwrap_or((&name.text, ""));
                    let shown = &name.text[name.text.len() - unit.len()..name.text.len() - 2];
                    self.diags.push(
                        Diagnostic::error("L0409", name.span, msg).with_help(format!(
                            "write `{head}__{shown}`; for a {} that may be missing, such as a parsing function's result when its input is malformed, give an outcome whose member carries the collection, with its capacity: `outcome parsed_ranges {{ RANGES__PARSED_RANGES gives ranges__ip_range_set[1_000__count_i], MALFORMED__PARSED_RANGES, }}` (LN-1105)",
                            kind.word()
                        )),
                    );
                    return;
                }
            }
            // The old nullable spelling (`best__position_i_n`) has one fix:
            // the same name with the marker last (LN-005).
            let help = match names::old_nullable_fix(&name.text) {
                Some(fixed)
                    if names::representation_problem(&fixed.to_ascii_lowercase(), &|u| {
                        self.is_type(u)
                    })
                    .is_none() =>
                {
                    format!("write `{fixed}`")
                }
                _ => "e.g. `steps__count_i`, `altitude__feet_q`, `best__position_i_n`, `front__wheel_state`".to_string(),
            };
            self.diags
                .push(Diagnostic::error("L0409", name.span, msg).with_help(help));
        }
    }

    /// A procedure's name with `__` says it gives a result of that unit
    /// (R37, R66). When the part after `__` is no unit a value can have
    /// (`cruise__report`), the naming rule is stated (LN-981): a procedure
    /// that gives nothing has no `__` part, and the main procedure that
    /// gives nothing is named plainly (`report`).
    fn check_procedure_name(&mut self, name: &Name) {
        if names::collection_of(&name.norm).is_some()
            || names::representation_problem(&name.norm, &|u| self.is_type(u)).is_none()
        {
            return;
        }
        let (head, unit) = name.text.split_once("__").unwrap_or((&name.text, ""));
        let plain = format!("{head}_{unit}").to_ascii_lowercase();
        self.diags.push(
            Diagnostic::error(
                "L0409",
                name.span,
                format!(
                    "`{}` reads as a procedure that gives a `{unit}`, which is not a unit with its \
                     letter or a type",
                    name.text
                ),
            )
            .with_help(format!(
                "a procedure that gives nothing has no `__` part in its name: `{plain}` (the main procedure \
                 is often just `report`, named in the bakery's `main:`); one that gives a result \
                 ends with the result's unit, e.g. `{head}__count_i` or `{head}__{head}_status` for \
                 a status choice"
            )),
        );
    }

    /// `todo__point_queue`, `seen__point_set`,
    /// `signals__wire_name_to_count_i_map`: the item (or key and value)
    /// types must be types a collection can hold (R92, R95).
    fn check_collection_name(&mut self, name: &Name, kind: CollKind, inner: &str) {
        let parts: Vec<(&str, &str, bool)> = match kind {
            CollKind::Map => match names::map_parts(inner) {
                Some((key, value)) => vec![("key", key, true), ("value", value, false)],
                None => {
                    self.err_help(
                        "L0821",
                        name.span,
                        format!("`{}` doesn't say its key and value types", name.text),
                        "a map's name gives the key type, `_to_`, then the value type: `signals__wire_name_to_count_i_map`",
                    );
                    return;
                }
            },
            // A set is sorted by its items, so they are keys too.
            CollKind::Set => vec![("item", inner, true)],
            CollKind::Queue => vec![("item", inner, false)],
        };
        for (role, unit, exact) in parts {
            if let Some(problem) = self.unit_problem(unit, exact) {
                self.err_help(
                    "L0821",
                    name.span,
                    format!("the {role} type `{unit}` of `{}`: {problem}", name.text),
                    "e.g. `todo__point_queue`, `seen__count_i_set`, `signals__wire_name_to_count_i_map`",
                );
            }
        }
    }

    /// What is wrong with `unit` as a collection's item, key, or value type.
    fn unit_problem(&self, unit: &str, exact: bool) -> Option<String> {
        if names::collection(unit).is_some() {
            return Some("a collection can't hold collections".into());
        }
        if self.type_kind(unit).is_some_and(|k| self.holds_outcome(&k)) {
            return Some(
                "a collection can't hold an outcome, or a record holding one: an outcome is read only with `on` (R38)"
                    .into(),
            );
        }
        if unit == "text" {
            return Some(
                "text needs a length: declare a named text type in a recipe, `type wire_name is text[2__count_i];`"
                    .into(),
            );
        }
        if names::nullable_base(unit).is_some() && !self.is_type(unit) {
            return Some(
                "items can't be nullable (`first()` and `last()` already give null when there is nothing)"
                    .into(),
            );
        }
        if let Some(p) = names::representation_problem(&format!("x__{unit}"), &|u| self.is_type(u))
        {
            return Some(p);
        }
        // A fixed-point value is exact, but no collection holds one yet
        // (L0310, LN-108).
        let inexact = ["_r", "_f"].iter().any(|s| unit.ends_with(s));
        if exact && inexact {
            return Some(
                "keys must be exact: `_r` and `_f` numbers carry error, so they can't be ordered or looked up reliably (use `_i`)"
                    .into(),
            );
        }
        None
    }

    fn declare_global(&mut self, name: &Name, sym: Sym) {
        if builtins::find(&name.norm).is_some()
            || Method::find(&name.norm).is_some()
            || crate::arrays::HELPERS.contains(&name.norm.as_str())
            || Rounding::from_method(&name.norm).is_some()
        {
            self.err(
                "L0604",
                name.span,
                format!("`{}` is a built-in name", name.text),
            );
            return;
        }
        if sym.kind != SymKind::Function && self.function_name_clash(name) {
            return;
        }
        if let Some(module) = self.imported.get(&name.norm) {
            let module = module.clone();
            self.err_help(
                "L0846",
                name.span,
                format!(
                    "`{}` clashes with `{}`, imported from `{module}` (names ignore case)",
                    name.text, name.norm
                ),
                "rename the local item, or leave the clashing item out of the `use` line",
            );
            return;
        }
        if self.globals.contains_key(&name.norm) {
            if !self.member_clash("L0604", name) {
                let msg = self.clash_message(name, "is already declared");
                self.err("L0604", name.span, msg);
            }
            return;
        }
        let sym = Sym {
            spelling: name.text.clone(),
            ..sym
        };
        self.globals.insert(name.norm.clone(), sym);
    }

    /// Declare an item imported from `module` (R26): its signature or
    /// constant, checked in its module already.
    fn declare_imported(&mut self, module: &str, item: &Item) {
        match item {
            Item::Function(f) => {
                let mut sym = Sym::callable(f.is_procedure, f.result.is_some(), f.params.len());
                sym.params = f
                    .params
                    .iter()
                    .map(|p| {
                        (
                            p.name.text.clone(),
                            self.ordered_ty(
                                self.name_full_ty(
                                    &p.name.norm,
                                    self.value_dims(&p.name.norm, p.dims.len()),
                                ),
                                &p.order,
                            ),
                        )
                    })
                    .collect();
                if f.result.is_some() {
                    sym = sym.typed(self.ordered(self.name_ty(&f.name.norm), &f.result_order));
                }
                self.declare_global(&f.name, sym);
                self.imported
                    .insert(f.name.norm.clone(), module.to_string());
            }
            Item::Decl(d) => {
                let diags = self.diags.len();
                let const_value = self.const_int(&d.init, d.is_const);
                // A value the importer can't fold is only not a size here.
                self.diags.truncate(diags);
                let sym = Sym::value(
                    SymKind::Constant,
                    self.value_dims(&d.name.norm, d.dims.len()),
                    true,
                    const_value,
                )
                .typed(self.ordered(self.name_ty(&d.name.norm), &d.order))
                .indexed_by(self.dim_choices(&d.dims));
                self.declare_global(&d.name, sym);
                self.imported
                    .insert(d.name.norm.clone(), module.to_string());
            }
            _ => {}
        }
    }

    /// R73: a value may not share a name with a function, even though the
    /// compiler could tell them apart by the `( )`.
    fn function_name_clash(&mut self, name: &Name) -> bool {
        let is_function = self
            .globals
            .get(&name.norm)
            .is_some_and(|s| s.kind == SymKind::Function);
        if is_function {
            self.clashed.insert(name.norm.clone());
            self.diags.push(
                Diagnostic::error(
                    "L0410",
                    name.span,
                    format!(
                        "`{}` has the same name as a function (names ignore case)",
                        name.text
                    ),
                )
                .with_help("name the value after what it holds, e.g. `move_x__count_i` for the result of `step_x__count_i(...)`"),
            );
        }
        is_function
    }

    fn declare_local(&mut self, name: &Name, sym: Sym) {
        if self.function_name_clash(name) {
            return;
        }
        if self.lookup(&name.norm).is_some() {
            let in_same = self
                .scopes
                .last()
                .is_some_and(|s| s.contains_key(&name.norm));
            if in_same {
                let msg = self.clash_message(name, "is already declared");
                self.err("L0604", name.span, msg);
            } else {
                // A member of an outcome or choice is named in the message.
                if !self.member_clash("L0607", name) {
                    let msg = self.clash_message(name, "shadows a name from an enclosing scope");
                    self.diags.push(
                        Diagnostic::error("L0607", name.span, msg)
                        .with_help(
                            "names ignore case, so this also clashes with any spelling of it outside this block (`LIMIT__COUNT_I` and `limit__count_i` are one name); choose a different name",
                        ),
                    );
                }
                // The clash is reported once. The new name is still declared
                // here, so its uses in this block find it rather than the
                // outer name (or the member), and nothing follows only from
                // the clash (a read-only outer constant, L0606; a global,
                // L0614; a different type; a member's value, L0830).
                self.scopes
                    .last_mut()
                    .expect("scope")
                    .insert(name.norm.clone(), sym);
            }
            return;
        }
        let sym = Sym {
            spelling: name.text.clone(),
            ..sym
        };
        self.scopes
            .last_mut()
            .expect("scope")
            .insert(name.norm.clone(), sym);
    }

    /// L0604's and L0607's message for `name`: when the name it clashes
    /// with is spelled differently, only in case (`SEED__COUNT_I` and
    /// `seed__count_i`), that name is given and why they are one (LN-982).
    fn clash_message(&self, name: &Name, what: &str) -> String {
        match self.lookup(&name.norm).map(|s| s.spelling.as_str()) {
            Some(other) if !other.is_empty() && other != name.text => format!(
                "`{}` {what}: it is `{other}` spelled in another case, and names ignore case, so \
                 they are one name",
                name.text
            ),
            _ => format!("`{}` {what} (names ignore case)", name.text),
        }
    }

    /// The value of a constant whose initializer is constant arithmetic
    /// (`CAPACITY__LITRES_I + 1`), folded now; L0625 if it fails.
    fn const_int(&mut self, init: &Option<Init>, is_const: bool) -> Option<Huge> {
        match (init, is_const) {
            (Some(Init::Expr(e)), true) => self.fold(e),
            _ => None,
        }
    }

    /// Fold a constant expression (`fold_constant`), reporting overflow
    /// and division by zero (L0625). `None` if it is not constant or fails.
    fn fold(&mut self, e: &Expr) -> Option<Huge> {
        let mut divisions = Vec::new();
        constant_divisions(e, &mut divisions);
        for d in divisions {
            self.division(d);
        }
        let value_of = |n: &Name| self.lookup(&n.norm).and_then(|s| s.int_value);
        match fold_whole(e, &value_of)? {
            Ok(v) => Some(v),
            Err((span, msg)) => {
                self.err_help(
                    "L0625",
                    span,
                    msg,
                    "whole numbers are 64-bit, or 128 or 256 bits where a constant needs them: keep constants within -9_223_372_036_854_775_808 to 9_223_372_036_854_775_807 (or their wider range), and divide only by a constant that isn't zero",
                );
                None
            }
        }
    }

    /// A division with no rounding method must be proved exact (R104,
    /// L0717). Bit patterns don't divide (L1010), so they are left to that.
    fn division(&mut self, e: &Expr) {
        let ExprKind::Binary { lhs, rhs, .. } = &e.kind else {
            return;
        };
        let bits = |this: &Self, x: &Expr| {
            matches!(x.kind, ExprKind::Bits(_))
                || this
                    .ty_of(x, true)
                    .unit
                    .is_some_and(|u| u.starts_with("bits"))
        };
        if bits(self, lhs) || bits(self, rhs) {
            return;
        }
        let value_of = |n: &Name| {
            self.lookup(&n.norm)
                .and_then(|s| s.int_value)
                .and_then(|v| v.to_i128())
        };
        if let Some(d) = unproved_division(e, &value_of) {
            self.diags.push(d);
        }
    }

    /// A positive constant size or capacity (R5), folded now. Reports
    /// L0615 (`what` says what must be constant) or L0625.
    fn const_size(&mut self, dim: &Expr, what: &str) -> Option<usize> {
        let before = self.diags.len();
        match self.fold(dim) {
            Some(v) if v > Huge::ZERO => {
                return Some(v.to_i128().map_or(usize::MAX, |v| v as usize))
            }
            _ if self.diags.len() > before => {}
            _ => {
                // A constant worked out while the program runs, from its
                // input, an argument or a call, has no value when compiling
                // (LN-1532): say so, and how a size is written then.
                let mut names = Vec::new();
                names_in_expr(dim, &mut names);
                let late = names.iter().find(|n| {
                    self.lookup(&n.norm).is_some_and(|s| {
                        s.kind == SymKind::Constant && s.int_value.is_none() && s.dims == 0
                    })
                });
                let used = matches!(&dim.kind, ExprKind::Length { used: true, .. });
                // A parameter's `.capacity()` is known only when the program
                // runs (R75): its copy takes its shape (LN-058, LN-1652).
                let param = match &dim.kind {
                    ExprKind::Length { base, used: false } => match &base.kind {
                        ExprKind::Name(n)
                            if self
                                .lookup(&n.norm)
                                .is_some_and(|s| s.kind == SymKind::Param) =>
                        {
                            Some(n.clone())
                        }
                        _ => None,
                    },
                    _ => None,
                };
                if let Some(p) = param {
                    let unit = names::unit(&p.norm).unwrap_or("count_i");
                    self.err_help(
                        "L0615",
                        dim.span,
                        format!(
                            "{what} must be known when compiling, and `{}` is a parameter's length, known only when the program runs",
                            crate::units::show(dim)
                        ),
                        format!(
                            "a copy of the parameter takes its shape, with storage for the most its `-- requires` states: `variable copy__{unit}[same as {0}] := {0};` (LN-058); otherwise declare the most it can need, a constant",
                            p.text
                        ),
                    );
                    return None;
                }
                match (late, used) {
                    (Some(n), _) => self.err_help(
                        "L0615",
                        dim.span,
                        format!(
                            "{what} must be known when compiling, and `{}` is a constant worked out while the program runs",
                            n.text
                        ),
                        "a size can't come from the input: declare the most the input can need, a constant known when compiling (`constant MAX_WIDTH__COUNT_I := 200__count_i;`, then `[MAX_WIDTH__COUNT_I]`), and use the part in use; a constant text's `.capacity()` or `.used()`, and constants made from them, are known (LN-1532)",
                    ),
                    (None, true) => self.err_help(
                        "L0615",
                        dim.span,
                        format!("{what} must be known when compiling, and this text's `.used()` is known only while the program runs"),
                        "use a constant text's `.used()`, or its `.capacity()`, which are known when compiling, or declare the most the input can need, a constant (`[MAX_WIDTH__COUNT_I]`) (LN-1532)",
                    ),
                    (None, false) => self.err_help(
                        "L0615",
                        dim.span,
                        format!("{what} must be a positive constant"),
                        "write a whole number, a constant, a declared array's `.capacity()` (not a parameter's, known only when the program runs), a constant text's `.capacity()` or `.used()`, or arithmetic on them: `CAPACITY__LITRES_I + 1`",
                    ),
                }
            }
        }
        None
    }

    /// The choice a dimension names (`[heading]`, R102), if it names one.
    fn dim_choice(&self, dim: &Expr) -> Option<String> {
        match &dim.kind {
            ExprKind::Name(n) if self.choices.contains_key(&n.norm) => Some(n.norm.clone()),
            _ => None,
        }
    }

    /// The choice of each declared dimension, or empty when none is one.
    fn dim_choices(&self, dims: &[Expr]) -> Vec<Option<String>> {
        let choices: Vec<Option<String>> = dims.iter().map(|d| self.dim_choice(d)).collect();
        if choices.iter().all(Option::is_none) {
            return Vec::new();
        }
        choices
    }

    /// The choices that index the dimensions of an array expression that
    /// remain to be indexed (`None` for a position), as far as known.
    fn expr_choices(&self, e: &Expr) -> Vec<Option<String>> {
        let skip = |v: Vec<Option<String>>, n: usize| v.into_iter().skip(n).collect();
        let of_name = |n: &Name| {
            self.lookup(&n.norm)
                .map_or(Vec::new(), |s| s.choice_dims.clone())
        };
        match &e.kind {
            ExprKind::Name(n) => of_name(n),
            ExprKind::Index { base, indices } => skip(of_name(base), indices.len()),
            ExprKind::Element { base, indices } => skip(self.expr_choices(base), indices.len()),
            ExprKind::Field { base, field } => match self.ty_of(base, true).kind {
                Kind::Record(r) => self
                    .records
                    .get(&r)
                    .and_then(|t| t.fields.iter().find(|f| f.name.norm == field.norm))
                    .map_or(Vec::new(), |f| f.choices.clone()),
                _ => Vec::new(),
            },
            _ => Vec::new(),
        }
    }

    /// The choice's name as declared, and its first member, for messages.
    /// Whether choice `c` is `ordered` (LN-300).
    fn ordered_choice(&self, c: &str) -> bool {
        self.choices.get(c).is_some_and(|t| t.ordered)
    }

    /// L0810's help for ordering a choice that isn't `ordered` (LN-300).
    fn order_help(&self, c: &str) -> String {
        let (text, _) = self.choice_words(c);
        format!("only an ordered choice's members compare by their order: mark the choice in its recipe, `ordered choice {text} {{ ... }}`, listing its members in that order (LN-300)")
    }

    fn choice_words(&self, c: &str) -> (String, String) {
        self.choices
            .get(c)
            .map(|t| {
                (
                    t.text.clone(),
                    t.members.first().map_or(String::new(), |m| m.text.clone()),
                )
            })
            .unwrap_or_else(|| (c.to_string(), String::new()))
    }

    /// One index of `of` (what is indexed: an array, or a row of one).
    /// `choice` is the choice that indexes this dimension (R102), if any:
    /// then the index is a value of that choice. Otherwise it is a
    /// position, written from an anchor (R99).
    fn index_at(&mut self, of: &Expr, i: &Expr, choice: Option<String>) {
        let Some(c) = choice else {
            self.position(of, i, None);
            return;
        };
        self.value(i);
        let t = self.ty_of(i, true);
        let ok = match &t.kind {
            Kind::Choice(k) => *k == c,
            Kind::Unknown => true,
            _ => false,
        };
        if !ok {
            let (text, example) = self.choice_words(&c);
            let shown = crate::units::show(of);
            let desc = self.describe(&t);
            self.err_help(
                "L0828",
                i.span,
                format!(
                    "`{shown}` is indexed by the choice `{text}`, so its index is a `{text}` value, and this is a {desc}"
                ),
                format!(
                    "write a member or a `{text}` value, `{shown}[{example}]`; positions such as `first` don't apply (R102)"
                ),
            );
        }
    }

    /// A position in `of`; `tail` is the rest of the brackets for messages
    /// (` for 7` after a view's start).
    fn position(&mut self, of: &Expr, i: &Expr, tail: Tail) {
        self.value(i);
        let t = self.ty_of(i, true);
        if let Kind::Choice(c) = &t.kind {
            let (text, _) = self.choice_words(c);
            let desc = self.describe(&t);
            self.err_help(
                "L0828",
                i.span,
                format!(
                    "`{}` is indexed by position, and this is a {desc}",
                    crate::units::show(of)
                ),
                format!(
                    "a choice indexes only an array declared with it as a dimension: `variable counts__count_i[{text}] range ? := {{ all := 0 }};` (R102)"
                ),
            );
            return;
        }
        if matches!(t.kind, Kind::Record(_)) {
            let desc = self.describe(&t);
            self.err_help(
                "L0810",
                i.span,
                format!("an index is a position, and this is a {desc}"),
                "a position is written from an anchor: `x[first + i]` (R99)",
            );
            return;
        }
        self.anchored(of, i, tail);
    }

    /// R99: a position is written from an anchor, `first` or `last`,
    /// then optionally `+ term` or
    /// `- term`. L0827 otherwise, with the anchored form to write; L0907
    /// for `first + x.capacity() - k`, which is `last - k + 1__count_i`.
    fn anchored(&mut self, of: &Expr, i: &Expr, tail: Tail) {
        if self.is_anchored(i) {
            self.position_in_count(of, i, tail);
            match &i.kind {
                ExprKind::Binary {
                    op: BinOp::Add,
                    lhs,
                    rhs,
                } if matches!(lhs.kind, ExprKind::First) => {
                    self.lint_length_index(of, rhs, i);
                }
                // `first + x.capacity() - k`, read left to right (LN-1655).
                ExprKind::Binary {
                    op: BinOp::Sub,
                    lhs,
                    rhs,
                } => {
                    if let ExprKind::Binary {
                        op: BinOp::Add,
                        lhs: anchor,
                        rhs: length,
                    } = &lhs.kind
                    {
                        if matches!(anchor.kind, ExprKind::First) {
                            let inner = Expr {
                                id: crate::ast::NodeId::NONE,
                                span: i.span,
                                kind: ExprKind::Binary {
                                    op: BinOp::Sub,
                                    lhs: length.clone(),
                                    rhs: rhs.clone(),
                                },
                            };
                            self.lint_length_index(of, &inner, i);
                        }
                    }
                }
                _ => {}
            }
            return;
        }
        let shown = crate::units::show(of);
        let written = crate::units::show(i);
        let better = match self.last_form(of, i) {
            Some(b) => b,
            None => anchored_text(i),
        };
        let (written_tail, better_tail) = (tail_text(&written, tail), tail_text(&better, tail));
        // `x[first + loop_x.restarts()]`: a pass number is a count, not an
        // anchor (LN-316), so the reader needn't know it starts at 0.
        let restarts = match &i.kind {
            ExprKind::Restarts(c) => Some(c),
            ExprKind::Binary {
                op: BinOp::Add | BinOp::Sub,
                lhs,
                ..
            } => match &lhs.kind {
                ExprKind::Restarts(c) => Some(c),
                _ => None,
            },
            _ => None,
        };
        // `x[x.used() - 1]`: `.used()` was an anchor while text was padded;
        // positions are now inside the used part, so `last` is its end
        // (LN-231).
        let mut left = i;
        while let ExprKind::Binary {
            op: BinOp::Add | BinOp::Sub,
            lhs,
            ..
        } = &left.kind
        {
            left = lhs;
        }
        if let ExprKind::Length { base, used: true } = &left.kind {
            if !matches!(self.ty_of(base, true).kind, Kind::Collection(..)) {
                self.err_help(
                    "L0246",
                    i.span,
                    format!(
                        "`{shown}[{written}{written_tail}]`: `.used()` is no longer an anchor (LN-231)"
                    ),
                    format!(
                        "positions are inside the used part, so its last character is `{shown}[last]`, and one before it `{shown}[last - 1__count_i]`; the anchors are `first` and `last`, plus or minus a count"
                    ),
                );
                return;
            }
        }
        if let Some(c) = restarts {
            self.err_help(
                "L0827",
                i.span,
                format!(
                    "`{shown}[{written}{written_tail}]`: `{}.restarts()` is a count of passes, not an anchor (R99)",
                    c.text
                ),
                format!(
                    "write `{shown}[{better}{better_tail}]`: positions count from `first`, so nobody needs to know where counting starts"
                ),
            );
            return;
        }
        self.err_help(
            "L0827",
            i.span,
            format!(
                "`{shown}[{written}{written_tail}]`: a position is written from an anchor (R99), so there is no 0-or-1 question"
            ),
            format!(
                "write `{shown}[{better}{better_tail}]`; the anchors are `first` and `last`, plus or minus a count"
            ),
        );
    }

    /// L0826: the count after an anchor holds a position, `first` or
    /// `last` (`x[first + (first + w)]`), so the anchor is counted twice.
    /// Positions inside another index or a call are their own.
    fn position_in_count(&mut self, of: &Expr, i: &Expr, tail: Tail) {
        fn position(e: &Expr) -> Option<&Expr> {
            match &e.kind {
                ExprKind::First | ExprKind::Last { .. } => Some(e),
                ExprKind::Binary { lhs, rhs, .. } => position(lhs).or_else(|| position(rhs)),
                ExprKind::Unary { operand, .. } => position(operand),
                _ => None,
            }
        }
        // The anchor and the counts after it: the left end of a chain of
        // `+` and `-` (LN-1655), and each operand after it.
        let mut counts = Vec::new();
        let mut at = i;
        while let ExprKind::Binary {
            op: op @ (BinOp::Add | BinOp::Sub),
            lhs,
            rhs,
        } = &at.kind
        {
            counts.push((*op, &**rhs));
            at = lhs;
        }
        counts.reverse();
        let anchor = at;
        let Some((op, count, inner)) = counts
            .iter()
            .find_map(|(op, c)| position(c).map(|p| (*op, *c, p)))
        else {
            return;
        };
        let word = if matches!(inner.kind, ExprKind::First) {
            "first"
        } else {
            "last"
        };
        let show = crate::units::show;
        // The same chain with the second anchor taken out of its count
        // (`first + (first + w) - 1` is `first + w - 1`), each count
        // after the anchor in the order written.
        let better = match strip_first(count) {
            Some((negative, rest)) => {
                let grouped = |e: &Expr| match &e.kind {
                    ExprKind::Binary { .. } => format!("({})", show(e)),
                    _ => show(e),
                };
                let mut fixed = show(anchor);
                for (o, c) in &counts {
                    if std::ptr::eq(*c, count) {
                        let sign = match (op, negative) {
                            (BinOp::Add, false) | (BinOp::Sub, true) => "+",
                            _ => "-",
                        };
                        // Added, a chain of `+` and `-` goes on as it is.
                        let shown = match (&rest.kind, sign) {
                            (
                                ExprKind::Binary {
                                    op: BinOp::Add | BinOp::Sub,
                                    ..
                                },
                                "+",
                            ) => show(&rest),
                            _ => grouped(&rest),
                        };
                        fixed.push_str(&format!(" {sign} {shown}"));
                    } else {
                        fixed.push_str(&format!(" {} {}", o.symbol(), grouped(c)));
                    }
                }
                format!("write `{}[{fixed}{}]`", show(of), tail_text(&fixed, tail))
            }
            None => {
                "write the count alone after the anchor: `x[first + w - 1__count_i]`".to_string()
            }
        };
        self.err_help(
            "L0826",
            inner.span,
            format!(
                "`{}[{}{}]` counts from `{}` and then from `{word}` again: after the anchor comes a count, not a position (R99)",
                show(of),
                show(i),
                tail_text(&show(i), tail),
                show(anchor)
            ),
            better,
        );
    }

    /// An anchor, or an anchor plus or minus counts, read left to right:
    /// `first + y + 1__count_i`, `first + w - 1__count_i`.
    fn is_anchored(&self, e: &Expr) -> bool {
        // A position held in a value is its own anchor (LN-1013).
        let is_anchor = |e: &Expr| {
            matches!(&e.kind, ExprKind::First | ExprKind::Last { .. }) || e.is_index_value()
        };
        // The left end of a chain of `+` and `-`, which reads left to right
        // (LN-1655), so `(first + i) - 1__count_i` is `first + i -
        // 1__count_i`, an index minus a count (LN-1648).
        let mut left = e;
        while let ExprKind::Binary {
            op: BinOp::Add | BinOp::Sub,
            lhs,
            ..
        } = &left.kind
        {
            left = lhs;
        }
        is_anchor(left)
    }

    /// `x[x.capacity() - k]` written from `last`: `x[last - k + 1__count_i]`.
    fn last_form(&self, of: &Expr, index: &Expr) -> Option<String> {
        let ExprKind::Binary {
            op: BinOp::Sub,
            lhs,
            rhs,
        } = &index.kind
        else {
            return None;
        };
        let ExprKind::Length { base, used: false } = &lhs.kind else {
            return None;
        };
        if !same_place(base, of) {
            return None;
        }
        Some(match &rhs.kind {
            ExprKind::Int(k) if k == "1" => "last".to_string(),
            ExprKind::Int(k) => match k.parse::<i64>() {
                Ok(n) if n > 1 => format!("last - {}__count_i", n - 1),
                _ => format!("last - {k} + 1__count_i"),
            },
            // A chain of `+` and `-` reads left to right (LN-1655, LN-1691):
            // only another operator is grouped.
            _ => format!("last - {} + 1__count_i", grouped_count(rhs)),
        })
    }

    // ----- recipes: records and choices --------------------------------------

    /// Tag diagnostics pushed since `from` with the recipe they belong to.
    fn tag(&mut self, from: usize, file: &Option<String>) {
        if file.is_some() {
            for d in &mut self.diags[from..] {
                d.file.clone_from(file);
            }
        }
    }

    fn check_type_name(&mut self, name: &Name) -> bool {
        if !names::check_shape(&name.text, name.span, &mut self.diags) {
            return false;
        }
        if name.norm.contains("__") || names::context_prefix(&name.norm).is_some() {
            self.err_help(
                "L0803",
                name.span,
                format!("`{}` is not a type name", name.text),
                "type names are lower case words with single underscores, e.g. `wheel_state`",
            );
            return false;
        }
        names::check_type_case(&name.text, name.span, &mut self.diags);
        if self.is_type(&name.norm) {
            self.err(
                "L0604",
                name.span,
                format!(
                    "type `{}` is already declared (names ignore case)",
                    name.text
                ),
            );
            return false;
        }
        true
    }

    /// `type wire_name is text[2__count_i];` (R95): a type name, lower case like
    /// every type (LN-1317, a warning otherwise), that reads as a unit
    /// (`name__wire_name`), made from `text` with a positive size.
    fn check_text_type(&mut self, t: &TextTypeDecl) {
        if !names::check_shape(&t.name.text, t.name.span, &mut self.diags) {
            return;
        }
        let norm = &t.name.norm;
        let reserved = names::NON_NUMERIC_UNITS.contains(&norm.as_str())
            || names::collection(norm).is_some()
            || names::nullable_base(norm).is_some()
            || ["_i", "_q", "_r", "_f"].iter().any(|s| norm.ends_with(s));
        let problem = if norm.contains("__") || names::context_prefix(norm).is_some() {
            Some(format!("`{}` is not a type name", t.name.text))
        } else if reserved {
            Some(format!(
                "`{}` reads as a built-in unit, a representation letter, or a collection kind",
                t.name.text
            ))
        } else {
            None
        };
        if let Some(msg) = problem {
            self.err_help(
                "L0819",
                t.name.span,
                msg,
                "e.g. `type wire_name is text[2__count_i];`, then `name__wire_name`",
            );
            return;
        }
        names::check_type_case(&t.name.text, t.name.span, &mut self.diags);
        if self.is_type(norm) {
            self.err(
                "L0604",
                t.name.span,
                format!(
                    "type `{}` is already declared (names ignore case)",
                    t.name.text
                ),
            );
            return;
        }
        if t.base.norm != "text" {
            self.err_help(
                "L0819",
                t.base.span,
                format!("a named type is made from `text`, not `{}`", t.base.text),
                "named number types with ranges come later; for now write `type name is text[16__count_i];`",
            );
        }
        let size = match &t.size.kind {
            ExprKind::Int(s) => s.parse::<usize>().ok().filter(|&n| n > 0),
            _ => None,
        };
        if size.is_none() {
            self.err_help(
                "L0819",
                t.size.span,
                "a named text type's size is a positive whole number",
                "recipes have no constants yet: write the size, e.g. `text[16__count_i]`",
            );
        }
        self.texts.insert(norm.clone(), size.unwrap_or(1));
    }

    /// Declare the records, choices, and named text types from recipes,
    /// and check them.
    fn check_types(&mut self, program: &Program) {
        // Names first, so fields may use any type.
        for item in &program.items {
            let start = self.diags.len();
            match item {
                Item::TextType(t) => {
                    self.check_text_type(t);
                    self.tag(start, &t.file);
                }
                Item::Record(r) => {
                    if self.check_type_name(&r.name) {
                        self.records.insert(
                            r.name.norm.clone(),
                            RecordTy {
                                text: r.name.text.clone(),
                                fields: Vec::new(),
                            },
                        );
                    }
                    self.tag(start, &r.file);
                }
                Item::Choice(c) => {
                    if self.check_type_name(&c.name) {
                        self.choices.insert(
                            c.name.norm.clone(),
                            ChoiceTy {
                                text: c.name.text.clone(),
                                members: c.members.clone(),
                                ordered: c.ordered,
                            },
                        );
                    }
                    self.tag(start, &c.file);
                }
                Item::Outcome(o) => {
                    if self.check_type_name(&o.name) {
                        self.outcomes.insert(
                            o.name.norm.clone(),
                            OutcomeTy {
                                text: o.name.text.clone(),
                                members: o.members.iter().map(|m| m.name.clone()).collect(),
                                payloads: Vec::new(),
                            },
                        );
                    }
                    self.tag(start, &o.file);
                }
                _ => {}
            }
        }
        for item in &program.items {
            let start = self.diags.len();
            match item {
                Item::Record(r) => {
                    self.check_record(r);
                    self.tag(start, &r.file);
                }
                Item::Choice(c) => {
                    self.check_choice(c);
                    self.tag(start, &c.file);
                }
                Item::Outcome(o) => {
                    self.check_outcome(o);
                    self.tag(start, &o.file);
                }
                _ => {}
            }
        }
        // Encodings, once every choice is known (R80, R122).
        let mut encoded: HashMap<(String, String), Span> = HashMap::new();
        let declared_in: HashMap<&str, (&Name, &Option<String>)> = program
            .items
            .iter()
            .filter_map(|i| match i {
                Item::Choice(c) => Some((c.name.norm.as_str(), (&c.name, &c.file))),
                Item::Record(r) => Some((r.name.norm.as_str(), (&r.name, &r.file))),
                _ => None,
            })
            .collect();
        for item in &program.items {
            if let Item::Encoding(e) = item {
                let start = self.diags.len();
                if self.encoded_by_owner(e, &declared_in) {
                    self.check_encoding(e, &mut encoded);
                }
                self.tag(start, &e.file);
            }
        }
        // A record or outcome may not contain itself (its size would be
        // infinite).
        for item in &program.items {
            let (name, file, what) = match item {
                Item::Record(r) => (&r.name, &r.file, "record"),
                Item::Outcome(o) => (&o.name, &o.file, "outcome"),
                _ => continue,
            };
            let mut seen = vec![name.norm.clone()];
            let mut path = Vec::new();
            if self.contains_record(&name.norm, &name.norm, &mut seen, &mut path) {
                let start = self.diags.len();
                self.err_help(
                    "L0803",
                    name.span,
                    format!(
                        "{what} `{}` contains itself ({} -> {})",
                        name.text,
                        name.text,
                        path.join(" -> ")
                    ),
                    "all memory is static (R5): keep the inner value in an array of a fixed size instead",
                );
                self.tag(start, file);
            }
        }
    }

    fn contains_record(
        &self,
        target: &str,
        at: &str,
        seen: &mut Vec<String>,
        path: &mut Vec<String>,
    ) -> bool {
        let fields: Vec<FieldTy> = match (self.records.get(at), self.outcomes.get(at)) {
            (Some(rec), _) => rec.fields.clone(),
            (None, Some(o)) => o.payloads.iter().flatten().cloned().collect(),
            (None, None) => return false,
        };
        for f in &fields {
            if let Kind::Record(inner) | Kind::Outcome(inner) = &f.kind {
                path.push(f.name.text.clone());
                if inner == target {
                    return true;
                }
                if !seen.contains(inner) {
                    seen.push(inner.clone());
                    if self.contains_record(target, inner, seen, path) {
                        return true;
                    }
                }
                path.pop();
            }
        }
        false
    }

    fn check_record(&mut self, r: &RecordDecl) {
        if r.fields.is_empty() {
            self.err(
                "L0803",
                r.name.span,
                format!("record `{}` has no fields", r.name.text),
            );
        }
        let mut fields: Vec<FieldTy> = Vec::new();
        for f in &r.fields {
            self.check_value_name(&f.name, false);
            let mut sizes = Vec::new();
            for dim in &f.dims {
                if let ExprKind::Int(s) = &dim.kind {
                    sizes.extend(s.parse::<usize>().ok());
                } else if let Some(c) = self.dim_choice(dim) {
                    sizes.push(self.choices.get(&c).map_or(1, |c| c.members.len().max(1)));
                }
                let ok = matches!(&dim.kind, ExprKind::Int(s) if s.parse::<i128>().is_ok_and(|v| v > 0))
                    || self.dim_choice(dim).is_some();
                if !ok {
                    self.err_help(
                        "L0615",
                        dim.span,
                        "a field's array size must be a positive whole number or a choice",
                        "recipes have no constants yet: write the size, e.g. `history__count_i[8__count_i];`, or the choice that indexes it, `registers__count_i[register];` (R102)",
                    );
                }
            }
            if let Some(n) = self.text_size(&f.name.norm) {
                sizes.push(n);
            }
            self.within_limits(&f.name, &sizes);
            if fields.iter().any(|g| g.name.norm == f.name.norm) {
                self.err(
                    "L0604",
                    f.name.span,
                    format!(
                        "field `{}` is already declared (names ignore case)",
                        f.name.text
                    ),
                );
                continue;
            }
            if names::collection_of(&f.name.norm).is_some() {
                self.err_help(
                    "L0820",
                    f.name.span,
                    format!(
                        "field `{}` is a collection, which a record can't hold yet",
                        f.name.text
                    ),
                    "declare the collection as a variable, and pass it beside the record",
                );
            }
            let (kind, nullable, unit) = self.name_ty(&f.name.norm);
            let mut sizes: Vec<usize> = f
                .dims
                .iter()
                .map(|d| match (&d.kind, self.dim_choice(d)) {
                    (_, Some(c)) => self.choices[&c].members.len().max(1),
                    (ExprKind::Int(s), None) => s.parse::<usize>().unwrap_or(1).max(1),
                    _ => 1,
                })
                .collect();
            let choices = self.dim_choices(&f.dims);
            // A named text type is an array of its characters (R95).
            if let Some(n) = self.text_size(&f.name.norm) {
                sizes.push(n);
            }
            fields.push(FieldTy {
                name: f.name.clone(),
                dims: sizes.len(),
                sizes,
                choices,
                kind,
                nullable,
                unit,
            });
        }
        if let Some(rec) = self.records.get_mut(&r.name.norm) {
            if rec.text == r.name.text && rec.fields.is_empty() {
                rec.fields = fields;
            }
        }
    }

    fn check_choice(&mut self, c: &ChoiceDecl) {
        if c.members.is_empty() {
            self.err(
                "L0803",
                c.name.span,
                format!("choice `{}` has no members", c.name.text),
            );
        }
        for m in &c.members {
            if !names::check_shape(&m.text, m.span, &mut self.diags) {
                continue;
            }
            if names::unit(&m.norm) != Some(c.name.norm.as_str()) {
                let stem = m.text.split("__").next().unwrap_or(&m.text);
                self.err_help(
                    "L0804",
                    m.span,
                    format!(
                        "member `{}` must end with `__{}`, the choice's name",
                        m.text,
                        c.name.text.to_ascii_uppercase()
                    ),
                    format!(
                        "write `{}__{}`",
                        stem.to_ascii_uppercase(),
                        c.name.text.to_ascii_uppercase()
                    ),
                );
                continue;
            }
            names::check_case(&m.text, true, m.span, &mut self.diags);
            let sym = Sym::value(SymKind::Constant, 0, true, None).typed((
                Kind::Choice(c.name.norm.clone()),
                false,
                Some(c.name.norm.clone()),
            ));
            self.declare_global(m, sym);
        }
    }

    /// `encoding head_status exit_code { SUCCESS__HEAD_STATUS := 0, ... }`
    /// (R80, R122, LN-301): a declared choice or record, one encoding of it
    /// at each boundary. A record's is a bit layout, which `bitpack.rs`
    /// checks. A choice's lists every member exactly once, each with a
    /// value the boundary can carry: at `exit_code`, 0 to 255, and members
    /// may share one; at any other boundary (a bit encoding's, LN-276), a
    /// whole number of 0 or more, every code once, and `null := 3__count_i,` lines
    /// for codes that decode to `null`.
    /// LN-1161: a `.liner` encodes only the choices it declares, and a
    /// choice declared in a `.liner` is encoded only there, so its
    /// encoding goes wherever the choice is imported and no importer
    /// gives it another. A record's bit encoding stays in a recipe.
    fn encoded_by_owner(
        &mut self,
        e: &EncodingDecl,
        declared_in: &HashMap<&str, (&Name, &Option<String>)>,
    ) -> bool {
        let is_liner = |f: &Option<String>| f.as_ref().is_some_and(|f| f.ends_with(".liner"));
        let Some(&(name, file)) = declared_in.get(e.of.norm.as_str()) else {
            return true;
        };
        let record = self.records.contains_key(&e.of.norm);
        let (msg, help) = if is_liner(&e.file) && record {
            (
                format!(
                    "`{}` is a record: a `.liner` holds the encodings of its choices only",
                    name.text
                ),
                "put a record's bit encoding in a recipe".to_string(),
            )
        } else if is_liner(&e.file) && file != &e.file {
            (
                format!(
                    "`{}` isn't declared in this `.liner`: a `.liner` encodes only the choices it declares",
                    name.text
                ),
                match file {
                    Some(f) => format!("encode `{}` where it is declared, in `{f}`", name.text),
                    None => format!("encode `{}` where it is declared", name.text),
                },
            )
        } else if is_liner(file) && file != &e.file {
            let f = file.as_deref().unwrap_or("its `.liner`");
            (
                format!(
                    "`{}` is declared in `{f}`, and only its module encodes it",
                    name.text
                ),
                format!(
                    "move this encoding into `{f}`, beside the choice: it comes with the choice to every importer"
                ),
            )
        } else {
            return true;
        };
        self.err_help("L0280", e.of.span, msg, help);
        false
    }

    fn check_encoding(&mut self, e: &EncodingDecl, encoded: &mut HashMap<(String, String), Span>) {
        let is_record = self.records.contains_key(&e.of.norm);
        let Some(choice) = self.choices.get(&e.of.norm).cloned() else {
            if is_record {
                self.check_encoding_once(e, encoded, "record");
                return;
            }
            let what = if self.outcomes.contains_key(&e.of.norm) {
                "is an outcome"
            } else {
                "is not declared"
            };
            self.err_help(
                "L0836",
                e.of.span,
                format!(
                    "`{}` {what}: an encoding encodes a choice or a record",
                    e.of.text
                ),
                "declare the choice in a recipe, `choice head_status {`, then each member on a line of its own (`SUCCESS__HEAD_STATUS,`), then `}`, and then its encoding",
            );
            return;
        };
        if !self.check_encoding_once(e, encoded, "choice") {
            return;
        }
        let exit_code = e.target.norm == EXIT_CODE;
        if let Some(word) = e.frame.first() {
            self.err_help(
                "L0836",
                word.name.span,
                format!(
                    "`{}` is a line of a record's bit encoding, and `{}` is a choice",
                    word.name.text, choice.text
                ),
                "a choice's encoding gives each member its value, `SUCCESS__HEAD_STATUS := 0,`, one per line",
            );
        }
        if let Some(field) = e.fields.first() {
            self.err_help(
                "L0836",
                field.span,
                format!(
                    "a choice's encoding gives values, not bits: `{}` is a choice",
                    choice.text
                ),
                "where a choice's bits go is a line of the record that holds it; here, give each member its value, `SUCCESS__HEAD_STATUS := 0,`",
            );
        }
        if exit_code {
            if let Some(null) = e.nulls.first() {
                self.err_help(
                    "L0836",
                    null.span,
                    "an exit code can't stand for `null`",
                    "the main procedure gives a member of the choice, never `null`: drop this line",
                );
            }
        }
        // Each code has one meaning when it is decoded (LN-276).
        let mut codes: HashMap<i128, String> = HashMap::new();
        let mut code = |this: &mut Self, value: Option<i128>, at: Span, what: String| {
            let Some(v) = value.filter(|v| *v >= 0) else {
                this.err_help(
                    "L0836",
                    at,
                    format!("{what} is encoded as a negative or overlong number"),
                    "a code is the raw bits read as a whole number of 0 or more",
                );
                return;
            };
            if let Some(first) = codes.get(&v) {
                this.err_help(
                    "L0836",
                    at,
                    format!("{what} has the code {v}, which {first} already has"),
                    "a code decodes to one value, so each is written once; give one of them another code",
                );
                return;
            }
            codes.insert(v, what);
        };
        if !exit_code {
            for m in &e.members {
                code(self, m.value, m.value_span, format!("`{}`", m.name.text));
            }
            for n in &e.nulls {
                code(self, n.value, n.value_span, "`null`".to_string());
            }
        }
        self.check_code_bases(e, exit_code);
        let mut seen: HashMap<String, Span> = HashMap::new();
        for m in &e.members {
            if !choice.members.iter().any(|c| c.norm == m.name.norm) {
                self.err_help(
                    "L0836",
                    m.name.span,
                    format!("`{}` is not a member of `{}`", m.name.text, choice.text),
                    format!(
                        "its members are {}",
                        choice
                            .members
                            .iter()
                            .map(|c| format!("`{}`", c.text))
                            .collect::<Vec<_>>()
                            .join(", ")
                    ),
                );
                continue;
            }
            if let Some(first) = seen.get(&m.name.norm) {
                self.err_help(
                    "L0836",
                    m.name.span,
                    format!(
                        "`{}` is encoded twice (first on line {})",
                        m.name.text, first.line
                    ),
                    "each member has one value: drop one",
                );
                continue;
            }
            seen.insert(m.name.norm.clone(), m.name.span);
            if exit_code && !m.value.is_some_and(|v| (0..=255).contains(&v)) {
                self.err_help(
                    "L0836",
                    m.value_span,
                    format!(
                        "`{}` is encoded as an exit code beyond 0 to 255",
                        m.name.text
                    ),
                    "operating systems keep 8 bits of a process's exit status, so an exit code is 0 to 255",
                );
            }
        }
        let missing: Vec<String> = choice
            .members
            .iter()
            .filter(|c| !seen.contains_key(&c.norm))
            .map(|c| format!("`{}`", c.text))
            .collect();
        if !missing.is_empty() {
            self.err_help(
                "L0836",
                e.of.span,
                format!(
                    "the `{}` encoding of `{}` must give every member a value: missing {}",
                    e.target.text,
                    choice.text,
                    missing.join(", ")
                ),
                if exit_code {
                    "list each member once, `MEMBER__CHOICE := 0,`, one per line; members may share a value"
                } else {
                    "list each member once, `MEMBER__CHOICE := 0,`, one per line, each with its own code"
                },
            );
        }
    }

    /// One encoding of a type at each boundary (R80): the first is
    /// recorded, a second is L0836. `exit_code` encodes a choice only.
    /// L0837 (LN-985): a choice's raw codes are written in binary or hex,
    /// never decimal, since they are bits; an exit code is a process
    /// status number, and is written in decimal. The help gives the
    /// binary form, as wide as the encoding's widest code
    /// (`PARK__GEAR_STATE := 0b00,` beside `null := 0b11,`).
    fn check_code_bases(&mut self, e: &EncodingDecl, exit_code: bool) {
        let lines = e
            .members
            .iter()
            .map(|m| (m.name.text.as_str(), m.value, m.value_span, m.decimal))
            .chain(
                e.nulls
                    .iter()
                    .map(|n| ("null", n.value, n.value_span, n.decimal)),
            );
        let width = e
            .members
            .iter()
            .map(|m| m.value)
            .chain(e.nulls.iter().map(|n| n.value))
            .flatten()
            .filter(|v| *v >= 0)
            .map(|v| 128 - v.leading_zeros())
            .max()
            .unwrap_or(1)
            .max(1) as usize;
        let mut problems = Vec::new();
        for (name, value, span, decimal) in lines {
            let Some(v) = value.filter(|v| *v >= 0) else {
                continue;
            };
            if exit_code && name == "null" {
                continue;
            }
            if exit_code && !decimal {
                problems.push((
                    span,
                    format!("`{name}`'s exit code is written in binary or hex, and an exit code is a process status number, written in decimal"),
                    format!("write `{name} := {v},` (LN-985)"),
                ));
            } else if !exit_code && decimal {
                let digits = format!("{v:0width$b}");
                let binary = crate::lexer::grouped(&digits, 4);
                let hex = crate::lexer::grouped(&format!("{v:X}"), 4);
                problems.push((
                    span,
                    format!("`{name}`'s raw code is written in decimal, and a raw code is bits, written in binary or hex"),
                    format!("write `{name} := 0b{binary},` (or in hex, `0x{hex}`) (LN-985)"),
                ));
            }
        }
        for (span, msg, help) in problems {
            self.err_help("L0837", span, msg, help);
        }
    }

    fn check_encoding_once(
        &mut self,
        e: &EncodingDecl,
        encoded: &mut HashMap<(String, String), Span>,
        kind: &str,
    ) -> bool {
        if kind == "record" && e.target.norm == EXIT_CODE {
            self.err_help(
                "L0836",
                e.target.span,
                format!("`exit_code` encodes a choice, and `{}` is a record", e.of.text),
                "a program's status is a member of a choice (R122); a record's encoding is a bit layout at a boundary of its own, such as `encoding wheel_speed chassis_can { ... }`",
            );
            return false;
        }
        let key = (e.target.norm.clone(), e.of.norm.clone());
        if let Some(first) = encoded.get(&key) {
            self.err_help(
                "L0836",
                e.of.span,
                format!(
                    "`{}` already has an `{}` encoding (line {})",
                    e.of.text, e.target.text, first.line
                ),
                format!("a {kind} has one encoding at each boundary: merge them"),
            );
            return false;
        }
        encoded.insert(key, e.of.span);
        true
    }

    /// `outcome parsed_line { WIRE__PARSED_LINE gives instruction__instruction,
    /// MALFORMED__PARSED_LINE, }` (R38): members named like a choice's, each
    /// with payloads (none, one, or several in parentheses), each a value of
    /// any type a record field may hold, arrays included.
    fn check_outcome(&mut self, o: &OutcomeDecl) {
        if o.members.is_empty() {
            self.err(
                "L0803",
                o.name.span,
                format!("outcome `{}` has no members", o.name.text),
            );
        }
        let mut payloads: Vec<Vec<FieldTy>> = Vec::new();
        for m in &o.members {
            let mut given: Vec<FieldTy> = Vec::new();
            for p in &m.payloads {
                let before: Vec<FieldTy> =
                    payloads.iter().flatten().chain(&given).cloned().collect();
                if let Some(f) = self.check_payload(o, p, &before) {
                    given.push(f);
                }
            }
            payloads.push(given);
            if !names::check_shape(&m.name.text, m.name.span, &mut self.diags) {
                continue;
            }
            if names::unit(&m.name.norm) != Some(o.name.norm.as_str()) {
                let stem = m.name.text.split("__").next().unwrap_or(&m.name.text);
                self.err_help(
                    "L0804",
                    m.name.span,
                    format!(
                        "member `{}` must end with `__{}`, the outcome's name",
                        m.name.text,
                        o.name.text.to_ascii_uppercase()
                    ),
                    format!(
                        "write `{}__{}`",
                        stem.to_ascii_uppercase(),
                        o.name.text.to_ascii_uppercase()
                    ),
                );
                continue;
            }
            names::check_case(&m.name.text, true, m.name.span, &mut self.diags);
            let sym = Sym::value(SymKind::Constant, 0, true, None).typed((
                Kind::Outcome(o.name.norm.clone()),
                false,
                Some(o.name.norm.clone()),
            ));
            let before = self.globals.contains_key(&m.name.norm);
            self.declare_global(&m.name, sym);
            if !before && self.globals.contains_key(&m.name.norm) {
                self.outcome_members.insert(
                    m.name.norm.clone(),
                    (o.name.norm.clone(), payloads.len() - 1),
                );
            }
        }
        if let Some(t) = self.outcomes.get_mut(&o.name.norm) {
            if t.text == o.name.text && t.payloads.is_empty() {
                t.payloads = payloads;
            }
        }
    }

    /// A member's payload: a value named like a record field, with constant
    /// sizes if it is an array.
    fn check_payload(
        &mut self,
        o: &OutcomeDecl,
        payload: &Payload,
        before: &[FieldTy],
    ) -> Option<FieldTy> {
        let p = &payload.name;
        self.check_value_name(p, false);
        for dim in &payload.dims {
            if !matches!(&dim.kind, ExprKind::Int(s) if s.parse::<i128>().is_ok_and(|v| v > 0)) {
                self.err_help(
                    "L0615",
                    dim.span,
                    "a payload's array size must be a positive whole number",
                    "recipes have no constants yet: write the size, e.g. `gives data__byte[65_536__count_i]`",
                );
            }
        }
        let unit = names::unit(&p.norm).unwrap_or("");
        let collection = names::collection(unit).is_some();
        let problem = if collection && payload.dims.len() != 1 {
            // A collection payload's capacity is fixed where the outcome
            // is declared, as a declaration's is (LN-1105).
            Some(format!(
                "a collection payload has one capacity in brackets, as a declared collection has: `{}[1_000]`",
                p.text
            ))
        } else if unit == "text" {
            Some(
                "a payload text needs a length: declare a named text type in a recipe, `type wire_name is text[2__count_i];`"
                    .to_string(),
            )
        } else if before.iter().any(|f| f.name.norm == p.norm) {
            Some(format!(
                "`{}` already gives `{}`: each payload has its own name",
                o.name.text, p.text
            ))
        } else {
            None
        };
        if let Some(msg) = problem {
            self.err_help(
                "L0829",
                p.span,
                msg,
                "a member gives values named like record fields: `NAME__OUTCOME gives value__unit,`, or `NAME__OUTCOME gives (a__unit, b__unit),`",
            );
            return None;
        }
        let (kind, nullable, unit) = self.name_ty(&p.norm);
        let mut sizes: Vec<usize> = payload
            .dims
            .iter()
            .map(|d| match &d.kind {
                ExprKind::Int(s) => s.parse::<usize>().unwrap_or(1).max(1),
                _ => 1,
            })
            .collect();
        if collection {
            // One value: its capacity is no dimension.
            self.within_limits(p, &sizes);
            sizes.clear();
        }
        if let Some(n) = self.text_size(&p.norm) {
            sizes.push(n);
        }
        Some(FieldTy {
            name: p.clone(),
            dims: sizes.len(),
            sizes,
            choices: Vec::new(),
            kind,
            nullable,
            unit,
        })
    }

    // ----- program --------------------------------------------------------

    pub fn check_program(&mut self, program: &Program) {
        self.evaluate = program.evaluate;
        // Pass 0: records, choices, and outcomes from recipes.
        self.check_types(program);
        // Imported items come first, so a local name that clashes with one
        // says so (L0846).
        for imp in &program.imported {
            self.declare_imported(&imp.module, &imp.item);
        }
        // Pass 1: declare all globals so functions can be used before their
        // definition.
        for item in &program.items {
            match item {
                Item::Decl(d) => {
                    self.check_value_name(&d.name, d.is_const);
                    let const_value = self.const_int(&d.init, d.is_const);
                    let kind = if d.is_const {
                        SymKind::Constant
                    } else {
                        SymKind::Variable
                    };
                    let sym = Sym::value(
                        kind,
                        self.value_dims(&d.name.norm, d.dims.len()),
                        true,
                        const_value,
                    )
                    .typed(self.ordered(self.name_ty(&d.name.norm), &d.order))
                    .indexed_by(self.dim_choices(&d.dims));
                    self.declare_global(&d.name, sym);
                }
                Item::Function(f) => {
                    let shaped = names::check_shape(&f.name.text, f.name.span, &mut self.diags);
                    names::check_case(&f.name.text, false, f.name.span, &mut self.diags);
                    // R66: functions carry their result's unit; a procedure
                    // carries one if it gives a result (R37), and none if
                    // it gives nothing.
                    let has_unit = f.name.norm.contains("__");
                    if shaped && has_unit && f.result.is_some() && f.is_procedure {
                        self.check_procedure_name(&f.name);
                    } else if shaped && has_unit && f.result.is_some() {
                        self.check_representation(&f.name);
                    }
                    if !f.is_procedure && !has_unit {
                        self.diags.push(
                            Diagnostic::error(
                                "L0405",
                                f.name.span,
                                format!("function `{}` must carry its result's unit", f.name.text),
                            )
                            .with_help(format!(
                                "e.g. `{}__count_i` (a whole number) or `{}__flag`",
                                f.name.text, f.name.text
                            )),
                        );
                    }
                    if let Some(prefix) = names::context_prefix(&f.name.norm) {
                        self.err(
                            "L0402",
                            f.name.span,
                            format!("the `{prefix}` prefix is reserved for contexts"),
                        );
                    }
                    let mut sym = Sym::callable(f.is_procedure, f.result.is_some(), f.params.len());
                    sym.params = f
                        .params
                        .iter()
                        .map(|p| {
                            (
                                p.name.text.clone(),
                                self.ordered_ty(
                                    self.name_full_ty(
                                        &p.name.norm,
                                        self.value_dims(&p.name.norm, p.dims.len()),
                                    ),
                                    &p.order,
                                ),
                            )
                        })
                        .collect();
                    if f.result.is_some() {
                        sym = sym.typed(self.ordered(self.name_ty(&f.name.norm), &f.result_order));
                    }
                    self.declare_global(&f.name, sym);
                }
                Item::Record(_)
                | Item::Choice(_)
                | Item::TextType(_)
                | Item::Unit(_)
                | Item::Outcome(_)
                | Item::Encoding(_) => {}
            }
        }
        // Pass 2: check bodies and initializers.
        for item in &program.items {
            match item {
                Item::Decl(d) => {
                    // A module initializer has no caller, so its calls
                    // belong to no function of the call graph.
                    self.current = MODULE_INIT.to_string();
                    let sizes = self.check_decl_body(d);
                    if let Some(sym) = self.globals.get_mut(&d.name.norm) {
                        sym.sizes = sizes;
                    }
                }
                Item::Function(f) => self.check_function(f),
                Item::Record(_)
                | Item::Choice(_)
                | Item::TextType(_)
                | Item::Unit(_)
                | Item::Outcome(_)
                | Item::Encoding(_) => {}
            }
        }
        self.check_recursion(program);
        self.check_init_order(program);
    }

    /// Module-level values are initialized in declaration order, so an
    /// initializer may use only values declared before it: directly, or
    /// through the functions it calls (L0626).
    fn check_init_order(&mut self, program: &Program) {
        let mut position: HashMap<&str, usize> = HashMap::new();
        let mut functions: HashMap<&str, &Function> = HashMap::new();
        for (k, item) in program.items.iter().enumerate() {
            match item {
                Item::Decl(d) => {
                    position.entry(d.name.norm.as_str()).or_insert(k);
                }
                Item::Function(f) => {
                    functions.entry(f.name.norm.as_str()).or_insert(f);
                }
                _ => {}
            }
        }
        for (k, item) in program.items.iter().enumerate() {
            let Item::Decl(d) = item else { continue };
            let mut direct = Vec::new();
            for e in &d.dims {
                names_in_expr(e, &mut direct);
            }
            if let Some(init) = &d.init {
                names_in_init(init, &mut direct);
            }
            // A breadth-first walk through the functions called, keeping
            // the first function through which each name was reached.
            let mut queue: Vec<(&Name, Option<&str>)> =
                direct.into_iter().map(|n| (n, None)).collect();
            let mut seen: HashSet<&str> = HashSet::new();
            let mut at = 0;
            while at < queue.len() {
                let (n, via) = queue[at];
                at += 1;
                if !seen.insert(n.norm.as_str()) {
                    continue;
                }
                if let Some(&p) = position.get(n.norm.as_str()) {
                    if p >= k {
                        let (span, how) = match via {
                            Some(f) => (d.name.span, format!(" (through `{f}`)")),
                            None => (n.span, String::new()),
                        };
                        self.err_help(
                            "L0626",
                            span,
                            format!("`{}` is used before it is initialized{how}", n.text),
                            format!(
                                "file-level values are initialized in order: declare `{}` before `{}`",
                                n.text, d.name.text
                            ),
                        );
                        break;
                    }
                    continue;
                }
                if let Some(f) = functions.get(n.norm.as_str()) {
                    let mut inner = Vec::new();
                    names_in_function(f, &mut inner);
                    let via = via.or(Some(f.name.text.as_str()));
                    queue.extend(inner.into_iter().map(|m| (m, via)));
                }
            }
        }
    }

    /// Recursion is bounded (R5, LN-065, LN-550): a routine may call itself,
    /// directly or through others, only when every routine in the cycle
    /// states its depth, `-- recursion <= N;`, and a measure,
    /// `-- decreases e;` (L0619, L0940), the same depth on each (L0941).
    /// Recursion lines on a routine that doesn't recurse are L0912.
    fn check_recursion(&mut self, program: &Program) {
        let funcs: Vec<&Function> = program
            .items
            .iter()
            .filter_map(|i| match i {
                Item::Function(f) => Some(f),
                _ => None,
            })
            .collect();
        let order: Vec<String> = funcs.iter().map(|f| f.name.norm.clone()).collect();
        let graph: HashMap<String, Vec<String>> = self
            .calls
            .iter()
            .map(|(k, v)| (k.clone(), v.iter().map(|(c, _)| c.clone()).collect()))
            .collect();
        let cycles = crate::recursion::cycles_of(&order, &graph);
        let by_name: HashMap<&str, &Function> =
            funcs.iter().map(|f| (f.name.norm.as_str(), *f)).collect();
        for f in &funcs {
            // A call of a name not declared may be the self-call, reported
            // as L0605 (LN-1649).
            if cycles.cycle_of(&f.name.norm).is_some()
                || self.unresolved_calls.contains(&f.name.norm)
            {
                continue;
            }
            if let Some(e) = f.recursion.as_ref().or(f.decreases.first()) {
                self.err_help(
                    "L0912",
                    e.span,
                    format!(
                        "`{}` states how deep it may recurse, but it never calls itself, directly or through others",
                        f.name.text
                    ),
                    "remove its `-- recursion` and `-- decreases` lines: they describe a recursion that isn't there",
                );
            }
        }
        for members in &cycles.cycles {
            // The cycle as a reader follows it: from its first routine,
            // each call to the next routine in the cycle.
            let path = self.cycle_path(members, &cycles);
            let shown: Vec<&str> = path
                .iter()
                .map(|n| {
                    by_name
                        .get(n.as_str())
                        .map_or(n.as_str(), |f| f.name.text.as_str())
                })
                .collect();
            let route = shown.join(" -> ");
            let mut depths: Vec<(i128, &Function)> = Vec::new();
            for name in members {
                let Some(f) = by_name.get(name.as_str()) else {
                    continue;
                };
                match (&f.recursion, f.decreases.first()) {
                    (None, None) => {
                        let span = self
                            .calls
                            .get(name)
                            .and_then(|cs| cs.iter().find(|(c, _)| cycles.same(c, name)))
                            .map_or(f.name.span, |(_, s)| *s);
                        self.diags.push(
                            Diagnostic::error(
                                "L0619",
                                span,
                                format!("recursion without a bound: {route}"),
                            )
                            .with_help(format!(
                                "a routine may recurse only with a stated depth and a measure: after `{}`'s signature, write `-- recursion <= MAX_DEPTH__COUNT_I;` and `-- decreases e;` (a whole number at least 0 that each recursive call makes smaller), on every routine in the cycle; or rewrite it with a restartable context",
                                f.name.text
                            )),
                        );
                    }
                    (Some(e), None) | (None, Some(e)) => {
                        let (has, missing) = if f.recursion.is_some() {
                            ("its depth", "a measure, `-- decreases e;`")
                        } else {
                            ("a measure", "its depth, `-- recursion <= N;`")
                        };
                        self.err_help(
                            "L0940",
                            e.span,
                            format!(
                                "`{}` recurses ({route}), and states {has} but not {missing}",
                                f.name.text
                            ),
                            "a recursive routine states both: `-- recursion <= N;` bounds how deep it goes, and `-- decreases e;` shows each recursive call gets closer to the end",
                        );
                    }
                    (Some(_), Some(_)) => {
                        if let Some(Some(n)) = self.depths.get(name) {
                            depths.push((*n, f));
                        }
                    }
                }
            }
            if let Some((first, first_f)) = depths.first().copied() {
                for (n, f) in &depths[1..] {
                    if *n != first {
                        let span = f.recursion.as_ref().map_or(f.name.span, |e| e.span);
                        self.err_help(
                            "L0941",
                            span,
                            format!(
                                "`{}` and `{}` call each other ({route}), so they share one depth, but state {n} and {first}",
                                f.name.text, first_f.name.text
                            ),
                            "write the same depth on every routine in the cycle, best as one constant: `-- recursion <= MAX_DEPTH__COUNT_I;`",
                        );
                    }
                }
            }
            // LN-773: a call compares the callee's measures with its
            // caller's in order, so every routine of a cycle states as
            // many.
            let lists: Vec<&Function> = members
                .iter()
                .filter_map(|m| by_name.get(m.as_str()).copied())
                .filter(|f| !f.decreases.is_empty())
                .collect();
            if let Some(first) = lists.first() {
                for f in &lists[1..] {
                    if f.decreases.len() != first.decreases.len() {
                        self.err_help(
                            "L0999",
                            f.decreases[0].span,
                            format!(
                                "`{}` and `{}` call each other ({route}), so their measures are compared, but they state {} and {}",
                                f.name.text,
                                first.name.text,
                                f.decreases.len(),
                                first.decreases.len()
                            ),
                            "state as many measures on every routine in the cycle, each in its own parameters, in the same order of importance: `-- decreases m__count_i, n__count_i;`",
                        );
                    }
                }
            }
        }
    }

    /// One cycle through `members`, as names: from the first member,
    /// following calls that stay in the cycle, back to where it started.
    fn cycle_path(&self, members: &[String], cycles: &crate::recursion::Cycles) -> Vec<String> {
        let start = members[0].clone();
        // A breadth-first search for the shortest way back to the start.
        let mut prev: HashMap<String, String> = HashMap::new();
        let mut queue = std::collections::VecDeque::from([start.clone()]);
        let mut seen: HashSet<String> = HashSet::from([start.clone()]);
        let mut back: Option<String> = None;
        while let Some(n) = queue.pop_front() {
            for (c, _) in self.calls.get(&n).map(|v| v.as_slice()).unwrap_or(&[]) {
                if !cycles.same(c, &start) {
                    continue;
                }
                if *c == start {
                    back = Some(n.clone());
                    break;
                }
                if seen.insert(c.clone()) {
                    prev.insert(c.clone(), n.clone());
                    queue.push_back(c.clone());
                }
            }
            if back.is_some() {
                break;
            }
        }
        let mut path = vec![start.clone()];
        if let Some(mut at) = back {
            let mut rev = Vec::new();
            while at != start {
                rev.push(at.clone());
                at = prev.get(&at).cloned().unwrap_or_else(|| start.clone());
            }
            rev.reverse();
            path.extend(rev);
        }
        path.push(start);
        path
    }

    /// Check a declaration's sizes and value; returns the array's sizes
    /// (empty for a single value, a collection, or a size not known).
    fn check_decl_body(&mut self, d: &Decl) -> Vec<usize> {
        self.check_order(&d.name, &d.order);
        if let Some((kind, _)) = names::collection_of(&d.name.norm) {
            self.check_collection_decl(d, kind);
            return Vec::new();
        }
        // A constant holding a view whose lengths are known only when the
        // program runs (LN-1103): read as the view is, its sizes unknown,
        // as a parameter's `[]` are.
        if d.view_lengths_unknown() {
            if let Some(Init::Expr(e)) = &d.init {
                let want = self.ordered_ty(self.name_full_ty(&d.name.norm, 0), &d.order);
                self.read(e);
                self.view_dims(Some(d.dims.len()), e, &d.name.text);
                self.check_store(&want, e, &d.name.text, true);
            }
            return Vec::new();
        }
        let mut sizes = Vec::new();
        for dim in &d.dims {
            // `[heading]`: as many elements as the choice has members (R102).
            if let Some(c) = self.dim_choice(dim) {
                sizes.push(self.choices[&c].members.len().max(1));
                continue;
            }
            self.expr(dim);
            match self.const_size(dim, "an array size") {
                Some(n) => sizes.push(n),
                None => return Vec::new(),
            }
        }
        // A named text type is an array of its characters (R95).
        if let Some(n) = self.text_size(&d.name.norm) {
            sizes.push(n);
        }
        // A held view takes no storage of its own beyond its array's
        // capacity, which its array's declaration has met (LN-1103); a
        // length past the array stops the view where it is made (L1001).
        if !d.holds_view && !self.within_limits(&d.name, &sizes) {
            return Vec::new();
        }
        let want = self.ordered_ty(self.name_full_ty(&d.name.norm, 0), &d.order);
        let choices = self.dim_choices(&d.dims);
        // A variable declared with no value (R112) is checked where it is
        // assigned, and `definite.rs` proves it is before any read.
        if let Some(init) = &d.init {
            self.check_init(init, &sizes, &choices, &want, &d.name.text);
        }
        sizes
    }

    /// An array's sizes against the limits every engine shares
    /// (`limits.rs`), as the bakery sets them (LN-525): at most
    /// `limits.dimensions` dimensions (L0870), and as many elements in all
    /// as the target's memory holds (L0871).
    fn within_limits(&mut self, name: &Name, sizes: &[usize]) -> bool {
        let limits = self.limits;
        let max_dimensions = limits.dimensions;
        if sizes.len() > max_dimensions {
            let (set, help) = if max_dimensions == crate::limits::MAX_DIMENSIONS {
                (String::new(), "index fewer dimensions, for example by combining two into one of their product")
            } else {
                (
                    " (the bakery's `limits` block)".to_string(),
                    "index fewer dimensions, for example by combining two into one of their product, or raise `dimensions` in the bakery's `limits` block (at most 8)",
                )
            };
            self.err_help(
                "L0870",
                name.span,
                format!(
                    "`{}` has {} dimensions; an array has at most {max_dimensions}{set}",
                    name.text,
                    sizes.len()
                ),
                help,
            );
            return false;
        }
        let total = sizes
            .iter()
            .try_fold(1u64, |acc, &n| acc.checked_mul(n as u64));
        let max_elements = limits.elements();
        if total.is_none_or(|t| t > max_elements) {
            let shown = sizes
                .iter()
                .map(|n| n.to_string())
                .collect::<Vec<_>>()
                .join(" x ");
            let count = match total {
                Some(t) => format!("{t} elements"),
                None => "more than 2^64 elements".to_string(),
            };
            let memory = limits.memory_mebibytes;
            let help = if memory < crate::limits::MAX_MEMORY_MEBIBYTES {
                format!("make it smaller, or give the target more memory: `memory__mebibytes` in its bakery `target` block, at most {}", crate::limits::MAX_MEMORY_MEBIBYTES)
            } else {
                "make it smaller: no engine could hold it".to_string()
            };
            self.err_help(
                "L0871",
                name.span,
                format!(
                    "`{}` has {count} ({shown}); an array holds at most {max_elements} (8 bytes each in the target's {memory} MiB)",
                    name.text
                ),
                help,
            );
            return false;
        }
        true
    }

    /// `variable todo__point_queue[256__count_i] := {};` (R83, R92): one capacity,
    /// and an empty list, the starting items one per line, or another
    /// collection of the same kind.
    fn check_collection_decl(&mut self, d: &Decl, kind: CollKind) {
        let want = self.ordered_ty(self.name_full_ty(&d.name.norm, 0), &d.order);
        for dim in &d.dims {
            if self.dim_choice(dim).is_some() {
                self.err_help(
                    "L0828",
                    dim.span,
                    "a collection's capacity is a number, not a choice",
                    "only an array is indexed by a choice (R102)",
                );
                return;
            }
            self.expr(dim);
        }
        let capacity = match d.dims.as_slice() {
            [dim] => self
                .const_size(dim, "a collection's capacity")
                .filter(|&c| self.within_limits(&d.name, &[c])),
            _ => {
                self.err_help(
                    "L0820",
                    d.name.span,
                    format!("a {} has one capacity in brackets", kind.word()),
                    format!(
                        "e.g. `variable {}[256__count_i]{} := {{}};`",
                        d.name.text,
                        if crate::ranges::holds_whole(&d.name.norm) {
                            " range ?"
                        } else {
                            ""
                        }
                    ),
                );
                None
            }
        };
        let Some(init) = &d.init else {
            return;
        };
        match init {
            Init::List {
                items,
                keys,
                open,
                close,
            } => {
                if !keys.is_empty() {
                    self.err_help(
                        "L0828",
                        keys[0].span,
                        "a collection's items don't name choice members",
                        "list its starting items one per line; only an array indexed by a choice names its members (R102)",
                    );
                    return;
                }
                if kind == CollKind::Map && !items.is_empty() {
                    self.err_help(
                        "L0820",
                        open.to(*close),
                        "a map starts empty: `{}`",
                        "add its entries with `m := m.add(key, value);`",
                    );
                    return;
                }
                if let Some(c) = capacity.filter(|&c| items.len() > c) {
                    self.err(
                        "L0820",
                        open.to(*close),
                        format!("{} items don't fit in a capacity of {c}", items.len()),
                    );
                }
                self.check_list_layout(items, *open, *close, None);
                let item_ty = self.coll_of(&want).map(|(_, item, _)| item);
                for item in items {
                    match item {
                        Init::Expr(e) => {
                            self.read(e);
                            self.need_value(e);
                            if let Some(t) = &item_ty {
                                let what = format!("an item of `{}`", d.name.text);
                                self.check_store(t, e, &what, true);
                            }
                        }
                        _ => self.err(
                            "L0820",
                            item.span(),
                            "a collection lists its items, one per line",
                        ),
                    }
                }
            }
            Init::Fill { span, .. } => self.err_help(
                "L0820",
                *span,
                "a collection starts empty or with its items, not filled",
                format!(
                    "write `{}[...] := {{}};`; `{{ all := ... }}` is for arrays",
                    d.name.text
                ),
            ),
            Init::Expr(e) => {
                self.read(e);
                self.check_store(&want, e, &d.name.text, true);
            }
        }
    }

    /// Layout (R42): one item per line, closing brace on its own line. A
    /// list all on one line is one error, with the form to write
    /// (LN-1494); `unit` names its bare numbers there.
    fn check_list_layout(&mut self, items: &[Init], open: Span, close: Span, unit: Option<&str>) {
        if items.len() > 1
            && items.iter().all(|i| i.span().line == open.line)
            && close.line == open.line
        {
            let shown: Vec<String> = items
                .iter()
                .take(2)
                .map(|i| match i {
                    Init::Expr(Expr {
                        kind: ExprKind::Int(k),
                        ..
                    }) if k.unit.is_none() && k.parse::<i128>() != Ok(0) => {
                        let u = unit
                            .filter(|u| names::number_unit(u).is_some())
                            .unwrap_or("count_i");
                        format!(
                            "`{}`",
                            crate::lexer::Num::named(k.digits.clone(), u).written(false)
                        )
                    }
                    Init::Expr(e) => format!("`{}`", crate::units::show(e)),
                    _ => "`...`".to_string(),
                })
                .map(|t| format!("{},`", &t[..t.len() - 1]))
                .collect();
            self.err_help(
                "L0603",
                open.to(close),
                ONE_LINE_LIST,
                format!(
                    "write `{{` at the end of the line, then each item on a line of its own, ending in `,` ({}, ...), then `}}` on a line of its own; only a fill, `{{ all := 0 }}`, stays on one line",
                    shown.join(", then ")
                ),
            );
            return;
        }
        let mut prev_line = open.line;
        for item in items {
            let s = item.span();
            if s.line == prev_line {
                self.diags.push(Diagnostic::error(
                    "L0603",
                    s,
                    "each array item goes on its own line",
                ));
            }
            prev_line = s.end_line;
        }
        if !items.is_empty() && close.line == prev_line {
            self.err("L0603", close, "the closing `}` goes on its own line");
        }
    }

    /// L0605, with a hint where a familiar name from another language, or
    /// a declared name without its unit, explains it (LN-1491).
    fn not_declared(&mut self, name: &Name) {
        let familiar = match name.norm.as_str() {
            "len" | "length" | "size" | "count" => Some(
                "Lane writes the length as a method: `x.capacity()` for an array, `t.used()` for the characters text holds",
            ),
            "abs" => Some("Lane writes `absolute_value(x)`"),
            "min" => Some("Lane writes `minimum(a, b)`, and an array's least item is `xs.minimum()`"),
            "max" => Some("Lane writes `maximum(a, b)`, and an array's greatest item is `xs.maximum()`"),
            "sort" | "sorted" => Some(
                "Lane has no sort: a set keeps its items sorted (`seen__count_i_set`, R88), or sort an array with a loop",
            ),
            "none" | "nil" | "nothing" => Some("a missing value is `null`, held by a nullable name (`_n`)"),
            "sum" => Some("an array's sum is `xs.sum()`"),
            "input" | "readline" | "read" | "open" => Some(
                "a procedure reads with `read_file(\"input.txt\")` or `read_chunk(standard_input())`",
            ),
            _ => None,
        };
        // A declared name whose part before `__` this is (`i` for
        // `i__count_i`): a value's name carries its unit (R1).
        let near = if name.norm.contains("__") {
            None
        } else {
            let mut found: Vec<&String> = self
                .scopes
                .iter()
                .flat_map(|s| s.keys())
                .chain(self.globals.keys())
                .filter(|k| {
                    k.split_once("__")
                        .is_some_and(|(head, _)| head == name.norm)
                })
                .collect();
            found.sort();
            found.dedup();
            found.first().map(|k| (*k).clone())
        };
        let message = format!("`{}` is not declared", name.text);
        match (familiar, near) {
            (_, Some(k)) => self.err_help(
                "L0605",
                name.span,
                message,
                format!("did you mean `{k}`? A value's name carries its unit after `__` (R1)"),
            ),
            (Some(h), None) => self.err_help("L0605", name.span, message, h),
            (None, None) => self.err("L0605", name.span, message),
        }
    }

    /// `.capacity()` or `.used()` of `base`: an array, a row of one, text,
    /// or a collection (R58).
    fn length_of(&mut self, base: &Expr) {
        match &base.kind {
            // A bare array name is allowed here (it is not indexed).
            ExprKind::Name(n) => match self.lookup(&n.norm).cloned() {
                None => self.not_declared(n),
                // A collection's capacity and size (R58).
                Some(sym) if matches!(sym.ty, Kind::Collection(..)) => {}
                Some(sym) if sym.dims == 0 => self.err(
                    "L0609",
                    n.span,
                    format!("`{}` is not an array, so it has no length", n.text),
                ),
                Some(_) => {}
            },
            // A partly indexed array (a row of a grid) also has a length.
            ExprKind::Index { base: arr, indices } => {
                self.name_indices(arr, indices);
                match self.lookup(&arr.norm).cloned() {
                    None => self.not_declared(arr),
                    Some(sym) if sym.dims != usize::MAX && indices.len() >= sym.dims => self.err(
                        "L0609",
                        arr.span,
                        format!(
                            "`{}` has {} dimension(s); index fewer to take a length",
                            arr.text, sym.dims
                        ),
                    ),
                    Some(_) => {}
                }
            }
            _ => {
                self.read(base);
                let t = self.ty_of(base, true);
                if t.dims == Some(0) && !matches!(t.kind, Kind::Collection(..)) {
                    self.err_help(
                        "L0609",
                        base.span,
                        format!("{} is not an array, so it has no length", self.show(base)),
                        "`.capacity()` is an array's capacity",
                    );
                }
            }
        }
    }

    /// `.used()` of `base` (LN-006): text's characters in use, or a
    /// collection's items. An array is always full, so its length is
    /// `.capacity()` (L0242).
    fn used_of(&mut self, base: &Expr) {
        let t = self.ty_of(base, true);
        let known = matches!(t.kind, Kind::Scalar(_)) && t.dims.is_some_and(|d| d > 0);
        if known && !self.is_text(&t) {
            self.err_help(
                "L0242",
                base.span,
                format!("{} is an array, so it has no `.used()`", self.show(base)),
                format!(
                    "an array is always full: its length is `{}.capacity()`; text that may hold fewer characters is `name__text[80__count_i]` (LN-006, LN-195)",
                    crate::units::show(base)
                ),
            );
        }
    }

    /// Check an initializer for an array of `sizes` (empty for a single
    /// value) whose elements have type `want`, for the value `what`.
    /// `choices` gives the choice that indexes each dimension, if any
    /// (R102); it may be shorter than `sizes`.
    fn check_init(
        &mut self,
        init: &Init,
        sizes: &[usize],
        choices: &[Option<String>],
        want: &Ty,
        what: &str,
    ) {
        match (init, sizes.first()) {
            (Init::Expr(e), None) => {
                self.expr(e);
                self.holes_in_single(e, what);
                self.check_store(want, e, what, true);
            }
            // An array operation (LN-590), in a block: element by element.
            (Init::Expr(e), Some(_)) if self.array_op_rank(e).is_some() => {
                if self.scopes.is_empty() {
                    self.err_help(
                        "L0920",
                        e.span,
                        format!("`{what}` is declared outside any procedure, and an array operation runs inside one"),
                        "declare it with a list or a fill, and assign the operation in a procedure; or reduce it to one value",
                    );
                }
                self.allow_array(e);
                self.expr(e);
                let rank = self.array_op_rank(e).expect("checked");
                if rank != sizes.len() {
                    self.err_help(
                        "L0922",
                        e.span,
                        format!(
                            "`{what}` has {} dimension(s), and this array operation gives {rank}",
                            sizes.len()
                        ),
                        "an array operation is stored into an array of its own shape",
                    );
                }
                self.check_store(want, e, what, true);
            }
            // A string literal initializes a one-dimensional character array.
            (
                Init::Expr(
                    e @ Expr {
                        kind: ExprKind::Str(s),
                        ..
                    },
                ),
                Some(&n),
            ) if sizes.len() == 1 => {
                if want.unit.as_deref() == Some("character") && s.len() != n && s.len() != 1 {
                    // A character array is full: a literal fills it only
                    // at its exact length, never padded (LN-234).
                    self.err_help(
                        "L0244",
                        e.span,
                        format!(
                            "a literal fills a character array only at its exact length: it has {} characters, and `{what}` holds {n}",
                            s.len()
                        ),
                        format!("write all {n} characters, or fill it, `{{ all := \" \" }}`; text of up to {n} characters is `name__text[{n}]` (LN-195)"),
                    );
                } else if s.len() > n {
                    self.err_help(
                        "L0620",
                        e.span,
                        format!("the text is {} characters but `{what}` holds {n}", s.len()),
                        "text longer than where it is stored is never cut (LN-232): declare a larger capacity",
                    );
                }
            }
            // So does a literal with holes, if its longest text fits (LN-253).
            (
                Init::Expr(
                    e @ Expr {
                        kind: ExprKind::Holes { cap, .. },
                        ..
                    },
                ),
                Some(&n),
            ) if sizes.len() == 1 => {
                // Its longest text may be longer than `what` holds: the
                // store is checked when it runs (LN-232).
                let _ = (cap, n);
                self.holes(e, false);
            }
            // An array may be initialized from a call, another array, or a
            // view; the sizes must match (checked at run time in stage 0),
            // and text from a view is padded.
            (
                Init::Expr(
                    e @ Expr {
                        kind:
                            ExprKind::Call { .. }
                            | ExprKind::Name(_)
                            | ExprKind::Index { .. }
                            | ExprKind::Field { .. }
                            | ExprKind::Element { .. }
                            | ExprKind::MethodCall { .. }
                            | ExprKind::View { .. }
                            | ExprKind::Transposed { .. }
                            | ExprKind::Null,
                        ..
                    },
                ),
                Some(_),
            ) => {
                self.read(e);
                // A view is copied into an array of its shape (R84).
                self.view_dims(Some(sizes.len()), e, what);
                // A single value can't be an array (LN-354): every engine
                // would stop here (R100). A character is a text of one.
                let got = self.ty_of(e, true);
                let character = sizes.len() == 1 && got.unit.as_deref() == Some("character");
                if got.dims == Some(0) && got.kind != Kind::Null && !character {
                    self.err_help(
                        "L0834",
                        e.span,
                        format!(
                            "{} is a single value, but `{what}` is an array of {} dimension(s)",
                            self.show(e),
                            sizes.len()
                        ),
                        "fill every element with it: `{ all := ... }`",
                    );
                    return;
                }
                self.check_store(want, e, what, true);
            }
            (Init::Expr(e), Some(_)) => {
                self.err("L0617", e.span, "an array needs a `{ ... }` initializer");
            }
            (Init::Fill { value, span }, Some(_))
                if sizes.len() == 1
                    && want
                        .unit
                        .as_deref()
                        .is_some_and(|u| u == "text" || self.texts.contains_key(u)) =>
            {
                // Text holds the characters it is given (LN-195): it
                // starts from text, never from a fill of its capacity.
                self.expr(value);
                self.err_help(
                    "L0245",
                    *span,
                    format!("`{what}` is text, and text isn't filled: it holds the characters it is given"),
                    format!("start it empty, `{what} := \"\";`, or from text; a row of characters filled with one is a character array, `name__character[80__count_i] := {{ all := \" \" }}` (LN-195)"),
                );
            }
            (Init::Fill { value, .. }, Some(_)) => {
                self.expr(value);
                self.check_store(want, value, what, true);
            }
            (Init::Fill { span, .. }, None) | (Init::List { open: span, .. }, None) => {
                self.err("L0616", *span, "only arrays take `{ ... }` initializers");
            }
            (
                Init::List {
                    items,
                    keys,
                    open,
                    close,
                },
                Some(&n),
            ) => {
                if let Some(Some(c)) = choices.first() {
                    let c = c.clone();
                    self.check_members(&c, items, keys, *open, *close, what);
                } else if !keys.is_empty() {
                    self.err_help(
                        "L0828",
                        keys[0].span,
                        format!(
                            "`{what}` is indexed by position, so its items don't name choice members"
                        ),
                        "list the items one per line in order, or declare the array with the choice as its size: `variable x__count_i[register] range ? := { A__REGISTER := 0, ... };` (R102)",
                    );
                } else if items.len() != n {
                    self.diags.push(
                        Diagnostic::error(
                            "L0601",
                            open.to(*close),
                            format!(
                                "declared size is {n} but the initializer has {} items",
                                items.len()
                            ),
                        )
                        .with_help("list every item, or use a fill form such as `{ all := 0 }`"),
                    );
                }
                self.check_list_layout(items, *open, *close, want.unit.as_deref());
                for item in items {
                    self.check_init(
                        item,
                        &sizes[1..],
                        choices.get(1..).unwrap_or(&[]),
                        want,
                        what,
                    );
                }
            }
        }
    }

    /// R102: the list of an array indexed by choice `c` names each member
    /// exactly once, `MEMBER__CHOICE := value,`, one per line (L0828).
    fn check_members(
        &mut self,
        c: &str,
        items: &[Init],
        keys: &[Name],
        open: Span,
        close: Span,
        what: &str,
    ) {
        let (text, example) = self.choice_words(c);
        if keys.is_empty() {
            self.err_help(
                "L0828",
                open.to(close),
                format!("`{what}` is indexed by the choice `{text}`, so each item names its member"),
                format!("write one `MEMBER := value,` per line, such as `{example} := ...,`, or fill it with `{{ all := ... }}` (R102)"),
            );
            return;
        }
        let members = self
            .choices
            .get(c)
            .map_or(Vec::new(), |t| t.members.clone());
        let mut count: HashMap<String, usize> = HashMap::new();
        // `all := value,` first stands for every member not named after
        // it (LN-482).
        let rest = keys.first().is_some_and(|k| k.norm == "all");
        for k in keys.iter().skip(usize::from(rest)) {
            if members.iter().any(|m| m.norm == k.norm) {
                *count.entry(k.norm.clone()).or_default() += 1;
            } else {
                self.err_help(
                    "L0828",
                    k.span,
                    format!("`{}` is not a member of `{text}`", k.text),
                    format!(
                        "the members are {}",
                        members
                            .iter()
                            .map(|m| format!("`{}`", m.text))
                            .collect::<Vec<_>>()
                            .join(", ")
                    ),
                );
            }
        }
        let missing: Vec<String> = members
            .iter()
            .filter(|m| !rest && !count.contains_key(&m.norm))
            .map(|m| format!("`{}`", m.text))
            .collect();
        let twice: Vec<String> = members
            .iter()
            .filter(|m| count.get(&m.norm).is_some_and(|&n| n > 1))
            .map(|m| format!("`{}`", m.text))
            .collect();
        let mut problems = Vec::new();
        if !missing.is_empty() {
            problems.push(format!("missing {}", missing.join(", ")));
        }
        if !twice.is_empty() {
            problems.push(format!("listed more than once: {}", twice.join(", ")));
        }
        if !problems.is_empty() {
            self.err_help(
                "L0828",
                open.to(close),
                format!(
                    "`{what}` must give every member of `{text}` exactly once: {}",
                    problems.join("; ")
                ),
                "list each member on its own line, `MEMBER := value,`, or start with `all := value,` for the members not listed (LN-482)",
            );
        }
        let _ = items;
    }

    /// Can `e` be stored where a value of type `want` (named `what`) goes?
    /// `kinds`: also compare records and choices.
    fn check_store(&mut self, want: &Ty, e: &Expr, what: &str, kinds: bool) {
        let got = self.ty_of(e, true);
        if got.kind == Kind::Null {
            if !want.nullable {
                self.err_help(
                    "L0813",
                    e.span,
                    format!("`null` can't be stored in `{what}`, which is not nullable"),
                    "only nullable names hold `null`: they end in `_n`, after the letter for a number (`best__position_i_n`, `found__flag_n`)",
                );
            }
            return;
        }
        if got.nullable && !want.nullable {
            // An array (or a view of one) whose elements may be null is
            // checked element by element, after it is read.
            if self.nullable_elements(e)
                || matches!(&e.kind, ExprKind::View { base, .. } if self.nullable_elements(base))
            {
                self.err_help(
                    "L0815",
                    e.span,
                    format!("{} may hold null, but `{what}` holds no null", self.show(e)),
                    "pass it to a parameter whose elements are nullable (a final `_n`, as in `starts__count_i_n[]`), or copy the present elements into an array that holds none, checking each with `on`",
                );
                return;
            }
            let help = self.nullable_help(e);
            self.err_help(
                "L0815",
                e.span,
                format!("{} may be null, but `{what}` is not nullable", self.show(e)),
                help,
            );
            return;
        }
        // R61, LN-1344: a bit pattern is never written in decimal.
        if let Some(width) = want
            .unit
            .as_deref()
            .and_then(|u| u.strip_prefix("bits"))
            .and_then(|w| w.parse::<u8>().ok())
        {
            let constant = what.bytes().any(|b| b.is_ascii_uppercase())
                && !what.bytes().any(|b| b.is_ascii_lowercase());
            if let Some(d) = crate::literals::decimal_bits(e, width, &format!("`{what}`"), constant)
            {
                self.diags.push(d);
                return;
            }
        }
        if !kinds {
            return;
        }
        // R103: a set's order is part of its type.
        if let (Kind::Collection(u, a), Kind::Collection(v, b)) = (&want.kind, &got.kind) {
            if u == v && a != b {
                let say = |o: &Option<String>| match o {
                    Some(o) => format!("`order ({o})`"),
                    None => "the default, ascending order".to_string(),
                };
                self.err_help(
                    "L0833",
                    e.span,
                    format!(
                        "`{what}` is sorted in {}, but this set is sorted in {}",
                        say(a),
                        say(b)
                    ),
                    "a set's order is part of its type: declare both with the same `order`",
                );
                return;
            }
        }
        // A character array is not text (LN-195): a hole makes text of it
        // (LN-234), so text never takes characters without a word.
        let texty = |u: &Option<String>| {
            u.as_deref()
                .is_some_and(|u| u == "text" || self.texts.contains_key(u))
        };
        if texty(&want.unit)
            && want.dims.is_none_or(|d| d <= 1)
            && got.unit.as_deref() == Some("character")
            && got.dims == Some(1)
        {
            self.err_help(
                "L0247",
                e.span,
                format!(
                    "{} is a character array, and `{what}` holds text",
                    self.show(e)
                ),
                format!(
                    "a hole makes text of it: `\"{{{}}}\"` (LN-234); a character array is a plain array, all of whose characters are data (LN-195)",
                    crate::units::show(e)
                ),
            );
            return;
        }
        // Bytes are not text or characters (LN-1450): every engine would
        // stop where they are stored (L1010), so it is reported here
        // (R100). `argument(k)` gives bytes.
        if (texty(&want.unit) || want.unit.as_deref() == Some("character"))
            && want.dims.is_none_or(|d| d <= 1)
            && got.unit.as_deref() == Some("byte")
            && got.dims == Some(1)
        {
            let argument =
                matches!(&e.kind, ExprKind::Call { callee, .. } if callee.norm == "argument");
            self.err_help(
                "L0818",
                e.span,
                format!(
                    "{} is bytes, and `{what}` holds {}",
                    if argument {
                        format!("`{}`", crate::units::show(e))
                    } else {
                        self.show(e)
                    },
                    if texty(&want.unit) { "text" } else { "characters" }
                ),
                if argument {
                    "`argument(k)` is bytes, as many as the argument has: pass it straight where it is used, to a `name__byte[]` parameter or to `write_output(argument(k));`"
                } else {
                    "bytes are raw data, never text: keep them in a `__byte` array, pass them to a `name__byte[]` parameter, or write them with `write_output`"
                },
            );
            return;
        }
        let mismatch = match (&want.kind, &got.kind) {
            (Kind::Unknown, _) | (_, Kind::Unknown) => false,
            (Kind::Scalar(_), Kind::Scalar(_)) => false,
            (a, b) => a != b,
        };

        if mismatch {
            let (w, g) = (
                self.describe(&Ty {
                    dims: Some(0),
                    nullable: false,
                    ..want.clone()
                }),
                self.describe(&Ty {
                    dims: Some(0),
                    nullable: false,
                    ..got
                }),
            );
            self.err_help(
                "L0818",
                e.span,
                format!("`{what}` holds a {w}, but this is a {g}"),
                "records and choices have no conversions: the name's unit says which type a value holds",
            );
        }
    }

    /// A view has as many dimensions as it keeps (R84): it is stored only
    /// where that many are held (`want`; a single value is L0823 where it
    /// is stored, and an argument L0411).
    fn view_dims(&mut self, want: Option<usize>, e: &Expr, what: &str) {
        let got = self.ty_of(e, true).dims;
        if let (ExprKind::View { .. }, Some(w), Some(g)) = (&e.kind, want, got) {
            if w != g && w != 0 && w != usize::MAX && g != usize::MAX {
                self.err_help(
                    "L0823",
                    e.span,
                    format!(
                        "{} has {g} dimension(s), and `{what}` has {w}",
                        self.show(e)
                    ),
                    "a view keeps a dimension for each range and drops one for each index, and a dimension it doesn't name is whole: `grid[x: first + j]` is a column, `grid[y: first + i .. first + i + 2__count_i][x: first + j .. first + j + 2__count_i]` a block",
                );
            }
        }
    }

    /// How to show an expression in a message.
    fn show(&self, e: &Expr) -> String {
        match &e.kind {
            ExprKind::Name(n) => format!("`{}`", n.text),
            ExprKind::Field { field, .. } => format!("`{}`", field.text),
            ExprKind::Index { base, .. } => format!("an element of `{}`", base.text),
            ExprKind::Call { callee, .. } | ExprKind::MethodCall { method: callee, .. } => {
                format!("the result of `{}`", callee.text)
            }
            ExprKind::View { .. } => format!("`{}`", crate::units::show(e)),
            _ => "this value".to_string(),
        }
    }

    fn nullable_help(&self, e: &Expr) -> String {
        if path_of(e).is_some_and(|p| self.killed.contains(&p)) {
            return format!(
                "{0} may be assigned before this point in the branch (by this statement or an earlier one, including a context that may run again), so the check no longer holds here; use it before that assignment, or check it again after it: `on {1} {{ null {{ ... }} not null {{ ... }} }}`, a context `if {1} is not null`, or a guard `leave context_x if {1} is null;`",
                self.show(e),
                expr_text(e)
            );
        }
        // A map's lookup (LN-1497, LN-1520): checked as a name is when its
        // key is a name, a field, or a literal.
        if let ExprKind::Index { base, indices } = &e.kind {
            if self.is_collection_name(&base.norm) {
                let shown = crate::units::show(e);
                return match path_of(e) {
                    Some(_) => format!(
                        "a map's lookup is null when the key is missing: check it first, with a guard `leave context_x if {shown} is null;` (or `restart`, or `return ... if`), a context `if {0}.contains({1})` or `if {shown} is not null`, or `on {shown} {{ null {{ ... }} not null {{ ... }} }}`; after it, `{shown}` is present until `{0}` is assigned whole or the key changes. Inside `for` over `{0}`, `{0}[key]` is present when the loop never assigns `{0}` whole",
                        base.text,
                        indices.first().map(crate::units::show).unwrap_or_default()
                    ),
                    None => format!(
                        "a map's lookup is null when the key is missing, and a check covers a lookup whose key is a name, a field, or a literal: copy the key into a constant first (`constant KEY__..._I := ...;`), then check `{0}[KEY__..._I]` (`leave context_x if {0}[KEY__..._I] is null;`), or copy the value into a constant and check that",
                        base.text
                    ),
                };
            }
        }
        match path_of(e) {
            Some(_) => format!(
                "check it first: `on {0} {{ null {{ ... }} not null {{ ... }} }}`, a context `if {0} is not null`, or a guard `leave context_x if {0} is null;` (or `restart`, or `return ... if`), after which it is present",
                expr_text(e)
            ),
            None => "copy it into a constant and check that (a check covers a variable or field, not an element or a call)".to_string(),
        }
    }

    /// A value used where it must be present: not `null`, not a nullable
    /// value that isn't known present here.
    fn need_value(&mut self, e: &Expr) {
        let t = self.ty_of(e, true);
        if t.kind == Kind::Null {
            self.err_help(
                "L0813",
                e.span,
                "`null` is not a value here",
                "`null` can only be stored in a nullable name, or tested with `is null`",
            );
        } else if t.nullable {
            let help = self.nullable_help(e);
            self.err_help(
                "L0815",
                e.span,
                format!("{} may be null; check it before using it", self.show(e)),
                help,
            );
        }
    }

    /// A text literal with holes (LN-253). Each hole names a value that is
    /// known present (R82), with a plain form (a whole number, a
    /// fixed-point value, a character, or text), or with a bakery format
    /// that suits its kind (LN-484, `format_suits`); a float always names
    /// a format (LN-960). Used as a value (`written` is false: not
    /// the argument of `write_output` or `write_error`), its longest text
    /// must be known when compiling, since that is its length.
    fn holes(&mut self, e: &Expr, written: bool) {
        let ExprKind::Holes { parts, cap } = &e.kind else {
            return;
        };
        for part in parts {
            let (h, format) = match part {
                HolePart::Text(_) => continue,
                HolePart::Value(h) | HolePart::Fixed(h, _) => (h, None),
                HolePart::Formatted(h, f) => (h, Some(f)),
            };
            self.read(h);
            let t = self.ty_of(h, true);
            // A position has no number of its own to show: its base is
            // hidden (R99, LN-1482), so what is printed is how far it is
            // from `first`, a count.
            let unit = t.unit.as_deref().unwrap_or("");
            if names::number_unit(unit) == Some("index") && names::letter(unit) == Some('i') {
                let shown = self.show(h);
                // The count's name, a constant's: `AT__COUNT_I` for
                // `at__index_i`.
                let stem = match &h.kind {
                    ExprKind::Name(n) => n.text.split("__").next().unwrap_or("at"),
                    ExprKind::Field { field, .. } => field.text.split("__").next().unwrap_or("at"),
                    _ => "at",
                };
                let count = format!("{}__COUNT_I", stem.to_ascii_uppercase());
                let code = crate::units::show(h);
                let known = if t.nullable {
                    " once it is known present (`is not null`)"
                } else {
                    ""
                };
                self.err_help(
                    "L0867",
                    h.span,
                    format!("{shown} is a position, and a position isn't printed: where counting starts is hidden (R99)"),
                    format!("print how far it is from `first`, a count{known}: `constant {count} := {code} - first;`, then `{{{count}}}` (LN-1482)"),
                );
                continue;
            }
            // A nullable number or character in a plain hole shows `null`
            // when it is null, for a quick look while debugging (LN-1531);
            // with a format it is checked first, as everywhere.
            let unit = t.unit.as_deref().unwrap_or("");
            let shows_null = t.nullable
                && t.kind != Kind::Null
                && t.dims == Some(0)
                && format.is_none()
                && (matches!(names::letter(unit), Some('i' | 'q' | 'f'))
                    || names::strip_nullable(unit) == "character");
            if (t.kind == Kind::Null || t.nullable) && !shows_null {
                self.need_value(h);
                continue;
            }
            let t = Ty {
                nullable: false,
                ..t
            };
            // A value of no known kind and no unit is a name or a call
            // already reported (L0605, an unknown record): no follow-on
            // error (LN-1465).
            if t.kind == Kind::Unknown && t.unit.is_none() {
                continue;
            }
            if let Some(hf) = format {
                // A format not found is L0340 (`formats::resolve`).
                if let Some(f) = &hf.format {
                    self.format_suits(h, &t, f);
                }
                continue;
            }
            if let Err((why, help)) = self.plain_form(h, &t) {
                self.err_help(
                    "L0860",
                    h.span,
                    format!("{} can't be shown in a hole: {why}", self.show(h)),
                    help,
                );
            }
        }
        if !written && cap.is_none() {
            self.err_help(
                "L0861",
                e.span,
                "the longest text these holes can give isn't known when compiling",
                "a hole holds text whose length is known only when the program runs (a parameter written `[]`), so the literal has no length of its own: write it straight to `write_output` or `write_error`, or give the text a fixed length",
            );
        }
    }

    /// A literal with holes is text, never a character (LN-253), so it is
    /// not stored where a single value is held.
    fn holes_in_single(&mut self, e: &Expr, what: &str) {
        if matches!(e.kind, ExprKind::Holes { .. }) {
            self.err_help(
                "L0861",
                e.span,
                format!("a literal with holes is text, and `{what}` holds a single value"),
                "store it in text (`name__text[80__count_i]`), even when it has one hole: it is never a character",
            );
        }
    }

    /// A hole's bakery format against its value's kind (LN-484): L0341 for
    /// a key the kind doesn't take, or a kind no format shows yet; L0342
    /// for `places` that cut a float's digits with no `rounding` (R25). A
    /// format's `unit` is checked with the units (`units.rs`, L0343).
    fn format_suits(&mut self, h: &Expr, t: &Ty, f: &crate::bakery::Format) {
        use crate::formats::Shown;
        let (name, shown) = (&f.name.value, self.show(h));
        let unit = t.unit.as_deref().unwrap_or("");
        let dims = t.dims.unwrap_or(0);
        let text = unit == "text" || unit == "character" || self.texts.contains_key(unit);
        let kind = match (&t.kind, dims) {
            (Kind::Scalar(_) | Kind::Unknown, 0) if unit == "character" => Some(Shown::Text),
            (Kind::Scalar(_) | Kind::Unknown, 1) if text => Some(Shown::Text),
            (Kind::Scalar(_) | Kind::Unknown, 0) if unit.ends_with("_i") => Some(Shown::Whole),
            (Kind::Scalar(_) | Kind::Unknown, 0) if unit.ends_with("_f") => Some(Shown::Float),
            _ => None,
        };
        let refuse = |c: &mut Self, why: String, help: &str| {
            c.err_help(
                "L0341",
                h.span,
                format!("format `{name}` doesn't suit {shown}: {why}"),
                help,
            )
        };
        let Some(kind) = kind else {
            let why = match self.plain_form(h, t) {
                Err((why, _)) => why,
                Ok(()) => "it is not a whole number, a float, a character, or text".into(),
            };
            return refuse(
                self,
                why,
                "a format shows a whole number (`_i`), a float (`_f`), a character, or text; write what other values mean with literals (`on` for a choice, a context for a flag)",
            );
        };
        // The first key, in the bakery's order, that the kind doesn't take.
        let numeric = [
            ("base", f.base.is_some()),
            ("places", f.places.is_some()),
            ("rounding", f.rounding.is_some()),
            ("grouped", f.grouped),
            ("sign", f.sign == crate::bakery::Sign::Always),
            ("digits", f.digits != 1),
            ("unit", f.unit.is_some()),
        ];
        match kind {
            Shown::Text => {
                if let Some((key, _)) = numeric.iter().find(|(_, set)| *set) {
                    refuse(
                        self,
                        format!("it has `{key}`, and a character or text takes only `width` and `align`"),
                        "name a format with only `width` and `align` for text, or remove the key",
                    );
                }
            }
            Shown::Whole if f.unit.is_none() && f.places.is_some() => refuse(
                self,
                "it has `places`, and a whole number has no digits after the point".into(),
                "remove `places`, or convert the number with `unit` (`unit: dollars,` shows cents as dollars with `places: 2`)",
            ),
            Shown::Whole if f.unit.is_none() && f.rounding.is_some() => refuse(
                self,
                "it has `rounding`, and a whole number shown in its own unit never rounds".into(),
                "remove `rounding`, or convert the number with `unit`",
            ),
            Shown::Float if f.unit.is_some() => self.err_help(
                "L0343",
                h.span,
                format!(
                    "format `{name}` converts to {}, and {shown} is a float: a float doesn't convert between units yet (L0882, LN-963)",
                    f.unit.as_ref().map_or("", |u| u.value.as_str())
                ),
                "name a format without `unit` and show the float in its own unit, or convert while the value is a whole number",
            ),
            Shown::Float if f.base.is_some_and(|b| b != 10) => refuse(
                self,
                format!("it has `base: {}`, and a float is shown in decimal", f.base.unwrap_or(10)),
                "remove `base`: hex, octal, and binary show whole numbers",
            ),
            Shown::Float if f.places.is_some() && f.rounding.is_none() => self.err_help(
                "L0342",
                h.span,
                format!(
                    "format `{name}` cuts {shown} to {} places, and names no rounding",
                    f.places.unwrap_or(0)
                ),
                "add `rounding: nearest_even,` (or `toward_negative`, `toward_positive`, `toward_zero`, `away_from_zero`) to the format: a float's digits are never cut without a named method (R25)",
            ),
            _ => {}
        }
    }

    /// Whether a value of type `t` has a plain form in a hole (LN-253):
    /// decimal for a whole number, its exact decimal for fixed point, as
    /// it is for a character or text. A float has none (LN-960). `h` is
    /// the hole, for the help.
    fn plain_form(&self, h: &Expr, t: &Ty) -> Result<(), (String, String)> {
        const LATER: &str = "bakery formats (`{x:money}`, LN-484) show whole numbers, floats, characters, and text so far, and the other kinds wait (LN-962); write what it means with literals (`on` for a choice, a context for a flag)";
        let later = |why: String| Err((why, LATER.to_string()));
        let unit = t.unit.as_deref().unwrap_or("");
        let dims = t.dims.unwrap_or(0);
        match &t.kind {
            Kind::Record(_) => {
                return later("a record has no plain form, and no format shows one".into())
            }
            Kind::Outcome(_) => {
                return Err((
                    "an outcome is read only with `on`".into(),
                    "show what each member means in its branch".into(),
                ))
            }
            Kind::Choice(_) if dims == 0 => {
                return later("a choice has no plain form, and no format shows one yet".into())
            }
            Kind::Collection(..) => {
                return Err((
                    "a collection has no plain form".into(),
                    "write its items one at a time, in a `for` context".into(),
                ))
            }
            _ => {}
        }
        // A named text type's characters are its last dimension (R95).
        let text = unit == "text" || unit == "character" || self.texts.contains_key(unit);
        // A built-in that gives a whole number or a character (LN-1240):
        // its result has no name, so no unit.
        if let ExprKind::Call { callee, args } = &h.kind {
            let plain = match callee.norm.as_str() {
                "character_code"
                | "to_count"
                | "absolute_value"
                | "file_length"
                | "argument_count"
                | "character_from_code" => true,
                // Of two floats it names a format (LN-960), as a float does.
                "minimum" | "maximum" => !args.iter().any(|a| {
                    let u = self.ty_of(a, true).unit.unwrap_or_default();
                    u.ends_with("_f") || u.ends_with("_q")
                }),
                _ => false,
            };
            if plain && !matches!(t.kind, Kind::Choice(_)) {
                return Ok(());
            }
        }
        // A whole number with no name of its own (LN-1240): a length, a
        // size, a count of restarts, a sum.
        if dims == 0
            && unit.is_empty()
            && matches!(t.kind, Kind::Scalar(Type::Whole | Type::Character))
        {
            return Ok(());
        }
        match dims {
            0 if unit == "character" => Ok(()),
            // One character of text: an element (LN-1240).
            0 if text => Ok(()),
            1 if text => Ok(()),
            0 if names::number_unit(unit).is_some() => {
                // A fixed-point value shows its exact decimal (`fixed::show`).
                if unit.ends_with("_i") || unit.ends_with("_q") {
                    Ok(())
                } else if unit.ends_with("_f") {
                    // LN-960: a float names its places and rounding.
                    Err((FLOAT_WHY.into(), float_help(h)))
                } else {
                    later(format!(
                        "a `_{}` number has no plain form, and no format shows one yet: it will need its places and rounding",
                        unit.rsplit('_').next().unwrap_or("")
                    ))
                }
            }
            // LN-917: what shows a byte or a bit pattern today.
            0 if unit == "byte" => Err((
                "a byte has no plain form (it is raw data, not a number or a character), and no format shows one yet".into(),
                "`write_output(b)` writes the byte itself, as data; to show its value, store `to_count(b)` (0 to 255) in a whole number and show that, in hex with a format of `base: 16` (LN-962)".into(),
            )),
            0 if unit == "flag" => later("a flag has no plain form, and no format shows one yet".into()),
            0 if unit.starts_with("bits") => Err((
                "a bit pattern has no plain form (it needs a base: hex, binary, or octal), and no format shows one yet".into(),
                "to show its value, store `to_count(m)` in a whole number and show that, with a format of `base: 16` or `base: 2` (LN-962)".into(),
            )),
            0 => Err((
                "its name has no unit, so its kind isn't known".into(),
                "a hole shows a whole number (`_i`), a character, or text, which the name's unit says".into(),
            )),
            _ => Err((
                "an array has no plain form".into(),
                "write its items one at a time, in a `for` context; a hole shows a whole number, a character, or text".into(),
            )),
        }
    }

    /// A side of `==` or `!=` must be present, as everywhere (R82, R91):
    /// null is no value, so it neither equals nor differs from one. A
    /// nullable side gets L0815 with the one-line form, which tests it
    /// first and compares only when it is present (R106).
    fn compared_value(&mut self, side: &Expr, other: &Expr, op: BinOp) {
        let t = self.ty_of(side, true);
        let scalar = !self.nullable_elements(side) && t.dims == Some(0);
        // An array (or a view) whose elements may be null: compared whole,
        // a null element would have to equal or differ.
        let elements = self.nullable_elements(side)
            || matches!(&side.kind, ExprKind::View { base, .. } if self.nullable_elements(base));
        if elements && t.nullable {
            return self.err_help(
                "L0815",
                side.span,
                format!(
                    "{} may hold null, and null is no value, so `{}` can't compare it",
                    self.show(side),
                    op.symbol()
                ),
                "compare the elements one at a time in a `for` loop, testing each first: `(x is not null) and (x == y)`",
            );
        }
        let (ExprKind::Name(_) | ExprKind::Field { .. }) = &side.kind else {
            return self.need_value(side);
        };
        if !(t.nullable && scalar && t.kind != Kind::Null)
            || path_of(side).is_some_and(|p| self.killed.contains(&p))
        {
            return self.need_value(side);
        }
        let x = crate::units::show(side);
        let v = match &other.kind {
            ExprKind::Binary { .. } => format!("({})", crate::units::show(other)),
            _ => crate::units::show(other),
        };
        let help = if op == BinOp::Eq {
            format!(
                "test it first, in one line: `({x} is not null) and ({x} == {v})`; the comparison runs only when `{x}` is present (R106). Or act on both cases: `on {x} {{ null {{ ... }} not null {{ ... }} }}`"
            )
        } else {
            format!(
                "say what null means here, in one line: `({x} is null) or ({x} != {v})` if null counts as different, or `({x} is not null) and ({x} != {v})` if it doesn't; the comparison runs only when `{x}` is present (R106)"
            )
        };
        self.err_help(
            "L0815",
            side.span,
            format!(
                "{} may be null, and null is no value, so `{}` can't compare it",
                self.show(side),
                op.symbol()
            ),
            help,
        );
    }

    /// Check an expression and require it to be a present value.
    fn value(&mut self, e: &Expr) {
        self.expr(e);
        self.need_value(e);
    }

    /// A proof line's expression (LN-206): a present value, with no
    /// effects, as in a function (R37).
    fn proof_value(&mut self, e: &Expr) {
        let saved = self.in_proof;
        self.in_proof = true;
        self.value(e);
        self.in_proof = saved;
    }

    /// A block's proof lines first in it: a loop's, allowed only in the
    /// one block of a context that restarts (L0910).
    fn loop_proofs(&mut self, b: &Block) {
        let allowed = self.loop_block.take().is_some_and(|p| std::ptr::eq(p, b));
        for p in b.loop_proofs() {
            if !allowed {
                self.err_help(
                    "L0910",
                    p.span,
                    "a loop's proof line stands first in the one block of a context that restarts",
                    "put it in a loop's block (`start loop_x if c { ... restart loop_x; } end loop_x;`, a plain block, or a for-each), or remove it",
                );
            }
            if !self.proof_out_of_scope(b, p) {
                self.proof_value(&p.expr);
            }
        }
    }

    /// A loop's proof line that names a value declared inside the loop, or
    /// after it starts: one error stating the scope rule, with the measure
    /// written from what is in scope where it can be (LN-1646).
    fn proof_out_of_scope(&mut self, b: &Block, p: &Proof) -> bool {
        let mut names = Vec::new();
        names_in_expr(&p.expr, &mut names);
        let Some(n) = names.iter().find(|n| {
            self.lookup(&n.norm).is_none() && self.body_decls.iter().any(|d| d.0 == n.norm)
        }) else {
            return false;
        };
        let Some((_, at, value)) = self.body_decls.iter().find(|d| d.0 == n.norm).cloned() else {
            return false;
        };
        let context = self
            .contexts
            .last()
            .cloned()
            .unwrap_or_else(|| "the loop".into());
        let (line, word) = match p.kind {
            ProofKind::Decreases => ("-- decreases", "measure"),
            ProofKind::Invariant => ("-- invariant", "invariant"),
        };
        let inside = at.line > b.open.line && at.line < b.close.line;
        let place = if inside {
            format!("inside `{context}`, after its {word}")
        } else {
            format!("on line {}, after `{context}` starts", at.line)
        };
        // Its value, when everything in it is in scope here, stands in for
        // it: `LEFT__COUNT_I` declared `:= n__count_i - i__count_i`.
        let written = value.filter(|v| {
            let mut used = Vec::new();
            names_in_expr(v, &mut used);
            used.iter().all(|u| self.lookup(&u.norm).is_some())
        });
        let help = match written {
            Some(v) => {
                let shown = crate::units::show(&v);
                let grouped = match v.kind {
                    ExprKind::Binary { .. } if !matches!(p.expr.kind, ExprKind::Name(_)) => {
                        format!("({shown})")
                    }
                    _ => shown,
                };
                let line_text = crate::units::show(&p.expr);
                let fixed = replace_word(&line_text, &n.text, &grouped);
                format!("write its value in the {word}, `{line} {fixed};`, from names declared before `start {context}`")
            }
            None => format!(
                "write the {word} from names declared before `start {context}`, or declare `{}` before the loop as a variable and assign it in the body",
                n.text
            ),
        };
        self.err_help(
            "L0605",
            n.span,
            format!(
                "`{}` is declared {place}: a loop's `{line}` names only what is in scope where the loop starts (R77)",
                n.text
            ),
            help,
        );
        true
    }

    /// A variable's predicates (LN-546), checked once it is declared:
    /// each names the variable.
    fn predicates(&mut self, b: &Block, d: &Decl) {
        for p in b.predicates_of(d) {
            self.proof_value(&p.expr);
            let mut names = Vec::new();
            names_in_expr(&p.expr, &mut names);
            if !names.iter().any(|n| n.norm == d.name.norm) {
                self.err_help(
                    "L0911",
                    p.expr.span,
                    format!(
                        "the predicate after `{}` doesn't name it",
                        d.name.text
                    ),
                    format!(
                        "a variable's `-- invariant` says what holds for `{}` after every store into it",
                        d.name.text
                    ),
                );
            }
        }
    }

    fn check_function(&mut self, f: &Function) {
        self.scopes.push(HashMap::new());
        self.in_function = !f.is_procedure;
        self.current = f.name.norm.clone();
        self.body_decls.clear();
        decls_in(&f.body, &mut self.body_decls);
        self.routine_contexts.clear();
        self.generated = f.generated.is_some();
        self.proven.clear();
        self.killed.clear();
        self.result = f
            .result
            .as_ref()
            .map(|r| self.ordered_ty(self.name_full_ty(&r.norm, usize::MAX), &f.result_order))
            .map(|t| Ty { dims: None, ..t });
        match (&f.result, &f.result_order) {
            (Some(r), order) => self.check_order(r, order),
            (None, Some(order)) => self.err_help(
                "L0833",
                order.span,
                format!(
                    "procedure `{}` has no result, so it takes no `order`",
                    f.name.text
                ),
                "an `order` after the parameters belongs to a function that returns a set",
            ),
            (None, None) => {}
        }
        for p in &f.params {
            self.check_value_name(&p.name, false);
            self.check_order(&p.name, &p.order);
            for d in p.dims.iter().flatten() {
                self.expr(d);
            }
            if names::collection_of(&p.name.norm).is_some() && !p.dims.is_empty() {
                self.err_help(
                    "L0820",
                    p.name.span,
                    format!("collection parameter `{}` takes no brackets", p.name.text),
                    "a collection is one value; its capacity travels with it",
                );
            }
            let dims = self.value_dims(&p.name.norm, p.dims.len());
            let sym = Sym::value(SymKind::Param, dims, false, None)
                .typed(self.ordered(self.name_ty(&p.name.norm), &p.order));
            self.declare_local(&p.name, sym);
        }
        for e in &f.requires {
            self.proof_value(e);
        }
        // A recursion's measure and depth (LN-550): the measure a whole
        // number, the depth a constant one at least 0 (L0908). Whether the
        // routine recurses, and with both lines, is checked once every
        // call is known (`check_recursion`).
        for e in f.decreases.iter().chain(&f.recursion) {
            self.proof_value(e);
        }
        if let Some(e) = &f.recursion {
            let before = self.diags.len();
            let depth = self.fold(e);
            match depth {
                Some(n) if n >= 0 => {}
                _ if self.diags.len() > before => {}
                _ => self.err_help(
                    "L0908",
                    e.span,
                    format!(
                        "the depth of `{}`'s recursion must be a constant whole number at least 0",
                        f.name.text
                    ),
                    "write a whole number or a constant: `-- recursion <= MAX_DEPTH__COUNT_I;`",
                ),
            }
            self.depths.insert(
                f.name.norm.clone(),
                depth.and_then(|n| n.to_i128()).filter(|n| *n >= 0),
            );
        }
        // `ensures` may name the result (e.g. `-- ensures total__count >= 0;`).
        self.scopes.push(HashMap::new());
        if let Some(r) = &f.result {
            // The function's own name stands for its result here (it
            // intentionally hides the function itself).
            let sym = Sym::value(SymKind::Constant, usize::MAX, false, None)
                .typed(self.ordered(self.name_ty(&r.norm), &f.result_order));
            self.scopes
                .last_mut()
                .expect("scope")
                .insert(r.norm.clone(), sym);
        }
        for e in &f.ensures {
            self.proof_value(e);
        }
        self.scopes.pop();
        self.block(&f.body);
        if !terminates(&f.body) {
            self.diags.push(
                Diagnostic::error(
                    "L0504",
                    f.body.close,
                    format!("`{}` can reach its end without `return`", f.name.text),
                )
                .with_help("end every path with `return`, even in procedures"),
            );
        }
        self.check_returns(&f.body, f.result.is_some());
        self.scopes.pop();
        self.in_function = false;
        self.generated = false;
        self.result = None;
    }

    fn check_returns(&mut self, b: &Block, valued: bool) {
        for s in &b.stmts {
            match &s.kind {
                StmtKind::Return { value: v, .. } => match (v, valued) {
                    (None, true) => self.err(
                        "L0506",
                        s.span,
                        format!(
                            "`{}` gives a result, so `return` needs a value",
                            self.current
                        ),
                    ),
                    (Some(e), false) => {
                        self.err("L0507", e.span, "a procedure returns with a bare `return;`")
                    }
                    _ => {}
                },
                StmtKind::Context { arms, default, .. } => {
                    for arm in arms {
                        self.check_returns(&arm.body, valued);
                    }
                    if let Some(d) = default {
                        self.check_returns(d, valued);
                    }
                }
                StmtKind::On { branches, .. } => {
                    for b in branches {
                        self.check_returns(&b.body, valued);
                    }
                }
                _ => {}
            }
        }
    }

    fn block(&mut self, b: &Block) {
        self.scopes.push(HashMap::new());
        self.loop_proofs(b);
        // Proofs made by statements of this block end with it.
        let marks = self.enter_region(&[]);
        let mut terminated = false;
        // R97: declarations come first in every block; this is the first
        // statement that isn't one.
        let mut logic: Option<Span> = None;
        for s in &b.stmts {
            match (&s.kind, logic) {
                (StmtKind::Decl(d), Some(first)) => self.err_help(
                    "L0627",
                    d.name.span,
                    format!(
                        "`{}` is declared after this block's logic starts (line {}): declarations come first in every block (R97)",
                        d.name.text, first.line
                    ),
                    {
                        // A variable's name is lower case, and a whole
                        // number's declares its range (LN-1452).
                        let variable = d.name.text.to_ascii_lowercase();
                        let whole = names::unit(&d.name.norm)
                            .and_then(names::letter)
                            == Some('i');
                        format!(
                            "move it up to the top of the block; if its value needs the statements above it, start a nested context here and declare it first inside (`start context_x {{ {} {} := ...; ... }} end context_x;`), or declare it at the top with no value (`variable {variable}{};`, R112) and assign it here",
                            if d.is_const { "constant" } else { "variable" },
                            d.name.text,
                            if whole { " range ?" } else { "" }
                        )
                    },
                ),
                (StmtKind::Decl(_), None) => {}
                (_, None) => logic = Some(s.span),
                _ => {}
            }
            if terminated {
                self.diags.push(
                    Diagnostic::error("L0508", s.span, "unreachable code")
                        .with_help("remove it; nothing after `leave`, `restart`, or `return` runs"),
                );
                terminated = false; // report once per run of dead code
            }
            let entry = self.live_proofs();
            let after = self.end_proofs(s);
            self.entry = entry;
            self.joined = None;
            self.stmt(s);
            // A store of a value known present makes its place known
            // present, as Kotlin's and TypeScript's narrowing by
            // assignment does (LN-1522): `x := 0;`, `m[k] := 1__count_i;`.
            let stored = self.stored_present(s);
            for i in after {
                self.end_proof(i);
            }
            self.proven.extend(stored);
            // What every path out of a context knows (LN-1522).
            if let Some(known) = self.joined.take() {
                self.proven.extend(known);
            }
            if let StmtKind::Decl(d) = &s.kind {
                self.predicates(b, d);
            }
            // R82: the lines after `leave context_x if x is null;` (or
            // `restart`, or `return ... if`) run only when the condition was
            // false, so `x` is present there.
            if let StmtKind::Leave { cond: Some(c), .. }
            | StmtKind::Restart { cond: Some(c), .. }
            | StmtKind::Return { cond: Some(c), .. } = &s.kind
            {
                let known = not_null_when(c, false);
                self.proven.extend(known);
            }
            // A context with one arm and no `else`, which never leaves to
            // the lines after it, is a guard too: they run only when its
            // condition was false (`start context_x if x is null { ...;
            // return ...; } end context_x;`).
            if let Some(c) = guard_context(s) {
                let known = not_null_when(c, false);
                self.proven.extend(known);
            }
            if is_terminator(s) {
                terminated = true;
            }
        }
        self.leave_region(marks);
        self.scopes.pop();
    }

    fn check_target(&mut self, target: &Name) {
        if !self.contexts.contains(&target.norm) {
            self.diags.push(
                Diagnostic::error(
                    "L0501",
                    target.span,
                    format!("`{}` is not an enclosing context", target.text),
                )
                .with_help("`leave`/`restart` must name a context this statement is inside"),
            );
        }
    }

    /// Naming rules shared by every context. `loops`: it is a for-each,
    /// or a `restart` names it, so it is named `loop_x`; any other is
    /// `context_x` (R39, LN-1012, LN-1383).
    fn check_context_names(&mut self, name: &Name, end_name: &Name, loops: bool) {
        let (want, other) = if loops {
            (names::LOOP_PREFIX, names::CONTEXT_PREFIX)
        } else {
            (names::CONTEXT_PREFIX, names::LOOP_PREFIX)
        };
        let named = names::is_context_name(&name.norm) || names::is_loop_name(&name.norm);
        // `loop_`, `context_`, or the word alone: only the prefix (LN-1650).
        let bare = name.norm.trim_end_matches('_');
        if !named && (bare == "loop" || bare == "context") {
            let example = if loops { "loop_scan" } else { "context_found" };
            self.err_help(
                "L0401",
                name.span,
                format!(
                    "context name `{}` is only a prefix: the prefix needs a word after it, `{example}`",
                    name.text
                ),
                format!(
                    "rename it `{want}` and a word saying what the context does, such as `{example}`, here and at its `end`"
                ),
            );
        } else if !named {
            self.diags.push(
                Diagnostic::error(
                    "L0401",
                    name.span,
                    format!(
                        "context name `{}` must start with `context_`, or `loop_` for a context that loops",
                        name.text
                    ),
                )
                .with_help(format!("rename it `{want}{}`", name.text)),
            );
        } else if name.norm.starts_with(other) {
            let rest = &name.text[other.len()..];
            let msg = if loops {
                format!(
                    "`{}` loops, since it is a for-each or a `restart` names it, so it is named `loop_{rest}`",
                    name.text
                )
            } else {
                format!(
                    "`{}` never restarts, so it doesn't loop and is named `context_{rest}`",
                    name.text
                )
            };
            self.diags.push(
                Diagnostic::error("L0307", name.span, msg).with_help(format!(
                    "rename it `{want}{rest}`, here and wherever it is named: a for-each, or a context a `restart` names, is named `loop_`, any other `context_` (LN-1012, LN-1383)"
                )),
            );
        } else {
            names::check_shape(&name.text, name.span, &mut self.diags);
        }
        if end_name.norm != name.norm {
            self.err(
                "L0404",
                end_name.span,
                format!(
                    "`end {}` does not match `start {}`",
                    end_name.text, name.text
                ),
            );
        }
        if self.contexts.contains(&name.norm) || self.lookup(&name.norm).is_some() {
            self.err(
                "L0607",
                name.span,
                format!("`{}` reuses a name from an enclosing scope", name.text),
            );
        } else if let Some(first) = self.routine_contexts.get(&name.norm).copied() {
            // Two contexts named alike, one after the other (LN-1527): a
            // `leave` or an `end` names one place, and a search finds it.
            if !self.generated {
                self.err_help(
                    "L0414",
                    name.span,
                    format!(
                        "`{}` is the name of another context in `{}` (line {})",
                        name.text, self.current, first.line
                    ),
                    format!(
                        "give each context in a routine its own name, after what it does: `{}_rows` and `{}_columns`, say",
                        name.text, name.text
                    ),
                );
            }
        } else {
            self.routine_contexts.insert(name.norm.clone(), name.span);
        }
    }

    fn check_arm_body(&mut self, name: &Name, body: &Block) {
        self.block(body);
        if !terminates(body) {
            self.diags.push(
                Diagnostic::error(
                    "L0502",
                    body.close,
                    format!(
                        "context `{}` can reach the end of this block without {}",
                        name.text,
                        if name.norm.starts_with("loop_") {
                            "`leave`, `restart`, or `return`"
                        } else {
                            "`leave` or `return`"
                        }
                    ),
                )
                .with_help(if name.norm.starts_with("loop_") {
                    format!(
                        "end every path with `leave {0};`, `restart {0};`, or `return`",
                        name.text
                    )
                } else {
                    // `restart` would make it a loop (L0307) and run it
                    // again (LN-1451).
                    format!(
                        "end every path with `leave {0};` (or `return`): `leave` goes on after `end {0}`",
                        name.text
                    )
                }),
            );
        }
    }

    /// The proofs that hold here.
    fn live_proofs(&self) -> Vec<String> {
        self.proven
            .iter()
            .filter(|p| !p.is_empty())
            .cloned()
            .collect()
    }

    /// A path out of the context `name`, where `known` are present: what
    /// holds after the context is what every path out of it knows
    /// (LN-1522).
    fn exit(&mut self, name: &str, known: Vec<String>) {
        if let Some((_, set)) = self.exits.iter_mut().rev().find(|(n, _)| n == name) {
            *set = Some(match set.take() {
                None => known,
                Some(old) => old.into_iter().filter(|p| known.contains(p)).collect(),
            });
        }
    }

    /// The place a statement stores a value known present into, which is
    /// known present after it (LN-1522): `x := 0;`, a declaration with a
    /// value, `m[k] := v;`.
    fn stored_present(&self, s: &Stmt) -> Option<String> {
        // `m := m.add(k, v);` makes `m[k]` present (LN-1524).
        if let StmtKind::Assign { target, value } = &s.kind {
            if let Some((m, Method::Add, [k, _])) = crate::builtins::in_place_method(target, value)
            {
                if is_map_name(&m.norm) {
                    return map_key(k).map(|k| format!("{}[{k}]", m.norm));
                }
            }
        }
        let (path, value) = match &s.kind {
            StmtKind::Assign { target, value } => (path_of(target)?, value),
            StmtKind::Decl(Decl {
                name,
                init: Some(Init::Expr(value)),
                ..
            }) => (name.norm.clone(), value),
            _ => return None,
        };
        let t = self.ty_of(value, true);
        (t.dims == Some(0) && !t.nullable && t.kind != Kind::Null && t.kind != Kind::Unknown)
            .then_some(path)
    }

    /// Enter a region where `paths` are known present. Returns the marks
    /// for `leave_region`.
    fn enter_region(&mut self, paths: &[String]) -> (usize, usize) {
        let marks = (self.proven.len(), self.killed.len());
        self.proven.extend(paths.iter().cloned());
        marks
    }

    /// End, before statement `s`, every proof whose variable `s` may
    /// assign (R82, L0815). Returns the proofs to end after `s` instead:
    /// those of the variable that `s` itself stores to (`x := f(x);`,
    /// `x.f();`), whose right side is evaluated before the store.
    fn end_proofs(&mut self, s: &Stmt) -> Vec<usize> {
        let mut after = Vec::new();
        for i in 0..self.proven.len() {
            if self.proven[i].is_empty() {
                continue;
            }
            let p = self.proven[i].clone();
            // A map lookup's proof (`m[k]`) says the key is present: a
            // store of an item (`m[j] := v;`) never removes one, so only
            // assigning the whole map ends it, or changing the key.
            let lookup = p.ends_with(']');
            let (mut assigned, mut stores) = (false, false);
            for (k, root) in proof_roots(&p).into_iter().enumerate() {
                let global = self.lookup(root).is_some_and(|s| s.is_global);
                let hit = if lookup && k == 0 {
                    stmt_replaces_root(s, root, global)
                } else {
                    stmt_assigns_root(s, root, global)
                };
                if !hit {
                    continue;
                }
                assigned = true;
                stores |= match &s.kind {
                    StmtKind::Assign { target, .. } | StmtKind::AssignList { target, .. } => {
                        root_name(target).is_some_and(|n| n.norm == root)
                    }
                    _ => false,
                };
            }
            if !assigned {
                continue;
            }
            if stores {
                after.push(i);
            } else {
                self.end_proof(i);
            }
        }
        after
    }

    /// End proof `i` for the rest of its branch.
    fn end_proof(&mut self, i: usize) {
        let p = std::mem::take(&mut self.proven[i]);
        if !p.is_empty() && !self.killed.contains(&p) {
            self.killed.push(p);
        }
    }

    fn leave_region(&mut self, (p, k): (usize, usize)) {
        self.proven.truncate(p);
        self.killed.truncate(k);
    }

    fn stmt(&mut self, s: &Stmt) {
        self.whole_call = match &s.kind {
            StmtKind::Decl(Decl {
                init: Some(Init::Expr(e)),
                ..
            })
            | StmtKind::Assign { value: e, .. }
            | StmtKind::Return { value: Some(e), .. } => match &e.kind {
                // How a converting store rounds (R25) belongs to the store,
                // so `x := measured__feet_i().round_toward_zero();` reads
                // the result whole.
                ExprKind::MethodCall {
                    receiver, method, ..
                } if Rounding::from_method(&method.norm).is_some()
                    && matches!(
                        receiver.kind,
                        ExprKind::Call { .. } | ExprKind::MethodCall { .. }
                    ) =>
                {
                    Some(receiver.span)
                }
                ExprKind::Call { .. } | ExprKind::MethodCall { .. } => Some(e.span),
                _ => None,
            },
            _ => None,
        };
        self.stmt_kind(s);
        self.whole_call = None;
    }

    fn stmt_kind(&mut self, s: &Stmt) {
        match &s.kind {
            StmtKind::Decl(d) => {
                self.check_value_name(&d.name, d.is_const);
                let sizes = self.check_decl_body(d);
                let const_value = self.const_int(&d.init, d.is_const);
                let kind = if d.is_const {
                    SymKind::Constant
                } else {
                    SymKind::Variable
                };
                // A text variable states its capacity (LN-1483): one error
                // here, not one at each use.
                let mut dims = self.value_dims(&d.name.norm, d.dims.len());
                if !d.is_const && d.dims.is_empty() && names::is_text_unit(&d.name.norm) {
                    self.err_help(
                        "L0609",
                        d.name.span,
                        format!("`{}` is text with no capacity", d.name.text),
                        format!(
                            "text holds up to its capacity, written in brackets, the most it holds: `variable {}[80__count_i] := ...;` (a whole input file may need `[20_000__count_i]`)",
                            d.name.text
                        ),
                    );
                    dims = usize::MAX;
                }
                // A text constant read from a file has no size (L0852,
                // reported when sizing): one error, not one at each use
                // (LN-1662).
                if d.is_const
                    && d.dims.is_empty()
                    && names::is_text_unit(&d.name.norm)
                    && d.init
                        .as_ref()
                        .and_then(crate::sizes::read_file_of)
                        .is_some()
                {
                    dims = usize::MAX;
                }
                let sym = Sym::value(kind, dims, false, const_value)
                    .typed(self.ordered(self.name_ty(&d.name.norm), &d.order))
                    .indexed_by(self.dim_choices(&d.dims))
                    .sized(sizes);
                self.declare_local(&d.name, sym);
            }
            StmtKind::AssignList { target, init } => self.assign_list(target, init),
            StmtKind::Assign { target, value } if self.array_op_rank(value).is_some() => {
                // An array operation, element by element (LN-590).
                self.place(target);
                self.allow_array(value);
                self.expr(value);
                let rank = self.array_op_rank(value).expect("checked");
                self.array_assignment(target, value, rank);
            }
            StmtKind::Assign { target, value } => {
                self.place(target);
                // `m := m.add(key, value);` is where a map's `add` stands
                // (LN-1524).
                self.map_add = match crate::builtins::in_place_method(target, value) {
                    Some((m, Method::Add, _)) if is_map_name(&m.norm) => Some(value.span),
                    _ => None,
                };
                // `add` only adds (LN-1550): a key known present is
                // updated with a store instead.
                if let Some((m, Method::Add, [k, v])) =
                    crate::builtins::in_place_method(target, value)
                {
                    let present = is_map_name(&m.norm)
                        && map_key(k)
                            .is_some_and(|key| self.proven.contains(&format!("{}[{key}]", m.norm)));
                    if present {
                        let (key, v) = (crate::units::show(k), crate::units::show(v));
                        self.err_help(
                            "L0878",
                            value.span,
                            format!(
                                "`{0}.add({key}, ...)` adds a key, and `{key}` is already in `{0}`",
                                m.text
                            ),
                            format!(
                                "update a key that is present with a store, `{0}[{key}] := {v};` (LN-1550): `add` only adds a key that is missing",
                                m.text
                            ),
                        );
                    }
                }
                // `m[key] := value;` updates a key that is present: one
                // the checker can't show present is added with `add`.
                if let ExprKind::Index { base, indices } = &target.kind {
                    let present = path_of(target).is_some_and(|p| self.proven.contains(&p));
                    // A key from `first` is L0826 alone (LN-1519).
                    let from_first = indices.first().is_some_and(starts_with_first);
                    if is_map_name(&base.norm) && !present && !from_first {
                        let key = indices.first().map(crate::units::show).unwrap_or_default();
                        let v = crate::units::show(value);
                        self.err_help(
                            "L0839",
                            target.span,
                            format!(
                                "`{}[{key}] :=` updates a key that is present, and `{key}` may be missing from `{}`",
                                base.text, base.text
                            ),
                            format!(
                                "add the key with its value, `{0} := {0}.add({key}, {v});` (LN-1524); or update it where it is known present: after `{0}.contains({key})` or `{0}[{key}] is not null`{1}, or after the key was added",
                                base.text,
                                match indices.first().map(|k| &k.kind) {
                                    Some(ExprKind::Name(_)) => format!(", inside `for {key} in {}`", base.text),
                                    _ => String::new(),
                                }
                            ),
                        );
                    }
                }
                // A whole array may be assigned (`b := a;`), as from a call,
                // and a view copied into an array (R84).
                self.read(value);
                let want = self.target_ty(target);
                if want.dims == Some(0) {
                    self.holes_in_single(value, &target_text(target));
                }
                // A map's item is never null, though its lookup may be
                // (LN-1530): `m[k] := m[j];` stores a value that is present.
                let got = self.ty_of(value, true);
                let map_store = matches!(&target.kind,
                    ExprKind::Index { base, .. } if is_map_name(&base.norm));
                if map_store && got.nullable && got.kind != Kind::Null && got.dims == Some(0) {
                    let help = self.nullable_help(value);
                    self.err_help(
                        "L0815",
                        value.span,
                        format!(
                            "{} may be null, and a map holds no null: `{}` stores a value that is present",
                            self.show(value),
                            crate::units::show(target)
                        ),
                        help,
                    );
                } else {
                    self.check_store(&want, value, &target_text(target), true);
                }
                self.view_dims(want.dims, value, &target_text(target));
                if matches!(value.kind, ExprKind::View { .. }) && want.dims == Some(0) {
                    self.err_help(
                        "L0823",
                        value.span,
                        format!(
                            "a view is an array, and `{}` is a single value",
                            target_text(target)
                        ),
                        "copy a view into an array or text, or index it: `line__text[first + 6__count_i]`",
                    );
                }
            }
            // `lane debug`'s expression (LN-1591): its value is shown, so it
            // may be any expression, checked as a function's body is (R37):
            // it calls no procedure and changes nothing outside.
            StmtKind::Discard(e) if self.evaluate == Some(e.span) => {
                let in_function = std::mem::replace(&mut self.in_function, true);
                self.expr(e);
                self.in_function = in_function;
            }
            StmtKind::Discard(e) => match &e.kind {
                ExprKind::MethodCall {
                    receiver,
                    method,
                    args,
                } if Method::find(&method.norm).is_some() => {
                    // The language's methods change nothing (R92), so there
                    // is nothing to discard.
                    let m = Method::find(&method.norm).expect("checked");
                    self.lang_method(receiver, m, method, args, e.span);
                    let x = expr_text(receiver);
                    let help = if m.gives_collection() {
                        format!(
                            "to change `{x}`, assign the result: `{x} := {x}.{}(...);`",
                            m.name()
                        )
                    } else {
                        "remove the statement".to_string()
                    };
                    self.err_help(
                        "L0817",
                        e.span,
                        format!(
                            "`{}` changes nothing, so its result has nothing to discard",
                            m.name()
                        ),
                        help,
                    );
                }
                ExprKind::Call { callee, args }
                | ExprKind::MethodCall {
                    method: callee,
                    args,
                    ..
                } if matches!(self.ty_of(e, false).kind, Kind::Outcome(_)) => {
                    match &e.kind {
                        ExprKind::MethodCall { receiver, .. } => {
                            self.method_call(receiver, callee, args, e.span, false)
                        }
                        _ => self.call(callee, args, e.span, false, false),
                    }
                    let t = self.ty_of(e, false);
                    self.err_help(
                        "L0832",
                        e.span,
                        format!(
                            "the result of `{}` is a {}, which can't be discarded",
                            callee.text,
                            self.describe(&t)
                        ),
                        "an outcome says whether something worked: handle every member with `on`",
                    );
                }
                ExprKind::Call { callee, args }
                | ExprKind::MethodCall {
                    method: callee,
                    args,
                    ..
                } => {
                    // A procedure that gives nothing has nothing to discard;
                    // one that gives a result is discarded as a function's is.
                    let procedure = self
                        .lookup(&callee.norm)
                        .is_some_and(|s| s.kind == SymKind::Function && s.is_procedure && !s.gives);
                    if procedure {
                        self.err_help(
                            "L0817",
                            e.span,
                            format!("procedure `{}` has no result to discard", callee.text),
                            format!("call it directly: `{}(...);`", callee.text),
                        );
                    }
                    self.whole_call = Some(e.span);
                    match &e.kind {
                        ExprKind::MethodCall { receiver, .. } => {
                            self.method_call(receiver, callee, args, e.span, procedure)
                        }
                        _ => self.call(callee, args, e.span, procedure, false),
                    }
                }
                _ => {
                    self.expr(e);
                    self.err_help(
                        "L0817",
                        e.span,
                        "`null :=` discards the result of a function call, and this is not a call",
                        "remove the statement: a value that isn't stored has no effect",
                    );
                }
            },
            StmtKind::Call(e) => {
                if let ExprKind::Call { callee, args } = &e.kind {
                    self.call(callee, args, e.span, true, false);
                }
            }
            StmtKind::Return { value: v, cond } => {
                if let Some(c) = cond {
                    self.value(c);
                }
                if let Some(e) = v {
                    // The value is worked out only when the condition is
                    // true: `return x + 1__count_i if x is not null;`.
                    let known: Vec<String> =
                        cond.iter().flat_map(|c| not_null_when(c, true)).collect();
                    let marks = self.enter_region(&known);
                    // A whole array may be returned (result slot, R37).
                    self.arg(e);
                    if let Some(want) = self.result.clone() {
                        let what = self.current.clone();
                        self.check_store(&want, e, &what, true);
                    }
                    self.leave_region(marks);
                }
            }
            StmtKind::Leave { target, cond } | StmtKind::Restart { target, cond } => {
                self.check_target(target);
                if let Some(c) = cond {
                    self.value(c);
                }
                // A path out of the context, taken when the condition is
                // true (LN-1522).
                if let StmtKind::Leave { .. } = &s.kind {
                    let mut known = self.live_proofs();
                    known.extend(cond.iter().flat_map(|c| not_null_when(c, true)));
                    self.exit(&target.norm, known);
                }
            }
            StmtKind::Context {
                name,
                each,
                arms,
                default,
                end_name,
            } => {
                // What holds where the context is passed by with no arm
                // taken (LN-1522): before it, for one that doesn't loop;
                // after its assignments end their proofs, for one that does.
                let entry = std::mem::take(&mut self.entry);
                let live = self.live_proofs();
                self.exits.push((name.norm.clone(), None));
                let blocks: Vec<&Block> = arms.iter().map(|a| &a.body).chain(default).collect();
                let restarts = restarts_in(&blocks, &name.norm);
                // Every for-each is a loop, whatever its body (LN-1383);
                // one that never restarts reads only its first item.
                let loops = restarts || each.is_some();
                self.check_context_names(name, end_name, loops);
                if let (Some(each), false) = (each, restarts) {
                    let loop_name = match name.text.get(..names::CONTEXT_PREFIX.len()) {
                        Some(p) if p.eq_ignore_ascii_case(names::CONTEXT_PREFIX) => {
                            format!("{}{}", names::LOOP_PREFIX, &name.text[p.len()..])
                        }
                        _ => name.text.clone(),
                    };
                    self.diags.push(
                        Diagnostic::warning(
                            "L0918",
                            name.span,
                            format!(
                                "`{}` never restarts, so `{}` is only ever its first item",
                                name.text, each.item.text
                            ),
                        )
                        .with_help(format!(
                            "a for-each moves to the next item at `restart {loop_name}`: restart it where the next item should be read, or read the one item it needs without a loop (LN-1383)"
                        )),
                    );
                }
                if !arms.is_empty() {
                    match default {
                        // R49 (narrowed): only chains with `else if` need a final `else`.
                        None if arms.len() == 1 => {}
                        None => self.diags.push(
                            Diagnostic::error(
                                "L0211",
                                end_name.span,
                                format!("`else if` chain in `{}` has no final `else`", name.text),
                            )
                            .with_help(
                                "add an `else` arm with a comment saying why nothing happens",
                            ),
                        ),
                        Some(d) if exit_only(d) && !self.has_comment(d) => self.diags.push(
                            Diagnostic::error(
                                "L0210",
                                d.open,
                                "an `else` arm that only exits must say why in a comment",
                            )
                            .with_help("add a comment such as `// nothing to do: input finished`"),
                        ),
                        Some(_) => {}
                    }
                }
                self.contexts.push(name.norm.clone());
                // A loop's proof lines go in its one block (L0910).
                let blocks: Vec<&Block> = arms.iter().map(|a| &a.body).chain(default).collect();
                if let ([only], true) = (blocks.as_slice(), restarts_in(&blocks, &name.norm)) {
                    self.loop_block = Some(*only as *const Block);
                }
                // R76: the item of a for-each is a read-only copy of each
                // element, visible only inside the body. A collection gives
                // its items in order: a queue oldest first, a set sorted, a
                // map its keys sorted (R92).
                if let Some(fe) = each {
                    self.read(&fe.array);
                    let array = self.ty_of(&fe.array, true);
                    let collection = self.coll_of(&array).map(|(_, item, _)| item);
                    if array.dims == Some(0) && collection.is_none() {
                        self.err(
                            "L0412",
                            fe.array.span,
                            "`for ... in` needs an array or a collection",
                        );
                    }
                    self.check_value_name(&fe.item, false);
                    self.scopes.push(HashMap::new());
                    let element = match collection {
                        Some(item) => item,
                        None => Ty {
                            dims: Some(array.dims.map_or(0, |d| d.saturating_sub(1))),
                            ..array
                        },
                    };
                    let item_dims = element.dims.unwrap_or(0);
                    let item_ty = self.name_ty(&fe.item.norm);
                    let special = |k: &Kind| {
                        matches!(
                            k,
                            Kind::Record(_)
                                | Kind::Choice(_)
                                | Kind::Outcome(_)
                                | Kind::Collection(..)
                        )
                    };
                    let kinds_differ = item_ty.0 != element.kind
                        && (special(&item_ty.0) || special(&element.kind))
                        && item_ty.0 != Kind::Unknown
                        && element.kind != Kind::Unknown;
                    if kinds_differ {
                        let (w, g) = (
                            self.describe(&Ty {
                                kind: item_ty.0.clone(),
                                nullable: false,
                                dims: Some(0),
                                unit: item_ty.2.clone(),
                            }),
                            self.describe(&Ty {
                                dims: Some(0),
                                ..element.clone()
                            }),
                        );
                        self.err_help(
                            "L0818",
                            fe.item.span,
                            format!("`{}` holds a {w}, but the items are {g}s", fe.item.text),
                            "name the item after what the array or collection holds",
                        );
                    }
                    let want = Ty {
                        kind: item_ty.0.clone(),
                        nullable: item_ty.1,
                        dims: Some(item_dims),
                        unit: item_ty.2.clone(),
                    };
                    if element.nullable && !want.nullable {
                        self.err_help(
                            "L0815",
                            fe.item.span,
                            format!(
                                "the items of {} may be null, but `{}` is not nullable",
                                self.show(&fe.array),
                                fe.item.text
                            ),
                            "name the item nullable (a final `_n`, `_i_n` for a whole number) and check each one",
                        );
                    }
                    self.declare_local(
                        &fe.item,
                        Sym::value(SymKind::Constant, item_dims, false, None).typed(item_ty),
                    );
                }
                // R55: an arm runs only when the arms before it were false,
                // so `if x is null { ... } else { x is present here }`.
                let mut before: Vec<String> = Vec::new();
                for arm in arms {
                    let marks = self.enter_region(&before);
                    self.value(&arm.cond);
                    self.leave_region(marks);
                    let mut known = before.clone();
                    known.extend(not_null_when(&arm.cond, true));
                    let marks = self.enter_region(&known);
                    self.check_arm_body(name, &arm.body);
                    self.leave_region(marks);
                    before.extend(not_null_when(&arm.cond, false));
                }
                // A for-each over a map that never assigns the whole map
                // reads each key's value as present (LN-1520): a store of
                // an item never removes a key.
                let mut known_each = before.clone();
                if let Some(fe) = each {
                    if let ExprKind::Name(m) = &fe.array.kind {
                        let global = self.lookup(&m.norm).is_some_and(|s| s.is_global);
                        let replaced = blocks.iter().any(|b| {
                            b.stmts
                                .iter()
                                .any(|s| stmt_replaces_root(s, &m.norm, global))
                        });
                        if is_map_name(&m.norm) && !replaced {
                            known_each.push(format!("{}[{}]", m.norm, fe.item.norm));
                        }
                    }
                }
                if let Some(d) = default {
                    let marks = self.enter_region(&known_each);
                    self.check_arm_body(name, d);
                    self.leave_region(marks);
                }
                if each.is_some() {
                    self.scopes.pop();
                }
                self.contexts.pop();
                // The lines after the context know what every path out of
                // it knows (LN-1522): each `leave` of it, and passing it by
                // when no arm runs (an `if` with no `else`, a for-each whose
                // items run out).
                let fall = if each.is_some() {
                    Some(live)
                } else if arms.is_empty() || default.is_some() {
                    None
                } else {
                    let mut base = if restarts { live } else { entry };
                    base.extend(before);
                    Some(base)
                };
                let left = self.exits.pop().and_then(|(_, set)| set);
                self.joined = self.join([left, fall]);
            }
            StmtKind::On {
                name,
                value,
                branches,
                end_name,
            } => {
                let blocks: Vec<&Block> = branches.iter().map(|b| &b.body).collect();
                self.check_context_names(name, end_name, restarts_in(&blocks, &name.norm));
                self.expr(value);
                self.check_on_cases(name, value, branches);
                let path = path_of(value);
                let outcome = match self.ty_of(value, false).kind {
                    Kind::Outcome(o) => self.outcomes.get(&o).cloned(),
                    _ => None,
                };
                self.contexts.push(name.norm.clone());
                self.exits.push((name.norm.clone(), None));
                for b in branches {
                    let present = matches!(b.labels.as_slice(), [OnLabel::NotNull(_)]);
                    let mut known: Vec<String> = match (&path, present) {
                        (Some(p), true) => vec![p.clone()],
                        _ => Vec::new(),
                    };
                    // R38: a payload is readable only in its member's own
                    // branch, as a field of the value `on` acts on.
                    if let (Some(p), Some(o), [OnLabel::Member(m)]) =
                        (&path, &outcome, b.labels.as_slice())
                    {
                        let k = o.members.iter().position(|x| x.norm == m.norm);
                        for f in k.and_then(|k| o.payloads.get(k)).into_iter().flatten() {
                            known.push(format!("{p}.{}", f.name.norm));
                        }
                    }
                    let marks = self.enter_region(&known);
                    self.check_arm_body(name, &b.body);
                    self.leave_region(marks);
                }
                self.contexts.pop();
                // One branch always runs: the lines after know what every
                // `leave` of it knows (LN-1522).
                let left = self.exits.pop().and_then(|(_, set)| set);
                self.joined = self.join([left, None]);
            }
        }
    }

    /// The proofs common to every path out of a context (`None`: a path
    /// that can't be taken), of names still declared after it (LN-1522).
    fn join(&self, paths: [Option<Vec<String>>; 2]) -> Option<Vec<String>> {
        let mut paths = paths.into_iter().flatten();
        let mut known = paths.next()?;
        for other in paths {
            known.retain(|p| other.contains(p));
        }
        known.retain(|p| proof_roots(p).iter().all(|r| self.lookup(r).is_some()));
        known.dedup();
        Some(known)
    }

    /// R81: every case of the `on` value appears exactly once.
    fn check_on_cases(&mut self, name: &Name, value: &Expr, branches: &[OnBranch]) {
        if matches!(&value.kind, ExprKind::Call { callee, .. } if callee.norm == "compare") {
            self.check_compare_arms(name, branches);
            return;
        }
        let mut ty = self.ty_of(value, false);
        let labels: Vec<&OnLabel> = branches.iter().flat_map(|b| b.labels.iter()).collect();
        // LN-980: a nullable choice known present here (the `not null`
        // branch of an outer `on`, or after a guard) is dispatched on its
        // members (R81, R82).
        if ty.nullable && on_members(branches) && !self.ty_of(value, true).nullable {
            ty.nullable = false;
        }
        let text_value = ty.dims == Some(1)
            && ty
                .unit
                .as_deref()
                .is_some_and(|u| self.texts.contains_key(u));
        if ty.dims.is_some_and(|d| d > 0) && !text_value {
            self.err_help(
                "L0812",
                value.span,
                "`on` acts on a single value, not an array",
                "use `start loop_each for item in array { ... }`, then `on` the item",
            );
            return;
        }
        if ty.nullable && ty.kind != Kind::Null {
            if path_of(value).is_none() {
                self.err_help(
                    "L0812",
                    value.span,
                    "`on` a nullable value needs a variable or field, so `not null` can use it",
                    "copy the value into a constant first: `constant BEST__POSITION_I_N := ...;`",
                );
            }
            let mut nulls = 0;
            let mut not_nulls = 0;
            for l in &labels {
                match l {
                    OnLabel::Null(_) => nulls += 1,
                    OnLabel::NotNull(_) => not_nulls += 1,
                    OnLabel::Member(m) => self.err_help(
                        "L0811",
                        m.span,
                        format!(
                            "`{}` is nullable, so its cases are `null` and `not null`, not `{}`",
                            expr_text(value),
                            m.text
                        ),
                        "to act on the choice inside, nest a second `on` over the same name in the `not null` branch, where it is known present, and list the members there",
                    ),
                }
            }
            let mut problems = Vec::new();
            if nulls == 0 {
                problems.push("`null` is missing".to_string());
            }
            if not_nulls == 0 {
                problems.push("`not null` is missing".to_string());
            }
            if nulls > 1 {
                problems.push("`null` appears more than once".to_string());
            }
            if not_nulls > 1 {
                problems.push("`not null` appears more than once".to_string());
            }
            if !problems.is_empty() {
                self.err_help(
                    "L0811",
                    name.span,
                    format!("`on {}`: {}", expr_text(value), problems.join("; ")),
                    "a nullable value has two cases: `null { ... }` and `not null { ... }`",
                );
            }
            return;
        }
        if let Kind::Outcome(o) = &ty.kind {
            if path_of(value).is_none() {
                self.err_help(
                    "L0812",
                    value.span,
                    "`on` an outcome needs a variable or field, so each branch can read its payload",
                    "store the outcome first: `constant LINE__PARSED_LINE := parse_line__parsed_line(...);`",
                );
            }
            let Some(t) = self.outcomes.get(o).cloned() else {
                return;
            };
            self.check_members_once(name, value, &t.text, "outcome", &t.members, &labels);
            return;
        }
        let Kind::Choice(c) = &ty.kind else {
            if !matches!(ty.kind, Kind::Unknown) || path_of(value).is_none() {
                self.err_help(
                    "L0812",
                    value.span,
                    format!(
                        "`on` needs a choice or a nullable value, and {} is a {}",
                        self.show(value),
                        self.describe(&ty)
                    ),
                    "for other conditions use arms: `start context_x if a { ... } else { ... } end context_x;`",
                );
            } else {
                self.err_help(
                    "L0812",
                    value.span,
                    format!(
                        "`on` needs a choice or a nullable value; the name `{}` doesn't say it is one",
                        expr_text(value)
                    ),
                    "a choice value's unit is the choice (`kind__gate`); a nullable one ends in `_n` (`kind__gate_n`)",
                );
            }
            return;
        };
        let Some(choice) = self.choices.get(c).cloned() else {
            return;
        };
        self.check_members_once(
            name,
            value,
            &choice.text,
            "choice",
            &choice.members,
            &labels,
        );
    }

    /// `on compare(a, b)` (R20): `above`, `overlap` and `below`, each
    /// exactly once; outcomes share an arm only by being listed (L0880).
    fn check_compare_arms(&mut self, name: &Name, branches: &[OnBranch]) {
        let arms = crate::parser::COMPARE_ARMS;
        let mut count = [0usize; 3];
        for l in branches.iter().flat_map(|b| b.labels.iter()) {
            let k = match l {
                OnLabel::Member(m) => arms
                    .iter()
                    .position(|a| m.norm == format!("{a}__compare_outcome")),
                _ => None,
            };
            match k {
                Some(k) => count[k] += 1,
                None => self.err_help(
                    "L0880",
                    l.span(),
                    "a `compare` arm is `above`, `overlap`, or `below`",
                    "`above` when the first value is above the second, `below` when it is below, `overlap` when they can't be told apart (with no declared error band: equal)",
                ),
            }
        }
        let missing: Vec<String> = (0..3)
            .filter(|&k| count[k] == 0)
            .map(|k| format!("`{}`", arms[k]))
            .collect();
        let twice: Vec<String> = (0..3)
            .filter(|&k| count[k] > 1)
            .map(|k| format!("`{}`", arms[k]))
            .collect();
        let mut problems = Vec::new();
        if !missing.is_empty() {
            problems.push(format!("missing {}", missing.join(", ")));
        }
        if !twice.is_empty() {
            problems.push(format!("listed more than once: {}", twice.join(", ")));
        }
        if !problems.is_empty() {
            self.err_help(
                "L0880",
                name.span,
                format!(
                    "`on compare` must handle `above`, `overlap` and `below` exactly once: {}",
                    problems.join("; ")
                ),
                "there is no `else`: list each outcome in one arm (several may share one: `above, overlap { ... }`)",
            );
        }
    }

    /// Every member of a choice or outcome appears exactly once among the
    /// labels of an `on` (R81).
    fn check_members_once(
        &mut self,
        name: &Name,
        value: &Expr,
        type_text: &str,
        what: &str,
        members: &[Name],
        labels: &[&OnLabel],
    ) {
        let mut count: HashMap<String, usize> = HashMap::new();
        for l in labels {
            match l {
                OnLabel::Member(m) => {
                    if members.iter().any(|x| x.norm == m.norm) {
                        *count.entry(m.norm.clone()).or_default() += 1;
                    } else {
                        self.err_help(
                            "L0811",
                            m.span,
                            format!("`{}` is not a member of `{}`", m.text, type_text),
                            format!(
                                "the members are {}",
                                members
                                    .iter()
                                    .map(|x| format!("`{}`", x.text))
                                    .collect::<Vec<_>>()
                                    .join(", ")
                            ),
                        );
                    }
                }
                OnLabel::Null(s) | OnLabel::NotNull(s) => self.err_help(
                    "L0811",
                    *s,
                    format!(
                        "{} is never null, so `null` and `not null` don't apply",
                        self.show(value)
                    ),
                    format!("list the {what}'s members"),
                ),
            }
        }
        let missing: Vec<String> = members
            .iter()
            .filter(|m| !count.contains_key(&m.norm))
            .map(|m| format!("`{}`", m.text))
            .collect();
        let twice: Vec<String> = members
            .iter()
            .filter(|m| count.get(&m.norm).is_some_and(|&n| n > 1))
            .map(|m| format!("`{}`", m.text))
            .collect();
        let mut problems = Vec::new();
        if !missing.is_empty() {
            problems.push(format!("missing {}", missing.join(", ")));
        }
        if !twice.is_empty() {
            problems.push(format!("listed more than once: {}", twice.join(", ")));
        }
        if !problems.is_empty() {
            self.err_help(
                "L0811",
                name.span,
                format!(
                    "`on {}` must handle every member of `{}` exactly once: {}",
                    expr_text(value),
                    type_text,
                    problems.join("; ")
                ),
                "there is no `else`: list each member in one branch (several may share a branch: `A__X, B__X { ... }`)",
            );
        }
    }

    /// The type a value assigned to `target` must have. `m[key] := value;`
    /// stores a value, never null (R92).
    /// `grid := { all := 0 };` or `row := { a, b, c, };` (R113): the forms a
    /// declaration takes, checked as a declaration checks them against
    /// the place's own sizes.
    fn assign_list(&mut self, target: &Expr, init: &Init) {
        self.place(target);
        let want = self.target_ty(target);
        let what = target_text(target);
        if matches!(want.kind, Kind::Collection(..)) {
            // R121: `q := {};` empties a collection, the one way to.
            if !matches!(init, Init::List { items, .. } if items.is_empty()) {
                self.err_help(
                    "L0616",
                    init.span(),
                    format!("`{what}` is a collection: `{{}}` empties it, and nothing else in braces is assigned to it"),
                    "empty it with `q := {};`, then add items with its methods (`q := q.add(x);`), or assign another collection",
                );
            }
            return;
        }
        if let ExprKind::View { .. } = &target.kind {
            // A view's place (R84, R113): `{ all := v }` fills it; a list
            // needs every length known when compiling, to be checked as a
            // declaration's is.
            let elem = Ty {
                dims: Some(0),
                ..want.clone()
            };
            match (init, self.view_sizes(target)) {
                (Init::Fill { value, .. }, _) => {
                    self.expr(value);
                    self.check_store(&elem, value, &what, true);
                }
                (_, Some(sizes)) => {
                    let choices = vec![None; sizes.len()];
                    self.check_init(init, &sizes, &choices, &elem, &what);
                }
                (_, None) => self.err_help(
                    "L0823",
                    init.span(),
                    format!("a list fills `{what}` only when its lengths are known when compiling"),
                    "give the view constant lengths, `x[first + i .. first + i + 2__count_i][first + j .. first + j + 1__count_i]`, or fill it with `{ all := v }`, or assign an array of its shape",
                ),
            }
            return;
        }
        let Some((sizes, choices)) = self.target_sizes(target) else {
            if want.dims == Some(0) {
                self.err_help(
                    "L0616",
                    init.span(),
                    format!("`{what}` is a single value: only arrays take `{{ ... }}`"),
                    "assign the value itself",
                );
            }
            return;
        };
        let elem = Ty {
            dims: Some(0),
            ..want
        };
        self.check_init(init, &sizes, &choices, &elem, &what);
    }

    /// The lengths of a view of a variable's array, when all are known
    /// when compiling: a range's constant length (or, for `for all`, the
    /// dimension's size less a constant start), and the dimensions not
    /// written. An index drops its dimension.
    fn view_sizes(&self, view: &Expr) -> Option<Vec<usize>> {
        let ExprKind::View {
            base,
            start,
            length,
            rest,
        } = &view.kind
        else {
            return None;
        };
        let (sizes, _) = self.target_sizes(base)?;
        let value_of = |n: &Name| {
            self.lookup(&n.norm)
                .and_then(|s| s.int_value)
                .and_then(|v| v.to_i128())
        };
        let constant = |e: &Expr| fold_constant(e, &value_of).and_then(Result::ok);
        let offset = |e: &Expr| -> Option<i128> {
            match &e.kind {
                ExprKind::First => Some(0),
                ExprKind::Binary {
                    op: BinOp::Add,
                    lhs,
                    rhs,
                } if matches!(lhs.kind, ExprKind::First) => constant(rhs),
                _ => None,
            }
        };
        let range = |size: usize, start: &Expr, length: Option<&Expr>| -> Option<usize> {
            let n = match length {
                Some(l) => constant(l)?,
                None => size as i128 - offset(start)?,
            };
            usize::try_from(n).ok()
        };
        let mut out = vec![range(*sizes.first()?, start, length.as_deref())?];
        for (k, part) in rest.iter().enumerate() {
            let size = *sizes.get(k + 1)?;
            if let Some(l) = &part.length {
                out.push(range(size, &part.start, l.as_ref())?);
            }
        }
        out.extend(sizes.iter().skip(1 + rest.len()));
        Some(out)
    }

    /// The sizes (and the choices that index them, R102) of the array an
    /// assignment target names: a variable, a row of one, or an array
    /// field. `None` for a single value or a size not known.
    fn target_sizes(&self, target: &Expr) -> Option<(Vec<usize>, Vec<Option<String>>)> {
        let skip = |sizes: &[usize], choices: &[Option<String>], n: usize| {
            let sizes = sizes.get(n..).unwrap_or(&[]).to_vec();
            let choices = choices.get(n..).unwrap_or(&[]).to_vec();
            (!sizes.is_empty()).then_some((sizes, choices))
        };
        match &target.kind {
            ExprKind::Name(n) => {
                let sym = self.lookup(&n.norm)?;
                skip(&sym.sizes, &sym.choice_dims, 0)
            }
            ExprKind::Index { base, indices } => {
                let sym = self.lookup(&base.norm)?;
                skip(&sym.sizes, &sym.choice_dims, indices.len())
            }
            ExprKind::Field { base, field } => {
                let f = self.field_ty(base, field)?;
                skip(&f.sizes, &f.choices, 0)
            }
            ExprKind::Element { base, indices } => match &base.kind {
                ExprKind::Field { base, field } => {
                    let f = self.field_ty(base, field)?;
                    skip(&f.sizes, &f.choices, indices.len())
                }
                _ => None,
            },
            _ => None,
        }
    }

    /// The declared field `field` of the record `base` holds.
    fn field_ty(&self, base: &Expr, field: &Name) -> Option<FieldTy> {
        let Kind::Record(r) = self.ty_of(base, false).kind else {
            return None;
        };
        let rec = self.records.get(&r)?;
        rec.fields
            .iter()
            .find(|f| f.name.norm == field.norm)
            .cloned()
    }

    fn target_ty(&self, target: &Expr) -> Ty {
        let t = self.ty_of(target, false);
        match &target.kind {
            ExprKind::Index { base, .. } if self.is_collection_name(&base.norm) => Ty {
                nullable: false,
                ..t
            },
            _ => t,
        }
    }

    fn is_collection_name(&self, norm: &str) -> bool {
        self.lookup(norm)
            .is_some_and(|s| matches!(s.ty, Kind::Collection(..)))
    }

    /// Does a path go through a map's value (`m[key].field`)?
    fn through_collection(&self, e: &Expr) -> bool {
        match &e.kind {
            ExprKind::Index { base, .. } => self.is_collection_name(&base.norm),
            ExprKind::Field { base, .. } | ExprKind::Element { base, .. } => {
                self.through_collection(base)
            }
            _ => false,
        }
    }

    /// `m[key]` (R92): only a map is indexed, by one key of its key type.
    fn collection_index(&mut self, base: &Name, indices: &[Expr], span: Span) {
        let unit = self.lookup(&base.norm).and_then(|s| s.unit.clone());
        let Some((kind, key, _)) = unit.and_then(|u| self.coll_parts(&u)) else {
            return;
        };
        for i in indices {
            self.read(i);
            self.need_value(i);
            // A key is not a position (R99): `first` and `last` belong to
            // arrays.
            if starts_with_first(i) {
                // `m[first + k]` for `m[k]` (LN-1519): the key alone.
                let help = match (kind, strip_first(i)) {
                    (CollKind::Map, Some((false, key))) => format!(
                        "write the key alone, `{0}[{1}]` (R92): a map is indexed by its key, as written, and `first` counts positions in an array; the lookup gives the key's value, or null when the key is missing, so check it before using it (`leave context_x if {0}[{1}] is null;`, L0815)",
                        base.text,
                        crate::units::show(&key)
                    ),
                    (CollKind::Map, _) => format!(
                        "write the key alone, `{}[key]` (R92): a map is indexed by its key, as written, and `first` counts positions in an array",
                        base.text
                    ),
                    _ => "a queue or a set isn't indexed; its first item is `first()` (R92)".into(),
                };
                self.err_help(
                    "L0826",
                    i.span,
                    format!(
                        "`first` is a position in an array, and `{}` is a collection{}",
                        base.text,
                        if kind == CollKind::Map {
                            ", a map indexed by its key"
                        } else {
                            ""
                        }
                    ),
                    help,
                );
            }
        }
        if kind != CollKind::Map {
            self.err_help(
                "L0822",
                span,
                format!("`{}` is a {}, which isn't indexed", base.text, kind.word()),
                "look at its ends with `first()` / `last()`, or visit every item with `for`",
            );
            return;
        }
        match indices {
            [k] => {
                let what = format!("a key of `{}`", base.text);
                self.check_store(&key, k, &what, true);
            }
            _ => self.err(
                "L0609",
                span,
                format!("a map takes one key, but {} were given", indices.len()),
            ),
        }
    }

    /// A writable place: an assignment target.
    fn place(&mut self, target: &Expr) {
        let (name, indices) = match &target.kind {
            ExprKind::Name(n) => (n, &[][..]),
            ExprKind::Index { base, indices } if self.is_collection_name(&base.norm) => {
                self.collection_index(base, indices, target.span);
                self.writable(base);
                return;
            }
            ExprKind::Index { base, indices } => (base, &indices[..]),
            ExprKind::View { base, .. } => {
                // A view written as the place of `:=` is a window of a
                // variable's array, written in place (R84, R113): the
                // array's elements change, and the view itself is never a
                // value that outlives the statement.
                self.view(target);
                if self.through_collection(base) {
                    self.err_help(
                        "L0822",
                        target.span,
                        "a map's value is changed as a whole",
                        "read it into a variable, change that, and store it back: `m[key] := value;`",
                    );
                    return;
                }
                match root_name(base) {
                    Some(root) => {
                        let root = root.clone();
                        self.writable(&root);
                    }
                    _ => self.err_help(
                        "L0823",
                        target.span,
                        "only a view of a variable's array can be assigned to",
                        "assign to a view of a variable, such as `grid__count_i[first + 2__count_i .. first + 4__count_i][first + 4__count_i .. first + 8__count_i] := { all := 0 };`",
                    ),
                }
                return;
            }
            ExprKind::Field { base, field }
                if matches!(self.ty_of(base, true).kind, Kind::Outcome(_)) =>
            {
                self.err_help(
                    "L0831",
                    field.span,
                    format!("the payload `{}` is read-only", field.text),
                    "build a new outcome instead: `x := MEMBER__OUTCOME(value);`",
                );
                return;
            }
            ExprKind::Field { .. } | ExprKind::Element { .. } => {
                // A field or element of a variable: check the path, then
                // the variable it belongs to.
                if self.through_collection(target) {
                    self.err_help(
                        "L0822",
                        target.span,
                        "a map's value is changed as a whole",
                        "read it into a variable, change that, and store it back: `m[key] := value;`",
                    );
                    return;
                }
                self.expr(target);
                match root_name(target) {
                    Some(root) => {
                        let root = root.clone();
                        self.writable(&root);
                    }
                    None => self.err(
                        "L0621",
                        target.span,
                        "this must be a variable, an array element, or a field of a variable",
                    ),
                }
                return;
            }
            _ => {
                self.err(
                    "L0621",
                    target.span,
                    "this must be a variable or an array element",
                );
                return;
            }
        };
        self.name_indices(name, indices);
        let Some(sym) = self.lookup(&name.norm).cloned() else {
            self.not_declared(name);
            return;
        };
        self.writable(name);
        // Assigning a whole array (`grid := step(grid);`) or a whole row
        // (`grid[1__count_i] := row;`) is allowed; the lengths must match, and text
        // is padded (checked when it runs).
        if !indices.is_empty() && !self.is_row(target) {
            self.check_index_count(name, &sym, indices.len());
        }
    }

    /// The variable `name` may be written here.
    fn writable(&mut self, name: &Name) {
        let Some(sym) = self.lookup(&name.norm).cloned() else {
            return;
        };
        // A value named like a function was already reported (L0410).
        if sym.kind == SymKind::Function && self.clashed.contains(&name.norm) {
            return;
        }
        match sym.kind {
            SymKind::Constant => {
                // LN-1462: a constant is its value.
                let variable = name.text.to_ascii_lowercase();
                self.diags.push(
                    Diagnostic::error(
                        "L0606",
                        name.span,
                        format!("`{}` is a constant, so it is never assigned", name.text),
                    )
                    .with_help(format!(
                        "a constant is its value; to change a value, declare it a variable, `variable {variable} ...`, lower case"
                    )),
                );
            }
            SymKind::Param => {
                // The copy to work on, written out (LN-1652): an array
                // takes the parameter's shape (LN-058).
                let unit = names::unit(&name.norm).unwrap_or("count_i");
                let range = if names::letter(unit) == Some('i') {
                    " range ?"
                } else {
                    ""
                };
                let copy = if sym.dims > 0 {
                    format!(
                        "`variable copy__{unit}[same as {0}]{range} := {0};`, whose shape is `{0}`'s (LN-058)",
                        name.text
                    )
                } else {
                    format!("`variable copy__{unit}{range} := {};`", name.text)
                };
                self.diags.push(
                    Diagnostic::error("L0606", name.span, format!("`{}` is read-only", name.text))
                        .with_help(format!(
                            "parameters are read-only copies: copy it into a local variable and change that, {copy}"
                        )),
                );
            }
            SymKind::Function => {
                self.err("L0608", name.span, format!("`{}` is a function", name.text));
            }
            _ => {}
        }
        if sym.is_global && self.in_function {
            self.diags.push(
                Diagnostic::error(
                    "L0614",
                    name.span,
                    format!("a function cannot write global `{}`", name.text),
                )
                .with_help("use a `procedure`, or keep the state local"),
            );
        }
    }

    fn check_index_count(&mut self, name: &Name, sym: &Sym, count: usize) {
        if sym.kind == SymKind::Function || sym.dims == usize::MAX || sym.dims == count {
            return;
        }
        // An element of an array of a named text type is a whole text.
        if count + 1 == sym.dims && self.text_size(&name.norm).is_some() {
            return;
        }
        if sym.dims == 0 {
            let mut d = Diagnostic::error(
                "L0609",
                name.span,
                format!("`{}` is not an array", name.text),
            );
            if names::unit(&name.norm) == Some("text") {
                d = d.with_help(if sym.kind == SymKind::Constant {
                    format!(
                        "text is indexed as an array of characters, so it needs a size: a constant takes it from its value when that has one known when compiling (R109); otherwise write the most it holds, `{}[80__count_i]`",
                        name.text
                    )
                } else {
                    format!(
                        "text is indexed as an array of characters, so it needs a size: declare it as `{}[80__count_i]`",
                        name.text
                    )
                });
            }
            self.diags.push(d);
        } else {
            self.err(
                "L0609",
                name.span,
                format!(
                    "`{}` has {} dimension(s) but {} index(es) were given",
                    name.text, sym.dims, count
                ),
            );
        }
    }

    /// A count (a view's length): a present whole number, not a position,
    /// so it has no anchor (R99), and not a choice or record.
    fn count(&mut self, i: &Expr) {
        self.value(i);
        let t = self.ty_of(i, true);
        if matches!(t.kind, Kind::Record(_) | Kind::Choice(_)) {
            let desc = self.describe(&t);
            self.err_help(
                "L0810",
                i.span,
                format!("a view's length is a whole number, and this is a {desc}"),
                "the length counts elements: `line__text[first + at__count_i .. first + at__count_i + (WIDTH__COUNT_I - 1__count_i)]`",
            );
        }
    }

    /// An expression that is read where it is written: anything, a whole
    /// array by name, or a view (R84). Used for arguments, for-each arrays,
    /// the right side of `:=`, and `==` / `!=`.
    fn read(&mut self, e: &Expr) {
        match &e.kind {
            ExprKind::View { .. } => self.view(e),
            _ => self.arg(e),
        }
    }

    /// `array[start .. end]` or `array[start .. last]` (R84).
    fn view(&mut self, e: &Expr) {
        let ExprKind::View {
            base,
            start,
            length,
            rest,
        } = &e.kind
        else {
            return;
        };
        match &base.kind {
            // A row of a multi-dimensional array: `grid__count_i[first + 1__count_i][first .. first + 2__count_i]`.
            ExprKind::Index {
                base: array,
                indices,
            } if !self.is_collection_name(&array.norm) => {
                self.name_indices(array, indices);
                match self.lookup(&array.norm).cloned() {
                    None => self.not_declared(array),
                    Some(sym) if sym.dims != usize::MAX && indices.len() >= sym.dims => self.err(
                        "L0609",
                        array.span,
                        format!(
                            "`{}` has {} dimension(s); index fewer to take a view",
                            array.text, sym.dims
                        ),
                    ),
                    Some(_) => {}
                }
            }
            // An array by name is never null, though its elements may be
            // (`starts__count_i_n[first .. first + n - 1__count_i]`): it is viewed as it is read
            // whole, by `for` or as an argument.
            _ if self.nullable_elements(base) => self.read(base),
            _ => {
                self.read(base);
                self.need_value(base);
            }
        }
        let b = self.ty_of(base, true);
        let not_array = matches!(b.kind, Kind::Collection(..) | Kind::Null) || b.dims == Some(0);
        if not_array {
            let desc = self.describe(&b);
            self.err_help(
                "L0823",
                base.span,
                format!(
                    "a view is a window into an array, and {} is a {desc}",
                    self.show(base)
                ),
                "view an array or text: `line__text[first + at__count_i .. first + at__count_i + (WIDTH__COUNT_I - 1__count_i)]`",
            );
        }
        // A view's start is a position (R99); its length is a count.
        if let Some(Some(c)) = self.expr_choices(base).first() {
            // A dimension indexed by a choice has no positions to view.
            let (text, _) = self.choice_words(c);
            self.err_help(
                "L0828",
                start.span,
                format!(
                    "`{}` is indexed by the choice `{text}`, so it has no positions to view",
                    crate::units::show(base)
                ),
                "read its elements one by one by member, or visit them all with `for` (R102)",
            );
            self.value(start);
        } else {
            self.position(base, start, Some(length.as_deref()));
        }
        if let Some(l) = length {
            self.count(l);
        }
        self.view_rest(e, base, length.is_none() && rest.is_empty(), start, rest);
    }

    /// The brackets of a view after its first range (R84), one per
    /// following dimension of what is viewed: an index drops the dimension
    /// (`grid[all][first + 2__count_i]`, a column), a range keeps it
    /// (`grid[first + 2__count_i .. first + 4__count_i][first + 4__count_i .. first + 8__count_i]`, a block). Dimensions not
    /// written are whole, so `all` is not written: a last bracket `[all]`
    /// is refused (LN-2600; a named index's `[x: all]` is `dims`' to
    /// refuse).
    fn view_rest(&mut self, e: &Expr, base: &Expr, alone: bool, start: &Expr, rest: &[ViewPart]) {
        let b = self.ty_of(base, true);
        if let Some(dims) = b.dims {
            if dims > 0 && rest.len() >= dims {
                self.err_help(
                    "L0609",
                    rest[dims - 1].start.span,
                    format!(
                        "{} has {dims} dimension(s), and this view has {} bracket(s) for them",
                        self.show(base),
                        rest.len() + 1
                    ),
                    "write one bracket per dimension, from the first: an index drops a dimension, `[start .. end]` keeps it, and dimensions left out are whole",
                );
                return;
            }
        }
        let choices = self.expr_choices(base);
        for (k, part) in rest.iter().enumerate() {
            let choice = choices.get(k + 1).cloned().flatten();
            match (&part.length, choice) {
                (None, choice) => self.index_at(base, &part.start, choice),
                (Some(_), Some(c)) => {
                    let (text, _) = self.choice_words(&c);
                    self.err_help(
                        "L0828",
                        part.start.span,
                        format!(
                            "this dimension of `{}` is indexed by the choice `{text}`, so it has no positions to view",
                            crate::units::show(base)
                        ),
                        "index it by member, or leave it out to keep it whole (R102)",
                    );
                    self.value(&part.start);
                }
                (Some(l), None) => {
                    self.position(base, &part.start, Some(l.as_ref()));
                    if let Some(l) = l {
                        self.count(l);
                    }
                }
            }
        }
        // `[all]` last covers the whole of its dimension, which is what
        // leaving it out says (LN-2600).
        let (last_start, whole_last) = match rest.last() {
            Some(p) => (&p.start, matches!(p.length, Some(None))),
            None => (start, alone),
        };
        if whole_last && matches!(last_start.kind, ExprKind::First) {
            let mut shorter = crate::units::show(e);
            if let Some(k) = shorter.rfind('[') {
                shorter.truncate(k);
            }
            self.err_help(
                "L0823",
                last_start.span,
                "`all` is not written in an index: a dimension an index doesn't write is whole",
                format!("drop `[all]`: `{shorter}`"),
            );
        }
    }

    /// Each index of `name[i][j]...`: an anchored position (R99), or a
    /// value of the choice that indexes that dimension (R102).
    fn name_indices(&mut self, name: &Name, indices: &[Expr]) {
        let choices = self
            .lookup(&name.norm)
            .map_or(Vec::new(), |s| s.choice_dims.clone());
        let unanchored = self.named_unanchored(name, indices, &choices);
        for (k, i) in indices.iter().enumerate() {
            if unanchored.contains(&k) {
                self.value(i);
                continue;
            }
            let of = Expr {
                id: crate::ast::NodeId::NONE,
                span: name.span,
                kind: match k {
                    0 => ExprKind::Name(name.clone()),
                    _ => ExprKind::Index {
                        base: name.clone(),
                        indices: indices[..k].to_vec(),
                    },
                },
            };
            self.index_at(&of, i, choices.get(k).cloned().flatten());
        }
    }

    /// A named index with positions not written from an anchor,
    /// `grid[y: i][x: j]`: one L0827 for the bracket as written, whose help
    /// anchors each (LN-1647). Gives the indices it covers.
    fn named_unanchored(
        &mut self,
        name: &Name,
        indices: &[Expr],
        choices: &[Option<String>],
    ) -> Vec<usize> {
        let Some(names) = indices.first().and_then(crate::dims::names_of) else {
            return Vec::new();
        };
        if indices.len() < 2 || indices.len() > names.len() {
            return Vec::new();
        }
        let positional = |k: usize| choices.get(k).cloned().flatten().is_none();
        let bad: Vec<usize> = (0..indices.len())
            .filter(|&k| {
                positional(k)
                    && !self.is_anchored(&indices[k])
                    && !matches!(
                        self.ty_of(&indices[k], true).kind,
                        Kind::Choice(_) | Kind::Record(_)
                    )
            })
            .collect();
        if bad.is_empty() {
            return bad;
        }
        let show = crate::units::show;
        let part = |k: usize, fixed: bool| -> String {
            match indices.get(k) {
                Some(i) if fixed && bad.contains(&k) => anchored_text(i),
                Some(i) => show(i),
                None => "all".to_string(),
            }
        };
        let bracket = |fixed: bool| -> String {
            let parts: Vec<String> = names
                .iter()
                .enumerate()
                .map(|(k, n)| format!("{n}: {}", part(k, fixed)))
                .collect();
            format!("{}{}", name.text, crate::dims::one_each(&parts))
        };
        let span = indices[0].span.to(indices[indices.len() - 1].span);
        self.err_help(
            "L0827",
            span,
            format!(
                "`{}`: a position is written from an anchor (R99), so there is no 0-or-1 question",
                bracket(false)
            ),
            format!(
                "write `{}`; the anchors are `first` and `last`, plus or minus a count, one in each dimension",
                bracket(true)
            ),
        );
        bad
    }

    /// Each index of `base[i][j]...`, where `base` is not a plain name (an
    /// array field, a call's result).
    fn element_indices(&mut self, base: &Expr, indices: &[Expr]) {
        let choices = self.expr_choices(base);
        for (k, i) in indices.iter().enumerate() {
            let of = match k {
                0 => base.clone(),
                _ => Expr {
                    id: crate::ast::NodeId::NONE,
                    span: base.span,
                    kind: ExprKind::Element {
                        base: Box::new(base.clone()),
                        indices: indices[..k].to_vec(),
                    },
                },
            };
            self.index_at(&of, i, choices.get(k).cloned().flatten());
        }
    }

    /// Text or a single character, as the argument of a text method.
    fn is_text_or_character(&self, e: &Expr) -> bool {
        if matches!(
            e.kind,
            ExprKind::Int(_)
                | ExprKind::Bits(_)
                | ExprKind::Bool(_)
                | ExprKind::Decimal(_)
                | ExprKind::Float { .. }
        ) {
            return false;
        }
        let t = self.ty_of(e, true);
        if t.kind == Kind::Unknown || t.dims.is_none() {
            return true;
        }
        // A character, or one element of text (`line__text[first + 3__count_i]`).
        let character = t.dims == Some(0)
            && matches!(t.kind, Kind::Scalar(_))
            && t.unit
                .as_deref()
                .is_none_or(|u| u == "character" || u == "text");
        character || self.is_text(&t)
    }

    /// A language-provided method (R85 call style): a collection's `add`,
    /// `first`, `last`, `without_first`, `without_last`, `index_of`, and
    /// `contains` (R92), or a text helper. None changes its receiver.
    fn lang_method(
        &mut self,
        receiver: &Expr,
        m: Method,
        method: &Name,
        args: &[Expr],
        span: Span,
    ) {
        let shown = expr_text(receiver);
        self.read(receiver);
        self.need_value(receiver);
        let rty = self.ty_of(receiver, true);
        let coll = self.coll_of(&rty);
        let unknown = rty.kind == Kind::Unknown;
        let mut ok = !unknown;
        // The method belongs to this kind of value.
        if m == Method::Dropped || matches!(rty.kind, Kind::Connection(_)) {
            // LN-504: only a channel counts what it dropped; a connection
            // has no other method.
            let channel = matches!(&rty.kind, Kind::Connection(u)
                if names::connection(u).is_some_and(|(k, _)| k == names::ConnKind::Channel));
            if !(m == Method::Dropped && channel) && !unknown {
                let desc = self.describe(&rty);
                let help = if m == Method::Dropped {
                    "a full channel drops its oldest item and counts it (LN-504): call it on a channel, `faults__fault_event_channel.dropped()`"
                } else {
                    "a connection is used by `latest`, `publish`, `send`, and `received`, and a channel's count by `.dropped()` (LN-502)"
                };
                self.err_help(
                    "L0855",
                    method.span,
                    format!("`{}` is not a method of a {desc}", m.name()),
                    help,
                );
                ok = false;
            }
        } else if m.is_text() {
            // A single character is a text of one here too (R21).
            let character = matches!(rty.kind, Kind::Scalar(_))
                && rty.dims.is_none_or(|d| d == 0)
                && rty.unit.as_deref() == Some("character");
            // LN-1836: a compiled pattern searches bytes too.
            let bytes = m.compiled().is_some()
                && rty.dims == Some(1)
                && rty.unit.as_deref() == Some("byte");
            if !self.is_text(&rty) && !unknown && !character && !bytes {
                let desc = self.describe(&rty);
                self.err_help(
                    "L0824",
                    method.span,
                    format!("`{}` works on text, and `{shown}` is a {desc}", m.name()),
                    "call it on text, a named text type, or a view: `line__text[first + 6__count_i .. last].find(\" \")`",
                );
                ok = false;
            }
        } else {
            match &coll {
                Some((kind, ..)) => {
                    let problem = match (m, kind) {
                        (Method::Add, CollKind::Map) if self.map_add != Some(span) => Some((
                            format!("a map's `add` is a statement of its own, `{shown} := {shown}.add(key, value);`"),
                            "it adds the key with its value to the map it is called on, or gives a present key that value (LN-1524)",
                        )),
                        (Method::IndexOf, CollKind::Queue | CollKind::Map) => Some((
                            format!("`index_of` is for sets, and `{shown}` is a {}", kind.word()),
                            "a set is sorted, so an item's position means something",
                        )),
                        (Method::Contains, CollKind::Queue) => Some((
                            format!("`contains` is for sets and maps, and `{shown}` is a queue"),
                            "a queue is searched by visiting its items with `for`",
                        )),
                        _ => None,
                    };
                    if let Some((msg, help)) = problem {
                        self.err_help("L0822", method.span, msg, help);
                        ok = false;
                    }
                }
                None if !unknown => {
                    let desc = self.describe(&rty);
                    self.err_help(
                        "L0822",
                        method.span,
                        format!(
                            "`{}` belongs to a queue, set, or map, and `{shown}` is a {desc}",
                            m.name()
                        ),
                        "collections are named by their kind: `todo__point_queue`, `seen__point_set`",
                    );
                    ok = false;
                }
                None => {}
            }
        }
        // A map's `add` takes the key and its value (LN-1524).
        let map_add = m == Method::Add && matches!(&coll, Some((CollKind::Map, ..)));
        let arity = if map_add { 2 } else { m.arity() };
        if args.len() != arity {
            self.err(
                "L0618",
                span,
                format!(
                    "`{}` takes {} argument(s) but {} were given",
                    m.name(),
                    arity,
                    args.len()
                ),
            );
            ok = false;
        }
        if let (true, true, [_, v], Some((_, _, Some(value)))) = (ok, map_add, args, &coll) {
            let value = value.clone();
            self.check_store(&value, v, &format!("a value of `{shown}`"), true);
        }
        for a in args {
            self.read(a);
            self.need_value(a);
        }
        if let (true, Some(a)) = (ok, args.first()) {
            match (m, &coll) {
                (Method::Add | Method::IndexOf | Method::Contains, Some((kind, item, _))) => {
                    let what = if *kind == CollKind::Map {
                        format!("a key of `{shown}`")
                    } else {
                        format!("an item of `{shown}`")
                    };
                    let item = item.clone();
                    self.check_store(&item, a, &what, true);
                }
                (Method::StartsWith | Method::Find | Method::FindLast, _)
                    if !self.is_text_or_character(a) =>
                {
                    let desc = self.describe(&self.ty_of(a, true));
                    self.err_help(
                        "L0824",
                        a.span,
                        format!("`{}` looks for text or a character, not a {desc}", m.name()),
                        "trailing spaces of text are padding, so they never match; a character such as `\" \"` matches itself",
                    );
                }
                _ => {}
            }
        }
        // LN-476: a pattern is checked when compiling; LN-1836: a compiled
        // one is a `compiled_pattern`.
        if let (true, Some(a), Some(_)) = (ok, args.first(), m.compiled()) {
            let t = self.ty_of(a, true);
            if t.kind != Kind::Unknown
                && (t.unit.as_deref() != Some(crate::regex::library::COMPILED)
                    || t.nullable
                    || t.dims.is_some_and(|d| d > 0))
            {
                let desc = self.describe(&t);
                self.diags
                    .push(crate::regex::check::not_compiled(m, a.span, &desc));
            }
        }
        if let (true, Some(a)) = (ok, args.first()) {
            let budget = args
                .get(1)
                .map(|b| (b.span, self.fold(b).and_then(|v| v.to_i128())));
            self.diags
                .extend(crate::regex::check::check_call(m, a, budget));
        }
    }

    /// `receiver.method(args)` (R85): `method(receiver, args)`, where the
    /// method's first parameter must take the receiver.
    fn method_call(
        &mut self,
        receiver: &Expr,
        method: &Name,
        args: &[Expr],
        span: Span,
        as_statement: bool,
    ) {
        if let Some(m) = Method::find(&method.norm) {
            self.lang_method(receiver, m, method, args, span);
            return;
        }
        if Rounding::from_method(&method.norm).is_some() {
            // How a conversion rounds (R25); the unit checker decides
            // whether there is a conversion to round. (After a division the
            // parser made it the division's, R104.)
            if Rounding::renamed(&method.norm).is_some() {
                self.diags.push(crate::diag::renamed_rounding(method));
            }
            self.read(receiver);
            self.need_value(receiver);
            for a in args {
                self.read(a);
            }
            if !args.is_empty() {
                self.err_help(
                    "L0808",
                    method.span,
                    format!("`{}` takes no arguments", method.text),
                    format!(
                        "write the rounding after the value that converts: `{}.{}()`",
                        expr_text(receiver),
                        method.text
                    ),
                );
            }
            return;
        }
        if self.lookup(&method.norm).is_none() {
            if let Some(msg) = builtins::replaced_method(&method.norm, &expr_text(receiver)) {
                self.read(receiver);
                for a in args {
                    self.read(a);
                }
                self.err("L0822", method.span, msg);
                return;
            }
        }
        if builtins::find(&method.norm).is_some() {
            self.arg(receiver);
            for a in args {
                self.arg(a);
            }
            self.err_help(
                "L0808",
                method.span,
                format!("built-in `{}` is not a method", method.text),
                format!(
                    "call it directly: `{}({}, ...)`",
                    method.text,
                    expr_text(receiver)
                ),
            );
            return;
        }
        if let Some(sym) = self.lookup(&method.norm).cloned() {
            if sym.kind == SymKind::Function {
                match sym.params.first() {
                    None => {
                        self.err_help(
                            "L0808",
                            method.span,
                            format!(
                                "`{}` takes no parameters, so it can't be called on `{}`",
                                method.text,
                                expr_text(receiver)
                            ),
                            "`x.f(args)` passes `x` as `f`'s first parameter",
                        );
                    }
                    Some((pname, first)) => {
                        let got = self.ty_of(receiver, false);
                        let kinds_differ = match (&first.kind, &got.kind) {
                            (Kind::Unknown, _) | (_, Kind::Unknown) => false,
                            (Kind::Scalar(_), Kind::Scalar(_)) => {
                                first.unit.is_some() && got.unit.is_some() && first.unit != got.unit
                            }
                            (a, b) => a != b,
                        };
                        let dims_differ =
                            matches!((first.dims, got.dims), (Some(a), Some(b)) if a != b);
                        if kinds_differ || dims_differ {
                            let (w, g) = (self.describe(first), self.describe(&got));
                            self.err_help(
                                "L0808",
                                receiver.span,
                                format!(
                                    "`{}`'s first parameter `{pname}` takes a {w}, but `{}` is a {g}",
                                    method.text,
                                    expr_text(receiver)
                                ),
                                "`x.f(args)` means `f(x, args)`: call a function whose first parameter has `x`'s type",
                            );
                        }
                    }
                }
            }
        }
        let mut all = Vec::with_capacity(args.len() + 1);
        all.push(receiver.clone());
        all.extend(args.iter().cloned());
        self.call(method, &all, span, as_statement, true);
    }

    /// `method`: the first argument is a method receiver whose type was
    /// already compared with the parameter.
    fn call(&mut self, callee: &Name, args: &[Expr], span: Span, as_statement: bool, method: bool) {
        if let Some((o, k)) = self.outcome_member(&callee.norm) {
            self.construct(callee, &o, k, args, span, as_statement);
            return;
        }
        let Some(sym) = self.lookup(&callee.norm).cloned() else {
            for a in args {
                self.arg(a);
            }
            if callee.norm == "set_exit_status" {
                // R37, LN-197: the provisional built-in was replaced.
                self.err_help(
                    "L0632",
                    callee.span,
                    "`set_exit_status` was removed: the main procedure's result is the exit status",
                    "give the status as the main procedure's result, a choice the program declares with its exit codes: `procedure head__head_status(void) { ... return FAILED__HEAD_STATUS; } end head__head_status;` (R122), and have helpers return theirs to it: `procedure copied__head_status(...)`",
                );
                return;
            }
            if callee.norm == "print" {
                // R120: one way to write to standard output.
                self.err_help(
                    "L0862",
                    callee.span,
                    "there is no `print`: output goes through `write_output`, which writes exactly what it is given",
                    "write the value in a hole, with the line break: `write_output(\"{x}\\n\");`",
                );
                return;
            }
            self.unresolved_calls.insert(self.current.clone());
            self.not_declared(callee);
            return;
        };
        if sym.kind != SymKind::Function {
            self.err(
                "L0608",
                callee.span,
                format!("`{}` is not a function", callee.text),
            );
            return;
        }
        self.calls
            .entry(self.current.clone())
            .or_default()
            .push((callee.norm.clone(), callee.span));
        if sym.arity != args.len() {
            self.err(
                "L0618",
                span,
                format!(
                    "`{}` takes {} argument(s) but {} were given",
                    callee.text,
                    sym.arity,
                    args.len()
                ),
            );
        }
        let builtin = builtins::find(&callee.norm);
        for (i, a) in args.iter().enumerate() {
            // Text with holes is written exactly, as it is formatted, so it
            // needs no length of its own there (LN-253).
            if matches!(a.kind, ExprKind::Holes { .. })
                && matches!(callee.norm.as_str(), "write_output" | "write_error")
            {
                self.holes(a, true);
                continue;
            }
            // Arguments are read where they are written, so views go here.
            self.read(a);
            // LN-1265: `watch` takes a connection, `raise` and `overrun` a
            // member of `task_part` (`tasks.rs` checks which).
            if builtin.is_some_and(|b| matches!(b.name, "watch" | "raise" | "overrun")) {
                continue;
            }
            // LN-502: a connection first (`tasks.rs` checks which kind),
            // then for `publish` and `send` a value stored in what it
            // carries.
            if builtin.is_some_and(|b| builtins::CONNECTION_BUILTINS.contains(&b.name)) {
                if i == 1 {
                    let carried = match self.ty_of(&args[0], true).kind {
                        Kind::Connection(unit) => names::connection(&unit)
                            .map(|(_, inner)| (self.unit_ty(inner), inner.to_string())),
                        _ => None,
                    };
                    if let Some((item, inner)) = carried {
                        self.need_value(a);
                        self.check_store(&item, a, &format!("a `__{inner}` item"), true);
                    }
                }
                continue;
            }
            if let Some(b) = builtin {
                self.need_value(a);
                let t = self.ty_of(a, true);
                if self.holds_outcome(&t.kind) {
                    let desc = self.describe(&t);
                    self.err_help(
                        "L0832",
                        a.span,
                        format!("built-in `{}` doesn't take a {desc}", b.name),
                        "an outcome is read only with `on`: write what each member means in its branch",
                    );
                    continue;
                }
                let special = matches!(
                    t.kind,
                    Kind::Record(_) | Kind::Choice(_) | Kind::Collection(..)
                );
                // `minimum` and `maximum` of two members of one ordered
                // choice (LN-300).
                let ordering = matches!(b.name, "minimum" | "maximum");
                if let (Kind::Choice(c), true) = (&t.kind, ordering) {
                    let single = !t.dims.is_some_and(|d| d > 0);
                    if single && self.ordered_choice(c) {
                        let other = args
                            .get(1 - i.min(1))
                            .map_or_else(Ty::unknown, |o| self.ty_of(o, true));
                        let same = match &other.kind {
                            Kind::Choice(d) => d == c,
                            k => *k == Kind::Unknown,
                        };
                        if !same && i == 0 {
                            let (l, r) = (self.describe(&t), self.describe(&other));
                            self.err_help(
                                "L0810",
                                span,
                                format!("`{}` can't compare a {l} with a {r}", b.name),
                                "`minimum` and `maximum` take two members of the same ordered choice",
                            );
                        }
                        continue;
                    }
                    // Reported once, at the first member.
                    let first_choice = i > 0
                        && args
                            .first()
                            .is_some_and(|f| matches!(self.ty_of(f, true).kind, Kind::Choice(_)));
                    if single && first_choice {
                        continue;
                    }
                    if single {
                        let desc = self.describe(&t);
                        let help = self.order_help(c);
                        self.err_help(
                            "L0810",
                            a.span,
                            format!("built-in `{}` doesn't take a {desc}", b.name),
                            help,
                        );
                        continue;
                    }
                }
                if special {
                    let desc = self.describe(&t);
                    self.err_help(
                        "L0810",
                        a.span,
                        format!("built-in `{}` doesn't take a {desc}", b.name),
                        "built-ins work on numbers, characters, text, and bit patterns",
                    );
                    continue;
                }
                // LN-984: an array is written only as bytes or text; one
                // of numbers, flags, or wider bit patterns has no bytes, so
                // every engine would stop at it (L1010).
                let no_bytes = matches!(
                    t.kind,
                    Kind::Scalar(Type::Whole | Type::Float | Type::Flag | Type::Bits(16 | 32 | 64))
                );
                // LN-960: a float written whole has no plain form either.
                if matches!(b.name, "write_output" | "write_error")
                    && !t.dims.is_some_and(|d| d > 0)
                    && matches!(t.kind, Kind::Scalar(Type::Float))
                {
                    self.err_help(
                        "L0860",
                        a.span,
                        format!("{} can't be written whole: {FLOAT_WHY}", self.show(a)),
                        float_help(a),
                    );
                    continue;
                }
                // LN-292: a whole number is written in a hole, so every
                // number is written one way; a computed one is named
                // first, since a hole holds only a name.
                if matches!(b.name, "write_output" | "write_error")
                    && !t.dims.is_some_and(|d| d > 0)
                    && matches!(t.kind, Kind::Scalar(Type::Whole))
                    && !t.unit.as_deref().is_some_and(|u| u.ends_with("_q"))
                {
                    self.err_help(
                        "L0250",
                        a.span,
                        format!("`{}` doesn't write a number itself", b.name),
                        number_hole_help(b.name, a, t.unit.as_deref()),
                    );
                    continue;
                }
                if matches!(b.name, "write_output" | "write_error")
                    && t.dims.is_some_and(|d| d > 0)
                    && no_bytes
                {
                    let desc = self.describe(&t);
                    let article = if desc.starts_with('a') { "an" } else { "a" };
                    self.err_help(
                        "L0834",
                        a.span,
                        format!(
                            "`{}` takes bytes (`byte` or `bits8`), text, a character, or a number, not {article} {desc}",
                            b.name
                        ),
                        "write the items one at a time: `start loop_each for x in xs { write_output(x); ... }`",
                    );
                }
                continue;
            }
            if let Some((pname, pty)) = sym.params.get(i) {
                let pty = pty.clone();
                self.check_store(&pty, a, pname, !(method && i == 0));
            }
            let (Some(want), Some(got)) = (
                sym.params.get(i).and_then(|p| p.1.dims),
                self.ty_of(a, true).dims,
            ) else {
                continue;
            };
            // A single character passed as a named text type is a text of
            // one, padded on the way in (R95); passed as a `name__text[]`
            // or `name__character[]` parameter, it is a text of one too
            // (R21), as when it is stored in text.
            let text_param = sym.params.get(i).is_some_and(|p| {
                p.1.unit.as_deref().is_some_and(|u| {
                    self.texts.contains_key(u) || (want == 1 && (u == "text" || u == "character"))
                })
            });
            if want != got && !(text_param && want == got + 1 && self.is_text_or_character(a)) {
                let what = |n: usize| match n {
                    0 => "a single value".to_string(),
                    1 => "an array".to_string(),
                    n => format!("a {n}-dimensional array"),
                };
                self.diags.push(
                    Diagnostic::error(
                        "L0411",
                        a.span,
                        format!(
                            "argument {} of `{}` is {}, but the parameter expects {}",
                            i + 1,
                            callee.text,
                            what(got),
                            what(want)
                        ),
                    )
                    .with_help("array parameters are declared `name[]` (any length; one `[]` per dimension); require a size with `-- requires name.capacity() == 32;`"),
                );
            }
        }
        let effect = builtins::EFFECT_FUNCTIONS.contains(&callee.norm.as_str());
        // LN-015, LN-201: a read of the outside world is for procedures
        // only, as an effect is.
        let reads = builtins::READ_FUNCTIONS.contains(&callee.norm.as_str());
        if reads && self.in_proof {
            self.diags.push(
                Diagnostic::error(
                    "L0908",
                    span,
                    format!(
                        "a proof line cannot call `{}`: it reads the world outside the program",
                        callee.text
                    ),
                )
                .with_help("a proof line depends only on the program's values, as a function does (R37): pass what was read as a parameter"),
            );
        } else if reads && self.in_function {
            self.diags.push(
                Diagnostic::error(
                    "L0622",
                    span,
                    format!(
                        "a function cannot call `{}`: it reads the world outside the program",
                        callee.text
                    ),
                )
                .with_help("make it a procedure, or read in the procedure that calls it and pass what was read as a parameter: a function's result depends on its parameters alone"),
            );
        }
        if (sym.is_procedure || effect) && self.in_proof {
            self.diags.push(
                Diagnostic::error(
                    "L0908",
                    span,
                    format!("a proof line cannot call `{}`: it has effects", callee.text),
                )
                .with_help("a proof line is free of side effects, as a function is (R37): it may call functions, never procedures"),
            );
        } else if sym.is_procedure && self.in_function && !effect {
            self.diags.push(
                Diagnostic::error(
                    "L0622",
                    span,
                    format!("a function cannot call procedure `{}`", callee.text),
                )
                .with_help("functions are free of side effects; only procedures call procedures"),
            );
        }
        if effect && self.in_function && !self.in_proof {
            self.diags.push(
                Diagnostic::error(
                    "L0622",
                    span,
                    format!(
                        "a function cannot call `{}`: it changes the world outside the program",
                        callee.text
                    ),
                )
                .with_help("functions are free of side effects; open and read files in a procedure and pass what was read to the function"),
            );
        }
        if as_statement && sym.gives {
            self.diags.push(
                Diagnostic::error(
                    "L0612",
                    span,
                    format!("the result of `{}` is discarded", callee.text),
                )
                .with_help(format!(
                    "assign the result to a variable, or discard it on purpose: `null := {}(...);`",
                    callee.text
                )),
            );
        }
        if !as_statement && sym.is_procedure && !sym.gives {
            self.err(
                "L0611",
                span,
                format!("procedure `{}` has no value", callee.text),
            );
        }
        // R37: a procedure's result is the whole value of a declaration, an
        // assignment, or a `return`, so each statement has at most one
        // effect, in plain order.
        if !as_statement && sym.is_procedure && sym.gives && self.whole_call != Some(span) {
            self.err_help(
                "L0630",
                span,
                format!(
                    "procedure `{}` has effects, so its result is read only as the whole value of a declaration, an assignment, or a `return`",
                    callee.text
                ),
                format!(
                    "store it first, then use the value: `variable x__{} := {}(...);`",
                    names::unit(&callee.norm).unwrap_or("unit"),
                    callee.text
                ),
            );
        }
        if self.whole_call == Some(span) {
            self.whole_call = None;
        }
    }

    /// `WIRE__PARSED_LINE(next__instruction)`: an outcome member with its
    /// payload (R38). A member without one is written without `( )`.
    fn construct(
        &mut self,
        callee: &Name,
        outcome: &str,
        k: usize,
        args: &[Expr],
        span: Span,
        as_statement: bool,
    ) {
        for a in args {
            self.read(a);
        }
        let Some(t) = self.outcomes.get(outcome).cloned() else {
            return;
        };
        let given = t.payloads.get(k).cloned().unwrap_or_default();
        if given.is_empty() {
            self.err_help(
                "L0830",
                span,
                format!("`{}` gives nothing, so it takes no `( )`", callee.text),
                format!("write `{}` alone", callee.text),
            );
        } else if given.len() != args.len() {
            let names: Vec<String> = given.iter().map(|p| format!("`{}`", p.name.text)).collect();
            let values = vec!["value"; given.len()].join(", ");
            self.err_help(
                "L0830",
                span,
                if given.len() == 1 {
                    format!(
                        "`{}` gives {}, so it takes exactly that one value",
                        callee.text, names[0]
                    )
                } else {
                    format!(
                        "`{}` gives {}, so it takes those {} values, in order",
                        callee.text,
                        names.join(", "),
                        given.len()
                    )
                },
                format!("write `{}({values})`", callee.text),
            );
        } else {
            for (p, a) in given.iter().zip(args) {
                let want = Ty {
                    kind: p.kind.clone(),
                    nullable: p.nullable,
                    dims: Some(p.dims),
                    unit: p.unit.clone(),
                };
                self.check_store(&want, a, &p.name.text, true);
            }
        }
        if as_statement {
            self.err_help(
                "L0832",
                span,
                format!("the outcome `{}` is built and then discarded", callee.text),
                "store it, return it, or pass it on",
            );
        }
    }

    /// A by-value argument: any expression, a whole array by name, or a
    /// whole row of one (`grid__character[1__count_i]`).
    fn arg(&mut self, a: &Expr) {
        if let ExprKind::Name(n) = &a.kind {
            if let Some(sym) = self.lookup(&n.norm) {
                if sym.dims > 0 && sym.kind != SymKind::Function {
                    return;
                }
            }
        }
        if self.is_row(a) {
            if let ExprKind::Index { base, indices } = &a.kind {
                self.name_indices(base, indices);
            }
            return;
        }
        self.expr(a);
    }

    /// A row of a multi-dimensional array: fewer indices than dimensions
    /// (`grid__character[1__count_i]` of a `[3][4]` grid). An element of an array
    /// of a named text type is a single text, not a row.
    fn is_row(&self, e: &Expr) -> bool {
        let ExprKind::Index { base, indices } = &e.kind else {
            return false;
        };
        let Some(sym) = self.lookup(&base.norm) else {
            return false;
        };
        let text = usize::from(self.text_size(&base.norm).is_some());
        sym.kind != SymKind::Function
            && !matches!(sym.ty, Kind::Collection(..))
            && sym.dims != usize::MAX
            && !indices.is_empty()
            && indices.len() + text < sym.dims
    }

    fn expr(&mut self, e: &Expr) {
        match &e.kind {
            ExprKind::Named { .. } => unreachable!("dims::resolve lowers every named index first"),
            ExprKind::Stop { .. } => {}
            ExprKind::Convert { value, .. } | ExprKind::RangeCheck { value, .. } => {
                self.expr(value)
            }
            // Its array is passed whole, as an argument is, or viewed (LN-596).
            ExprKind::Transposed { base, .. } => self.read(base),
            ExprKind::Int(_)
            | ExprKind::Bits(_)
            | ExprKind::Bool(_)
            | ExprKind::Decimal(_)
            | ExprKind::Float { .. }
            | ExprKind::Str(_)
            | ExprKind::Null => {}
            ExprKind::Holes { .. } => self.holes(e, false),
            ExprKind::Name(n)
                if self.outcome_member(&n.norm).is_some_and(|(o, k)| {
                    self.outcomes
                        .get(&o)
                        .is_some_and(|t| t.payloads.get(k).is_some_and(|p| !p.is_empty()))
                }) =>
            {
                let (o, k) = self.outcome_member(&n.norm).expect("checked");
                let given = &self.outcomes[&o].payloads[k];
                let names: Vec<String> =
                    given.iter().map(|p| format!("`{}`", p.name.text)).collect();
                let values = vec!["value"; given.len()].join(", ");
                self.err_help(
                    "L0830",
                    n.span,
                    format!(
                        "`{}` gives {}, so it needs {}",
                        n.text,
                        names.join(", "),
                        if given.len() == 1 {
                            "that value"
                        } else {
                            "those values"
                        }
                    ),
                    format!("write `{}({values})`", n.text),
                );
            }
            ExprKind::Name(n) => match self.lookup(&n.norm).cloned() {
                None => self.not_declared(n),
                // A value named like a function was already reported (L0410).
                Some(sym) if sym.kind == SymKind::Function && self.clashed.contains(&n.norm) => {}
                Some(sym) if sym.kind == SymKind::Function => self.err(
                    "L0608",
                    n.span,
                    format!("`{}` is a function; call it with `( )`", n.text),
                ),
                // A named text type is one value, though it is stored as
                // its characters (R95).
                Some(sym)
                    if sym.dims > 0
                        && sym.dims != usize::MAX
                        && !(sym.dims == 1 && self.text_size(&n.norm).is_some()) =>
                {
                    if names::is_text_unit(&n.norm) {
                        // Text in arithmetic: joined, most likely
                        // (LN-1486).
                        let t = n.text.to_ascii_lowercase();
                        self.err_help(
                            "L0609",
                            n.span,
                            format!("`{}` is text, which is no single value here", n.text),
                            format!("text is built with holes, not operators: `{t} := \"{{{t}}}x\";` adds to its end (LN-234); one character of it is `{}[first + i__count_i]`", n.text),
                        )
                    } else {
                        self.err_help(
                            "L0609",
                            n.span,
                            format!("`{}` is an array, and this needs a single value", n.text),
                            format!("index it, `{}[first + i__count_i]`, or pass it whole to a `name[]` parameter or a reduction such as `.sum()`", n.text),
                        )
                    }
                }
                Some(_) => {}
            },
            ExprKind::Index { base, indices } if self.is_collection_name(&base.norm) => {
                self.collection_index(base, indices, e.span);
            }
            ExprKind::View { .. } => {
                self.view(e);
                self.err_help(
                    "L0823",
                    e.span,
                    "a view is read where it is written, so it can't be used here",
                    "pass it to a `name[]` parameter or a text method, loop over it with `for`, compare it with `==`, name it with a constant in a block (`constant WORD__TEXT := line__text[first .. first + WIDTH__COUNT_I - 1__count_i];`), or copy it into an array: `variable word__text[8__count_i] := line__text[first .. first + WIDTH__COUNT_I - 1__count_i];`",
                );
            }
            ExprKind::Index { base, indices } => {
                self.name_indices(base, indices);
                match self.lookup(&base.norm).cloned() {
                    None => self.not_declared(base),
                    Some(sym) => self.check_index_count(base, &sym, indices.len()),
                }
            }
            ExprKind::Field { base, field } => {
                // An array of records is reported below, not as "index it".
                self.arg(base);
                let b = self.ty_of(base, true);
                if b.kind == Kind::Null {
                    self.err("L0813", base.span, "`null` has no fields");
                    return;
                }
                if b.nullable {
                    let help = self.nullable_help(base);
                    self.err_help(
                        "L0815",
                        base.span,
                        format!(
                            "{} may be null, so its field `{}` can't be used before a check",
                            self.show(base),
                            field.text
                        ),
                        help,
                    );
                    return;
                }
                match &b.kind {
                    Kind::Outcome(o) => {
                        let Some(t) = self.outcomes.get(o).cloned() else {
                            return;
                        };
                        let Some(k) = t
                            .payloads
                            .iter()
                            .position(|p| p.iter().any(|f| f.name.norm == field.norm))
                        else {
                            let given: Vec<String> = t
                                .payloads
                                .iter()
                                .flatten()
                                .map(|f| format!("`{}`", f.name.text))
                                .collect();
                            self.err_help(
                                "L0807",
                                field.span,
                                format!("no member of `{}` gives `{}`", t.text, field.text),
                                if given.is_empty() {
                                    format!("no member of `{}` carries a value", t.text)
                                } else {
                                    format!("its payloads are {}", given.join(", "))
                                },
                            );
                            return;
                        };
                        let proven = path_of(e).is_some_and(|p| self.proven.contains(&p));
                        if !proven {
                            self.err_help(
                                "L0831",
                                field.span,
                                format!(
                                    "the payload `{}` is readable only inside the `{}` branch of an `on` over {}",
                                    field.text,
                                    t.members[k].text,
                                    self.show(base)
                                ),
                                format!(
                                    "write `start context_x on {0} {{ {1} {{ ... {0}.{2} ... }} ... }} end context_x;`",
                                    expr_text(base),
                                    t.members[k].text,
                                    field.text
                                ),
                            );
                        }
                    }
                    Kind::Record(r) => {
                        if b.dims.is_some_and(|d| d > 0) {
                            self.err_help(
                                "L0807",
                                field.span,
                                format!(
                                    "{} is an array of records; index it before `.{}`",
                                    self.show(base),
                                    field.text
                                ),
                                format!("e.g. `{}[first].{}`", expr_text(base), field.text),
                            );
                            return;
                        }
                        let Some(rec) = self.records.get(r).cloned() else {
                            return;
                        };
                        if !rec.fields.iter().any(|f| f.name.norm == field.norm) {
                            self.err_help(
                                "L0807",
                                field.span,
                                format!("record `{}` has no field `{}`", rec.text, field.text),
                                format!(
                                    "its fields are {}",
                                    rec.fields
                                        .iter()
                                        .map(|f| format!("`{}`", f.name.text))
                                        .collect::<Vec<_>>()
                                        .join(", ")
                                ),
                            );
                        }
                    }
                    Kind::Unknown => {}
                    _ => {
                        let desc = self.describe(&b);
                        self.err_help(
                            "L0807",
                            field.span,
                            format!(
                                "{} is a {desc}, not a record, so it has no field `{}`",
                                self.show(base),
                                field.text
                            ),
                            "a record value's unit is a record type from a recipe, e.g. `front__wheel_state`",
                        );
                    }
                }
            }
            ExprKind::Element { base, indices } => {
                self.arg(base);
                self.element_indices(base, indices);
                let b = self.ty_of(base, true);
                if let Some(d) = b.dims {
                    if indices.len() > d {
                        self.err(
                            "L0609",
                            e.span,
                            format!(
                                "{} has {d} dimension(s) but {} index(es) were given",
                                self.show(base),
                                indices.len()
                            ),
                        );
                    }
                }
            }
            ExprKind::Call { callee, args } => self.call(callee, args, e.span, false, false),
            ExprKind::MethodCall { .. } if self.array_method(e) => {}
            ExprKind::MethodCall {
                receiver,
                method,
                args,
            } => self.method_call(receiver, method, args, e.span, false),
            ExprKind::RecordLit { ty, fields, close } => self.record_literal(ty, fields, *close),
            ExprKind::Restarts(ctx) => {
                if !self.contexts.contains(&ctx.norm) {
                    self.diags.push(
                        Diagnostic::error(
                            "L0501",
                            ctx.span,
                            format!("`{}` is not an enclosing context", ctx.text),
                        )
                        .with_help("`.restarts()` belongs to a context this expression is inside"),
                    );
                }
            }
            ExprKind::Length { base, used } => {
                if *used {
                    self.used_of(base);
                }
                self.length_of(base);
            }
            // `grid.y.capacity()`, or `last` in a later dimension: the names
            // were checked by `dims.rs`.
            ExprKind::DimLength { base, dim, .. } => match &base.kind {
                ExprKind::Name(n) => match self.lookup(&n.norm).cloned() {
                    None => self.not_declared(n),
                    Some(sym) if sym.dims != usize::MAX && *dim >= sym.dims => self.err(
                        "L0609",
                        n.span,
                        format!("`{}` has {} dimension(s)", n.text, sym.dims),
                    ),
                    Some(_) => {}
                },
                _ => self.read(base),
            },
            ExprKind::Unary { .. } | ExprKind::Binary { .. } if self.array_op_rank(e).is_some() => {
                self.array_operation(e)
            }
            ExprKind::Unary { operand, op } => {
                self.value(operand);
                let t = self.ty_of(operand, true);
                if matches!(t.kind, Kind::Record(_) | Kind::Choice(_) | Kind::Outcome(_)) {
                    let desc = self.describe(&t);
                    let sym = match op {
                        UnOp::Neg => "-",
                        UnOp::Not => "not",
                    };
                    self.err_help(
                        "L0810",
                        e.span,
                        format!("`{sym}` is not defined for a {desc}"),
                        "choices only compare with `==` and `!=`",
                    );
                }
            }
            // A chain is checked from its left end in a loop (LN-758).
            ExprKind::Binary { op, lhs, .. } if matches!(&lhs.kind, ExprKind::Binary { op: o, .. } if o == op) =>
            {
                let (base, nodes) = e.chain();
                // What an `and` (or `or`) knows of its right side grows by
                // the right side of each operator below it.
                let when = match nodes.last().map(|n| &n.kind) {
                    Some(ExprKind::Binary { op: BinOp::And, .. }) => Some(true),
                    Some(ExprKind::Binary { op: BinOp::Or, .. }) => Some(false),
                    _ => None,
                };
                let mut known = when.map_or_else(Vec::new, |w| not_null_when(base, w));
                let mut below: Option<&Expr> = None;
                for n in nodes {
                    if let Some(b) = below {
                        self.need_value(b);
                    }
                    self.binary(n, below.is_some(), Some(&known));
                    if let (Some(w), ExprKind::Binary { rhs, .. }) = (when, &n.kind) {
                        known.extend(not_null_when(rhs, w));
                    }
                    below = Some(n);
                }
            }
            ExprKind::Binary { .. } => self.binary(e, false, None),
            ExprKind::IsNull { value, negated } => {
                self.expr(value);
                let t = self.ty_of(value, false);
                if matches!(t.kind, Kind::Outcome(_)) && !t.nullable {
                    self.err_help(
                        "L0832",
                        e.span,
                        format!(
                            "{} is an outcome, so it is never null",
                            self.show(value)
                        ),
                        format!(
                            "handle each member with `start context_x on {} {{ ... }} end context_x;`",
                            expr_text(value)
                        ),
                    );
                } else if t.kind == Kind::Null || (!t.nullable && t.kind != Kind::Unknown) {
                    let test = if *negated { "is not null" } else { "is null" };
                    self.err_help(
                        "L0816",
                        e.span,
                        format!(
                            "{} is never null, so `{test}` always gives the same answer",
                            self.show(value)
                        ),
                        "only nullable values (a final `_n`: `_i_n`, `flag_n`) can be null",
                    );
                }
            }
            // `first` is position 0 of whatever is indexed; a map's key
            // is checked where the map is indexed.
            ExprKind::First => {}
            ExprKind::Last { length } => self.last_position(length, e.span),
        }
    }

    /// A binary operator. `lhs_checked`: the left side is the node below in
    /// a chain, already checked, and `known` what its left side tells the
    /// right of an `and` or `or` (otherwise worked out here).
    fn binary(&mut self, e: &Expr, lhs_checked: bool, known: Option<&[String]>) {
        let ExprKind::Binary { op, lhs, rhs } = &e.kind else {
            return;
        };
        if *op == BinOp::Div(Rounding::Exact) {
            self.division(e);
        }
        // `x.restarts() <= N` runs N + 1 times: a classic off-by-one.
        let restarts_le = (*op == BinOp::Le && matches!(lhs.kind, ExprKind::Restarts(_)))
            || (*op == BinOp::Ge && matches!(rhs.kind, ExprKind::Restarts(_)));
        if restarts_le {
            self.diags.push(
                Diagnostic::warning("L0905", e.span, "`restarts() <= N` runs N + 1 times")
                    .with_help(
                    "`restarts() < N` runs exactly N times; if N + 1 is intended, write `< N + 1`",
                ),
            );
        }
        let equality = matches!(op, BinOp::Eq | BinOp::Ne);
        let null_side = [lhs, rhs]
            .into_iter()
            .find(|s| matches!(s.kind, ExprKind::Null));
        if let (true, Some(_)) = (equality, null_side) {
            let other = if matches!(lhs.kind, ExprKind::Null) {
                rhs
            } else {
                lhs
            };
            self.expr(other);
            let test = if *op == BinOp::Eq {
                "is null"
            } else {
                "is not null"
            };
            self.err_help(
                "L0814",
                e.span,
                format!("test for null with `{test}`, not `{}`", op.symbol()),
                format!("write `{} {test}`", expr_text(other)),
            );
            return;
        }
        // `==` and `!=` compare whole arrays and views too (R21, R84).
        let operand = |this: &mut Self, side: &Expr, other: &Expr| {
            if equality {
                this.read(side);
                this.compared_value(side, other, *op);
            } else {
                this.value(side);
            }
        };
        if !lhs_checked {
            operand(self, lhs, rhs);
        }
        // Conditions stop early, so the right side of
        // `x is not null and ...` knows `x` is present (and of
        // `x is null or ...`).
        let known = match (known, op) {
            (Some(k), _) => k.to_vec(),
            (None, BinOp::And) => not_null_when(lhs, true),
            (None, BinOp::Or) => not_null_when(lhs, false),
            _ => Vec::new(),
        };
        let marks = self.enter_region(&known);
        operand(self, rhs, lhs);
        self.leave_region(marks);
        let (lt, rt) = (self.ty_of(lhs, true), self.ty_of(rhs, true));
        if [&lt, &rt]
            .iter()
            .any(|t| matches!(t.kind, Kind::Collection(..)))
        {
            self.err_help(
                "L0810",
                e.span,
                format!("`{}` is not defined for collections", op.symbol()),
                "compare their sizes, or look items up one at a time",
            );
            return;
        }
        if self.holds_outcome(&lt.kind) || self.holds_outcome(&rt.kind) {
            let t = if self.holds_outcome(&lt.kind) {
                &lt
            } else {
                &rt
            };
            let desc = self.describe(t);
            self.err_help(
                "L0832",
                e.span,
                format!("`{}` is not defined for a {desc}", op.symbol()),
                "an outcome is never compared: handle each member with `on` (R38)",
            );
            return;
        }
        if equality && (self.flag_valued(lhs) || self.flag_valued(rhs)) {
            self.flag_equality(e, *op, lhs, rhs);
            return;
        }
        let special = |k: &Kind| matches!(k, Kind::Record(_) | Kind::Choice(_));
        if special(&lt.kind) || special(&rt.kind) {
            let ordering = matches!(op, BinOp::Lt | BinOp::Le | BinOp::Gt | BinOp::Ge);
            let single = |t: &Ty| !t.dims.is_some_and(|d| d > 0);
            if !equality {
                match (&lt.kind, &rt.kind) {
                    // Two members of one ordered choice, by their order
                    // (LN-300).
                    (Kind::Choice(a), Kind::Choice(b))
                        if ordering
                            && a == b
                            && single(&lt)
                            && single(&rt)
                            && self.ordered_choice(a) => {}
                    (Kind::Choice(a), Kind::Choice(b)) if ordering && a != b => {
                        let (l, r) = (self.describe(&lt), self.describe(&rt));
                        self.err_help(
                            "L0810",
                            e.span,
                            format!("can't compare a {l} with a {r}"),
                            format!(
                                "`{}` compares two members of the same ordered choice",
                                op.symbol()
                            ),
                        );
                    }
                    _ => {
                        let t = if special(&lt.kind) { &lt } else { &rt };
                        let desc = self.describe(t);
                        let help = match &t.kind {
                            Kind::Choice(c) if ordering && single(t) => self.order_help(c),
                            _ => "choices and records only compare with `==` and `!=`: no arithmetic and no ordering, but for the members of an ordered choice (LN-300)".to_string(),
                        };
                        self.err_help(
                            "L0810",
                            e.span,
                            format!("`{}` is not defined for a {desc}", op.symbol()),
                            help,
                        );
                    }
                }
            } else if lt.kind != Kind::Unknown
                && rt.kind != Kind::Unknown
                // A routine's result has no dimensions known here (LN-407):
                // only two known counts can differ.
                && (lt.kind != rt.kind
                    || lt.dims.zip(rt.dims).is_some_and(|(l, r)| l != r))
            {
                let (l, r) = (self.describe(&lt), self.describe(&rt));
                self.err_help(
                    "L0810",
                    e.span,
                    format!("can't compare a {l} with a {r}"),
                    "`==` and `!=` compare values of the same record or choice",
                );
            }
        }
    }

    /// Whether `e` is a single flag: `true` or `false`, a comparison, a
    /// null test, `and`, `or`, `xor` or `not` of flags, or a name, element,
    /// field or call whose unit is `flag`.
    fn flag_valued(&self, e: &Expr) -> bool {
        match &e.kind {
            ExprKind::Bool(_) | ExprKind::IsNull { .. } => true,
            ExprKind::Binary { op, lhs, .. } => match op {
                BinOp::Eq | BinOp::Ne | BinOp::Lt | BinOp::Le | BinOp::Gt | BinOp::Ge => true,
                BinOp::And | BinOp::Or | BinOp::Xor => self.flag_valued(lhs),
                _ => false,
            },
            ExprKind::Unary {
                op: UnOp::Not,
                operand,
            } => self.flag_valued(operand),
            _ => {
                let t = self.ty_of(e, true);
                t.kind == Kind::Scalar(Type::Flag) && t.dims.unwrap_or(0) == 0
            }
        }
    }

    /// `==` or `!=` with a flag on one side (LN-144): a flag is tested as
    /// it is, `p` or `not p`, never against `true` or `false`, and two
    /// flags differ by `xor`.
    fn flag_equality(&mut self, e: &Expr, op: BinOp, lhs: &Expr, rhs: &Expr) {
        let shown = |x: &Expr| match &x.kind {
            ExprKind::Binary { .. } | ExprKind::Unary { .. } => {
                format!("({})", crate::units::show(x))
            }
            _ => crate::units::show(x),
        };
        let literal = |x: &Expr| match x.kind {
            ExprKind::Bool(b) => Some(b),
            _ => None,
        };
        let (message, help) = match (literal(lhs), literal(rhs)) {
            (Some(a), Some(b)) => (
                format!("`{}` compares two flag literals", crate::units::show(e)),
                format!("write `{}`", (a == b) == (op == BinOp::Eq)),
            ),
            (Some(b), None) | (None, Some(b)) => {
                let other = if literal(lhs).is_some() { rhs } else { lhs };
                let plain = crate::units::show(other);
                let fix = if b == (op == BinOp::Eq) {
                    plain
                } else {
                    format!("not {}", shown(other))
                };
                (
                    format!("a flag is compared with `{b}`: a flag is a condition already"),
                    format!("write `{fix}`"),
                )
            }
            (None, None) => {
                let xor = format!("{} xor {}", shown(lhs), shown(rhs));
                let fix = if op == BinOp::Eq {
                    format!("not ({xor})")
                } else {
                    xor
                };
                (
                    format!("flags are not compared with `{}`", op.symbol()),
                    format!("two flags differ by `xor`: write `{fix}`"),
                )
            }
        };
        self.err_help("L0838", e.span, message, help);
    }

    /// `last` in an index or a view's start (R99): the last position of
    /// what is indexed, an array or text (or a row of one). What is indexed
    /// is checked where it is indexed; here only its kind matters.
    fn last_position(&mut self, length: &Expr, at: Span) {
        let ExprKind::Length { base, .. } = &length.kind else {
            return;
        };
        let indexed = match &base.kind {
            ExprKind::Name(n) | ExprKind::Index { base: n, .. } => self.is_collection_name(&n.norm),
            _ => matches!(self.ty_of(base, true).kind, Kind::Collection(..)),
        };
        if indexed {
            self.err_help(
                "L0826",
                at,
                format!(
                    "`last` is a position in an array, and {} is a collection",
                    self.show(base)
                ),
                "a map is indexed by key; a collection's last item is `last()` (R92)",
            );
        }
    }

    /// Lint (L0907): `x[first + x.capacity() - k]` counts back from the end
    /// by hand; `x[last - k + 1__count_i]` says it directly and can't be off by
    /// one (R99). `of` is what the index belongs to: the array, or a row of
    /// it; `inner` is the count after `first +`, and `index` the index as
    /// written.
    fn lint_length_index(&mut self, of: &Expr, inner: &Expr, index: &Expr) {
        let Some(better) = self.last_form(of, inner) else {
            return;
        };
        let shown = crate::units::show(of);
        let written = crate::units::show(index);
        self.diags.push(
            Diagnostic::warning(
                "L0907",
                index.span,
                format!("`{shown}[{written}]` counts back from the end by hand: write `{shown}[{better}]`"),
            )
            .with_help(
                "`last` is the last position of what is indexed (R99), so the index can't be off by one or name another array",
            ),
        );
    }

    /// `Type { field := value, ... }`: every field exactly once (R87).
    fn record_literal(&mut self, ty: &Name, fields: &[FieldInit], close: Span) {
        // Layout: one field per line, the closing brace on its own line
        // (not in a function the compiler wrote, whose tokens share a line).
        let mut prev_line = ty.span.line;
        let generated = self.generated;
        for f in fields.iter().filter(|_| !generated) {
            if f.name.span.line == prev_line {
                self.err("L0603", f.name.span, "each field goes on its own line");
            }
            prev_line = f.span.end_line;
        }
        if !self.generated && !fields.is_empty() && close.line == prev_line {
            self.err("L0603", close, "the closing `}` goes on its own line");
        }
        let Some(rec) = self.records.get(&ty.norm).cloned() else {
            let help = if let Some(o) = self.outcomes.get(&ty.norm) {
                format!(
                    "`{}` is an outcome: write one of its members, such as `{}`",
                    ty.text,
                    o.members.first().map_or(String::new(), |m| m.text.clone())
                )
            } else if self.choices.contains_key(&ty.norm) {
                format!(
                    "`{}` is a choice: write one of its members, such as `{}`",
                    ty.text,
                    self.choices[&ty.norm]
                        .members
                        .first()
                        .map_or(String::new(), |m| m.text.clone())
                )
            } else {
                "records are declared with `record` in a `.recipe` file in the program's folder"
                    .to_string()
            };
            self.err_help(
                "L0805",
                ty.span,
                format!("there is no record named `{}`", ty.text),
                help,
            );
            for f in fields {
                self.check_init(&f.init, &[], &[], &Ty::unknown(), &f.name.text);
            }
            return;
        };
        let mut seen: Vec<String> = Vec::new();
        for f in fields {
            let Some(decl) = rec.fields.iter().find(|d| d.name.norm == f.name.norm) else {
                self.err_help(
                    "L0806",
                    f.name.span,
                    format!("record `{}` has no field `{}`", rec.text, f.name.text),
                    format!(
                        "its fields are {}",
                        rec.fields
                            .iter()
                            .map(|d| format!("`{}`", d.name.text))
                            .collect::<Vec<_>>()
                            .join(", ")
                    ),
                );
                self.check_init(&f.init, &[], &[], &Ty::unknown(), &f.name.text);
                continue;
            };
            if seen.contains(&f.name.norm) {
                self.err(
                    "L0806",
                    f.name.span,
                    format!("field `{}` is given twice", f.name.text),
                );
            }
            seen.push(f.name.norm.clone());
            let sizes = decl.sizes.clone();
            let choices = decl.choices.clone();
            let want = Ty {
                kind: decl.kind.clone(),
                nullable: decl.nullable,
                dims: Some(0),
                unit: decl.unit.clone(),
            };
            self.check_init(&f.init, &sizes, &choices, &want, &decl.name.text);
        }
        let missing: Vec<String> = rec
            .fields
            .iter()
            .filter(|d| !seen.contains(&d.name.norm))
            .map(|d| format!("`{}`", d.name.text))
            .collect();
        if !missing.is_empty() {
            self.err_help(
                "L0806",
                ty.span,
                format!("`{}` literal is missing {}", rec.text, missing.join(", ")),
                "a record literal names every field (there are no constructors or defaults, R87)",
            );
        }
    }
}

/// R104: a whole-number division with no rounding method must be proved
/// exact, and the proof is one a reader can repeat: the divisor is the
/// constant 1 (or -1), or both sides are constants and the divisor divides
/// the dividend. Anything else is L0717, whose fix rounds toward zero, as
/// `/` did before. (A divisor of 0 is reported where it is divided, L0625
/// or L1002.) `value_of` gives the constants' values.
pub(crate) fn unproved_division(
    e: &Expr,
    value_of: &dyn Fn(&Name) -> Option<i128>,
) -> Option<Diagnostic> {
    let ExprKind::Binary {
        op: BinOp::Div(Rounding::Exact),
        lhs,
        rhs,
    } = &e.kind
    else {
        return None;
    };
    // A float division rounds to the nearest float (R116).
    if crate::floats::written_float(lhs) || crate::floats::written_float(rhs) {
        return None;
    }
    let constant = |x: &Expr| fold_constant(x, value_of).and_then(Result::ok);
    match (constant(lhs), constant(rhs)) {
        (_, Some(-1..=1)) => return None,
        (Some(n), Some(d)) if n % d == 0 => return None,
        _ => {}
    }
    let written = crate::units::show(e);
    Some(
        Diagnostic::error(
            "L0717",
            e.span,
            format!("`{written}` can leave a remainder, so it says how it rounds (R104)"),
        )
        .with_help(format!(
            "write `({written}).{}()` to drop the remainder, or round another way with {}; only a division the compiler proves exact needs none (its divisor is the constant 1, or both sides are constants that divide evenly)",
            Rounding::TowardZero.method(),
            Rounding::others_text(Rounding::TowardZero)
        )),
    )
}

/// Every division in a constant expression (an array size, a capacity, a
/// range bound) with no rounding method, for L0717.
pub(crate) fn constant_divisions<'e>(e: &'e Expr, out: &mut Vec<&'e Expr>) {
    match &e.kind {
        // A chain: its nodes down the left side, then its operands (LN-758).
        ExprKind::Binary { op, .. } => {
            if *op == BinOp::Div(Rounding::Exact) {
                let (_, nodes) = e.chain();
                out.extend(nodes.into_iter().rev());
            }
            for o in e.operands() {
                constant_divisions(o, out);
            }
        }
        ExprKind::Unary { operand, .. } => constant_divisions(operand, out),
        ExprKind::Call { args, .. } => args.iter().for_each(|a| constant_divisions(a, out)),
        _ => {}
    }
}

/// `fold_whole` for those that work in 128 bits: `None` too for a value
/// beyond 128 bits, or a constant (`value_of`) they don't know.
pub(crate) fn fold_constant(
    e: &Expr,
    value_of: &dyn Fn(&Name) -> Option<i128>,
) -> Option<Result<i128, (Span, String)>> {
    let huge_of = |n: &Name| value_of(n).map(Huge::from);
    match fold_whole(e, &huge_of)? {
        Ok(v) => v.to_i128().map(Ok),
        Err(x) => Some(Err(x)),
    }
}

/// The value of a constant whole-number expression, folded when checking
/// (array sizes, capacities, and constant initializers; L0615, L0625): made
/// only of integer literals, integer constants (`value_of` gives their
/// values), `+`, `-`, `*`, `/` (rounded as written, R104), `rem`, `mod`,
/// negation, `to_count` (R96), and parentheses. `None` if it is not one.
/// `Some(Err(...))` if a step divides by zero or a result leaves its
/// width: 64 bits, or 128 or 256 where an operand is a number that
/// needs them (one beyond 64 bits, LN-1403, LN-1940), as the types say.
/// The engines evaluate the same expression with the same arithmetic.
pub(crate) fn fold_whole(
    e: &Expr,
    value_of: &dyn Fn(&Name) -> Option<Huge>,
) -> Option<Result<Huge, (Span, String)>> {
    match &e.kind {
        ExprKind::Int(s) => crate::semantics::huge::literal(s).map(Ok),
        ExprKind::Name(n) => value_of(n).map(Ok),
        // `to_count(EGGNOG__LITRES_I) + 1`: stripping a unit keeps the value.
        ExprKind::Call { callee, args } if callee.norm == "to_count" && args.len() == 1 => {
            fold_whole(&args[0], value_of)
        }
        // `-9223372036854775808` and the smallest number of each width are
        // in range, though their digits aren't.
        ExprKind::Unary {
            op: UnOp::Neg,
            operand,
        } if matches!(&operand.kind, ExprKind::Int(s) if s.parse::<i128>().is_err()) => {
            let ExprKind::Int(s) = &operand.kind else {
                unreachable!("a literal")
            };
            crate::semantics::huge::negative_literal(s).map(Ok)
        }
        ExprKind::Unary {
            op: UnOp::Neg,
            operand,
        } => Some(fold_whole(operand, value_of)?.and_then(|v| {
            // A number's negation is one of its width unless it is the
            // smallest (which comes from its literal, above).
            match v.checked_neg() {
                Some(n) if width_of(n) <= width_of(v) => Ok(n),
                _ => Err((
                    e.span,
                    format!("constant arithmetic leaves the whole numbers: -({v})"),
                )),
            }
        })),
        ExprKind::Binary { op, .. } => {
            use BinOp::*;
            if !matches!(op, Add | Sub | Mul | Div(_) | Rem | Mod) {
                return None;
            }
            // A chain is folded from its left end in a loop (LN-758).
            let (base, nodes) = e.chain();
            let mut acc = fold_whole(base, value_of)?;
            for n in nodes {
                let ExprKind::Binary { rhs, .. } = &n.kind else {
                    return None;
                };
                let r = fold_whole(rhs, value_of)?;
                acc = fold_step(n, *op, acc, r)?;
            }
            Some(acc)
        }
        _ => None,
    }
}

/// The bits a constant's type holds it in: 64, 128 or 256 (LN-1940).
fn width_of(v: Huge) -> u32 {
    match crate::types::Width::of_bits(v.min_width()) {
        Some(w) => w.bits(),
        None if v.fits(64) => 64,
        None => crate::semantics::MAX_BITS + 1,
    }
}

/// One operator of a chain of constants: both sides folded already.
fn fold_step(
    n: &Expr,
    op: BinOp,
    l: Result<Huge, (Span, String)>,
    r: Result<Huge, (Span, String)>,
) -> Option<Result<Huge, (Span, String)>> {
    use BinOp::*;
    let op = &op;
    let (l, r) = match (l, r) {
        (Err(x), _) | (_, Err(x)) => return Some(Err(x)),
        (Ok(l), Ok(r)) => (l, r),
    };
    if matches!(op, Div(_) | Rem | Mod) && r.is_zero() {
        return Some(Err((
            n.span,
            format!(
                "constant arithmetic divides by zero: `{l} {} 0`",
                op.symbol()
            ),
        )));
    }
    // An operand beyond 64 bits: the engines' arithmetic of the wider
    // one's width (LN-1403, LN-1940).
    let bits = width_of(l).max(width_of(r));
    if bits > 64 {
        return Some(
            match crate::semantics::huge::binary(*op, l, r, bits.min(crate::semantics::MAX_BITS))? {
                Ok(v) => Ok(v),
                Err(_) => Err((
                    n.span,
                    format!(
                        "constant arithmetic leaves the {bits}-bit range: `{l} {} {r}`",
                        op.symbol()
                    ),
                )),
            },
        );
    }
    // The engines' own arithmetic (`semantics`, LN-350): both
    // sides fit 64 bits, checked above.
    let (a, b) = (l.to_i64()?, r.to_i64()?);
    Some(match crate::semantics::binary(*op, a, b)? {
        Ok(v) => Ok(Huge::from(v)),
        Err(_) => {
            // The exact value, for the message.
            let (l, r) = (i128::from(a), i128::from(b));
            let v = match op {
                Add => l + r,
                Sub => l - r,
                Mul => l * r,
                _ => rounding_quotient(*op, l, r),
            };
            Err((
                n.span,
                format!(
                    "constant arithmetic leaves the 64-bit range: `{l} {} {r}` is {v}",
                    op.symbol()
                ),
            ))
        }
    })
}

/// The exact quotient of a division that overflowed (only `MIN / -1`).
fn rounding_quotient(op: BinOp, l: i128, r: i128) -> i128 {
    match op {
        BinOp::Div(rounding) => rounding.divide(l, r),
        _ => l % r,
    }
}

/// Every declaration in a block and the blocks inside it, in order: its
/// name, where it is, and its value if it is a single one (LN-1646).
fn decls_in(b: &Block, out: &mut Vec<(String, Span, Option<Expr>)>) {
    for s in &b.stmts {
        match &s.kind {
            StmtKind::Decl(d) => {
                let value = match (&d.init, d.dims.is_empty()) {
                    (Some(Init::Expr(e)), true) => Some(e.clone()),
                    _ => None,
                };
                out.push((d.name.norm.clone(), d.name.span, value));
            }
            StmtKind::Context { arms, default, .. } => {
                for a in arms {
                    decls_in(&a.body, out);
                }
                if let Some(d) = default {
                    decls_in(d, out);
                }
            }
            StmtKind::On { branches, .. } => {
                for br in branches {
                    decls_in(&br.body, out);
                }
            }
            _ => {}
        }
    }
}

/// `text` with each whole name `word` in it (case ignored) replaced.
fn replace_word(text: &str, word: &str, with: &str) -> String {
    let ident = |c: char| c.is_ascii_alphanumeric() || c == '_';
    let lower = text.to_ascii_lowercase();
    let w = word.to_ascii_lowercase();
    let mut out = String::new();
    let mut at = 0;
    while let Some(k) = lower[at..].find(&w) {
        let start = at + k;
        let end = start + w.len();
        let before = text[..start].chars().next_back().is_some_and(ident);
        let after = text[end..].chars().next().is_some_and(ident);
        out.push_str(&text[at..start]);
        out.push_str(if before || after {
            &text[start..end]
        } else {
            with
        });
        at = end;
    }
    out.push_str(&text[at..]);
    out
}

/// The variable or field path an expression names, if it is one:
/// `x`, `route.best__cost_i_n`. Array elements and calls are not paths.
/// Every name an expression mentions as a value or a callee (not field
/// names), for the initialization order (L0626).
fn names_in_expr<'a>(e: &'a Expr, out: &mut Vec<&'a Name>) {
    match &e.kind {
        ExprKind::Named { .. } => unreachable!("dims::resolve lowers every named index first"),
        ExprKind::Convert { value, .. } | ExprKind::RangeCheck { value, .. } => {
            names_in_expr(value, out)
        }
        ExprKind::Int(_)
        | ExprKind::Bits(_)
        | ExprKind::Bool(_)
        | ExprKind::Decimal(_)
        | ExprKind::Float { .. }
        | ExprKind::Str(_)
        | ExprKind::Stop { .. }
        | ExprKind::Null
        | ExprKind::First
        | ExprKind::Restarts(_) => {}
        ExprKind::Holes { parts, .. } => {
            HolePart::values(parts).for_each(|h| names_in_expr(h, out))
        }
        ExprKind::Name(n) => out.push(n),
        ExprKind::Index { base, indices } => {
            out.push(base);
            indices.iter().for_each(|i| names_in_expr(i, out));
        }
        ExprKind::Call { callee, args } => {
            out.push(callee);
            args.iter().for_each(|a| names_in_expr(a, out));
        }
        ExprKind::Length { base, .. }
        | ExprKind::DimLength { base, .. }
        | ExprKind::Transposed { base, .. } => names_in_expr(base, out),
        ExprKind::Unary { operand, .. } => names_in_expr(operand, out),
        ExprKind::Binary { .. } => {
            for o in e.operands() {
                names_in_expr(o, out);
            }
        }
        ExprKind::Field { base, .. } => names_in_expr(base, out),
        ExprKind::Element { base, indices } => {
            names_in_expr(base, out);
            indices.iter().for_each(|i| names_in_expr(i, out));
        }
        ExprKind::MethodCall {
            receiver,
            method,
            args,
        } => {
            names_in_expr(receiver, out);
            out.push(method);
            args.iter().for_each(|a| names_in_expr(a, out));
        }
        ExprKind::RecordLit { fields, .. } => {
            fields.iter().for_each(|f| names_in_init(&f.init, out));
        }
        ExprKind::IsNull { value, .. } => names_in_expr(value, out),
        ExprKind::Last { length } => names_in_expr(length, out),
        ExprKind::View {
            base,
            start,
            length,
            rest,
        } => {
            names_in_expr(base, out);
            names_in_expr(start, out);
            if let Some(l) = length {
                names_in_expr(l, out);
            }
            for part in rest {
                names_in_expr(&part.start, out);
                if let Some(l) = part.count() {
                    names_in_expr(l, out);
                }
            }
        }
    }
}

fn names_in_init<'a>(i: &'a Init, out: &mut Vec<&'a Name>) {
    match i {
        Init::Expr(e) | Init::Fill { value: e, .. } => names_in_expr(e, out),
        Init::List { items, .. } => items.iter().for_each(|i| names_in_init(i, out)),
    }
}

fn names_in_block<'a>(b: &'a Block, out: &mut Vec<&'a Name>) {
    for p in &b.proofs {
        names_in_expr(&p.expr, out);
    }
    for s in &b.stmts {
        match &s.kind {
            StmtKind::Decl(d) => {
                d.dims.iter().for_each(|e| names_in_expr(e, out));
                if let Some(init) = &d.init {
                    names_in_init(init, out);
                }
            }
            StmtKind::Assign { target, value } => {
                names_in_expr(target, out);
                names_in_expr(value, out);
            }
            StmtKind::AssignList { target, init } => {
                names_in_expr(target, out);
                names_in_init(init, out);
            }
            StmtKind::Call(e) | StmtKind::Discard(e) => names_in_expr(e, out),
            StmtKind::Return { value, cond } => {
                value.iter().for_each(|e| names_in_expr(e, out));
                cond.iter().for_each(|e| names_in_expr(e, out));
            }
            StmtKind::Leave { cond, .. } | StmtKind::Restart { cond, .. } => {
                cond.iter().for_each(|e| names_in_expr(e, out));
            }
            StmtKind::Context {
                each,
                arms,
                default,
                ..
            } => {
                if let Some(fe) = each {
                    names_in_expr(&fe.array, out);
                }
                for a in arms {
                    names_in_expr(&a.cond, out);
                    names_in_block(&a.body, out);
                }
                if let Some(d) = default {
                    names_in_block(d, out);
                }
            }
            StmtKind::On {
                value, branches, ..
            } => {
                names_in_expr(value, out);
                branches.iter().for_each(|b| names_in_block(&b.body, out));
            }
        }
    }
}

/// Every name a function's contracts and body mention. Locals never shadow
/// module-level names (L0607), so a module-level name found here is that
/// value.
fn names_in_function<'a>(f: &'a Function, out: &mut Vec<&'a Name>) {
    for p in &f.params {
        p.dims.iter().flatten().for_each(|e| names_in_expr(e, out));
    }
    f.entry_proofs().for_each(|e| names_in_expr(e, out));
    f.ensures.iter().for_each(|e| names_in_expr(e, out));
    names_in_block(&f.body, out);
}

/// Does a `restart` of the context `ctx` stand in these blocks (at any
/// depth)? Then the context is a loop.
fn restarts_in(blocks: &[&Block], ctx: &str) -> bool {
    fn stmts(list: &[Stmt], ctx: &str) -> bool {
        list.iter().any(|s| match &s.kind {
            StmtKind::Restart { target, .. } => target.norm == ctx,
            StmtKind::Context { arms, default, .. } => {
                arms.iter().any(|a| stmts(&a.body.stmts, ctx))
                    || default.as_ref().is_some_and(|d| stmts(&d.stmts, ctx))
            }
            StmtKind::On { branches, .. } => branches.iter().any(|b| stmts(&b.body.stmts, ctx)),
            _ => false,
        })
    }
    blocks.iter().any(|b| stmts(&b.stmts, ctx))
}

/// Does every branch of an `on` name members (none `null` or `not
/// null`)? Then a nullable value known present is dispatched on its
/// members (LN-980).
pub(crate) fn on_members(branches: &[OnBranch]) -> bool {
    branches
        .iter()
        .flat_map(|b| b.labels.iter())
        .all(|l| matches!(l, OnLabel::Member(_)))
        && branches.iter().any(|b| !b.labels.is_empty())
}

fn path_of(e: &Expr) -> Option<String> {
    match &e.kind {
        ExprKind::Name(n) => Some(n.norm.clone()),
        ExprKind::Field { base, field } => path_of(base).map(|p| format!("{p}.{}", field.norm)),
        // A map's lookup with a key that is a name, a field, or a literal
        // (LN-1520): `m[k]`, `m[2__count_i]`.
        ExprKind::Index { base, indices } if indices.len() == 1 && is_map_name(&base.norm) => {
            map_key(&indices[0]).map(|k| format!("{}[{k}]", base.norm))
        }
        _ => None,
    }
}

/// A map, by its name's unit (`seen__count_i_to_count_i_map`).
fn is_map_name(norm: &str) -> bool {
    matches!(names::collection_of(norm), Some((CollKind::Map, _)))
}

/// A key a proof of a map's lookup can name (LN-1520): a variable or a
/// field path, which the proof follows, or a literal (`#` and its text).
fn map_key(e: &Expr) -> Option<String> {
    match &e.kind {
        ExprKind::Name(_) | ExprKind::Field { .. } => {
            let p = path_of(e)?;
            (!p.contains('[')).then_some(p)
        }
        ExprKind::Int(_) | ExprKind::Str(_) | ExprKind::Bool(_) | ExprKind::Bits(_) => {
            Some(format!("#{}", crate::units::show(e)))
        }
        _ => None,
    }
}

/// The variables a proof's path depends on: its root, and for a map's
/// lookup (`m[k]`, `m[k].f`) the map first, then the key's root, unless
/// the key is a literal.
fn proof_roots(p: &str) -> Vec<&str> {
    match (p.find('['), p.rfind(']')) {
        (Some(open), Some(close)) if close > open => {
            let mut roots = vec![&p[..open]];
            let key = &p[open + 1..close];
            if !key.starts_with('#') {
                roots.push(key.split('.').next().unwrap_or(key));
            }
            roots
        }
        _ => vec![p.split('.').next().unwrap_or(p)],
    }
}

/// The variable at the root of a place (`a` in `a[i].b.c[j]`).
fn root_name(e: &Expr) -> Option<&Name> {
    match &e.kind {
        ExprKind::Name(n) => Some(n),
        ExprKind::Index { base, .. } => Some(base),
        ExprKind::Field { base, .. }
        | ExprKind::Element { base, .. }
        | ExprKind::View { base, .. } => root_name(base),
        _ => None,
    }
}

/// Source-like text of a simple expression, for messages.
fn expr_text(e: &Expr) -> String {
    match &e.kind {
        ExprKind::Name(n) => n.text.clone(),
        ExprKind::Field { base, field } => format!("{}.{}", expr_text(base), field.text),
        ExprKind::Index { base, .. } => format!("{}[...]", base.text),
        ExprKind::Element { base, .. } => format!("{}[...]", expr_text(base)),
        ExprKind::Call { callee, .. } => format!("{}(...)", callee.text),
        ExprKind::MethodCall {
            receiver, method, ..
        } => format!("{}.{}(...)", expr_text(receiver), method.text),
        _ => "x".to_string(),
    }
}

/// `first`, or a chain that starts with it (`first + i`).
fn starts_with_first(e: &Expr) -> bool {
    match &e.kind {
        ExprKind::First => true,
        ExprKind::Binary { lhs, .. } => starts_with_first(lhs),
        _ => false,
    }
}

/// A chain of `+` and `-` that starts with `first`, without it: `first +
/// w - 1` is `w - 1` after `first +`, and `first - a + b` is `a - b` after
/// `first -` (the bool: the rest is subtracted). `None` if `e` doesn't
/// start with `first` followed by `+` or `-`.
fn strip_first(e: &Expr) -> Option<(bool, Expr)> {
    let ExprKind::Binary { op, lhs, rhs } = &e.kind else {
        return None;
    };
    if !matches!(op, BinOp::Add | BinOp::Sub) {
        return None;
    }
    if matches!(lhs.kind, ExprKind::First) {
        return Some((*op == BinOp::Sub, (**rhs).clone()));
    }
    let (negative, rest) = strip_first(lhs)?;
    let op = match (op, negative) {
        (BinOp::Add, true) => BinOp::Sub,
        (BinOp::Sub, true) => BinOp::Add,
        (op, _) => *op,
    };
    let span = rest.span.to(rhs.span);
    Some((
        negative,
        Expr {
            id: crate::ast::NodeId::NONE,
            kind: ExprKind::Binary {
                op,
                lhs: Box::new(rest),
                rhs: rhs.clone(),
            },
            span,
        },
    ))
}

/// A count as written after an anchor's `+` or `-` in a help: a chain of
/// `+` and `-` would change its signs, and any other operator mixes, so
/// only a name, a number, or a call goes bare (LN-1691).
pub(crate) fn grouped_count(e: &Expr) -> String {
    match &e.kind {
        ExprKind::Binary { .. } => format!("({})", crate::units::show(e)),
        _ => crate::units::show(e),
    }
}

/// An unanchored index written from `first` (R99), for L0827's help: `0`
/// is `first`, `-k` is `first - k`, a chain of `+` and `-` continues after
/// `first +` (`i - 1` is `first + i - 1__count_i`, LN-1655), a chain with
/// an anchor added in it starts with it (`i + last - 1` is `last + i -
/// 1__count_i`), and any other operator is grouped: `first + (i * 2)`.
fn anchored_text(written: &Expr) -> String {
    // Every bare number in it is a count (LN-1144, LN-1456).
    let mut named = written.clone();
    name_counts(&mut named);
    let i = &named;
    let show = crate::units::show;
    let grouped = |e: &Expr| match &e.kind {
        ExprKind::Binary { .. } => format!("({})", show(e)),
        _ => show(e),
    };
    if let Some((negative, rest)) = strip_first(i) {
        return match (&rest.kind, negative) {
            (
                ExprKind::Binary {
                    op: BinOp::Add | BinOp::Sub,
                    ..
                },
                false,
            ) => format!("first + {}", show(&rest)),
            (_, false) => format!("first + {}", grouped(&rest)),
            (_, true) => format!("first - {}", grouped(&rest)),
        };
    }
    match &i.kind {
        ExprKind::Int(k) if k.parse::<i128>() == Ok(0) => "first".to_string(),
        ExprKind::Int(k) => format!(
            "first + {}",
            crate::lexer::Num::named(k.digits.clone(), "count_i").written(false)
        ),
        // `x[-1]` means the last item, as in Python (LN-1455): `-k` is
        // `last - k + 1`.
        ExprKind::Unary {
            op: UnOp::Neg,
            operand,
        } => match &operand.kind {
            ExprKind::Int(k) => match k.parse::<i128>() {
                Ok(1) => "last".to_string(),
                Ok(n) if n > 1 => format!(
                    "last - {}",
                    crate::lexer::Num::named((n - 1).to_string(), "count_i").written(false)
                ),
                _ => format!("last - {}", show(operand)),
            },
            _ => format!("last - {} + 1__count_i", grouped(operand)),
        },
        ExprKind::Binary {
            op: BinOp::Add | BinOp::Sub,
            ..
        } => {
            // The operands of the chain of `+` and `-`, with their signs.
            let mut terms: Vec<(bool, &Expr)> = Vec::new();
            let mut left = i;
            while let ExprKind::Binary {
                op: op @ (BinOp::Add | BinOp::Sub),
                lhs,
                rhs,
            } = &left.kind
            {
                terms.push((*op == BinOp::Sub, rhs));
                left = lhs;
            }
            terms.push((false, left));
            terms.reverse();
            // A position already in it, added, is the anchor (LN-1456),
            // written first: two positions never add (L0716), and a
            // chain of `+` and `-` has one value in any order.
            let anchor = terms.iter().position(|(negative, t)| {
                !negative
                    && (matches!(t.kind, ExprKind::First | ExprKind::Last { .. })
                        || is_index_name(t))
            });
            match anchor {
                Some(k) => {
                    let mut out = show(terms[k].1);
                    for (j, (negative, t)) in terms.iter().enumerate() {
                        if j != k {
                            let sign = if *negative { "-" } else { "+" };
                            out.push_str(&format!(" {sign} {}", grouped(t)));
                        }
                    }
                    out
                }
                // A chain of `+` and `-` reads on after `first +`.
                None => format!("first + {}", show(i)),
            }
        }
        ExprKind::Binary { .. } => format!("first + ({})", show(i)),
        _ => format!("first + {}", show(i)),
    }
}

/// A position as written, or from an anchor if it has none (for L0633's
/// help, LN-1456).
pub(crate) fn anchored_position(e: &Expr) -> String {
    let mut left = e;
    while let ExprKind::Binary {
        op: BinOp::Add | BinOp::Sub,
        lhs,
        ..
    } = &left.kind
    {
        left = lhs;
    }
    if matches!(left.kind, ExprKind::First | ExprKind::Last { .. }) || is_index_name(left) {
        crate::units::show(e)
    } else {
        anchored_text(e)
    }
}

/// Whether a value is a name of a position (`at__index_i`).
fn is_index_name(e: &Expr) -> bool {
    matches!(&e.kind, ExprKind::Name(n) if names::is_index_name(&n.norm))
}

/// Name every bare number in an expression a count (`1` is `1__count_i`).
fn name_counts(e: &mut Expr) {
    match &mut e.kind {
        ExprKind::Int(k) if k.unit.is_none() && k.parse::<i128>() != Ok(0) => {
            k.unit = Some("count_i".into());
        }
        ExprKind::Binary { lhs, rhs, .. } => {
            name_counts(lhs);
            name_counts(rhs);
        }
        ExprKind::Unary { operand, .. } => name_counts(operand),
        _ => {}
    }
}

/// The same array, row, or field, written the same way (for L0907):
/// names, fields, and indices that are names, whole-number literals, or
/// anchored positions.
fn same_place(a: &Expr, b: &Expr) -> bool {
    match (&a.kind, &b.kind) {
        (ExprKind::Name(x), ExprKind::Name(y)) => x.norm == y.norm,
        (ExprKind::Int(x), ExprKind::Int(y)) => x == y,
        (ExprKind::First, ExprKind::First) => true,
        (ExprKind::Restarts(x), ExprKind::Restarts(y)) => x.norm == y.norm,
        (
            ExprKind::Binary {
                op: p,
                lhs: pl,
                rhs: pr,
            },
            ExprKind::Binary {
                op: q,
                lhs: ql,
                rhs: qr,
            },
        ) => p == q && same_place(pl, ql) && same_place(pr, qr),
        (
            ExprKind::Index {
                base: x,
                indices: xi,
            },
            ExprKind::Index {
                base: y,
                indices: yi,
            },
        ) => {
            x.norm == y.norm
                && xi.len() == yi.len()
                && xi.iter().zip(yi).all(|(p, q)| same_place(p, q))
        }
        (
            ExprKind::Element {
                base: x,
                indices: xi,
            },
            ExprKind::Element {
                base: y,
                indices: yi,
            },
        ) => {
            same_place(x, y)
                && xi.len() == yi.len()
                && xi.iter().zip(yi).all(|(p, q)| same_place(p, q))
        }
        (ExprKind::Field { base: x, field: f }, ExprKind::Field { base: y, field: g }) => {
            f.norm == g.norm && same_place(x, y)
        }
        _ => false,
    }
}

fn target_text(e: &Expr) -> String {
    expr_text(e)
}

/// The nullable paths that are known present when `e` is `when`:
/// `x is not null` (true), `x is null` (false), through `and` (true),
/// `or` (false), and `not`.
fn not_null_when(e: &Expr, when: bool) -> Vec<String> {
    match &e.kind {
        ExprKind::IsNull { value, negated } if *negated == when => {
            path_of(value).into_iter().collect()
        }
        // A chain's operands, in order, in a loop (LN-758).
        ExprKind::Binary { op: BinOp::And, .. } if when => e
            .operands()
            .into_iter()
            .flat_map(|o| not_null_when(o, true))
            .collect(),
        ExprKind::Binary { op: BinOp::Or, .. } if !when => e
            .operands()
            .into_iter()
            .flat_map(|o| not_null_when(o, false))
            .collect(),
        ExprKind::Unary {
            op: UnOp::Not,
            operand,
        } => not_null_when(operand, !when),
        // `m.contains(k)`: the lookup `m[k]` is present (LN-1520).
        ExprKind::MethodCall {
            receiver,
            method,
            args,
        } if when && method.norm == "contains" && args.len() == 1 => match &receiver.kind {
            ExprKind::Name(m) if is_map_name(&m.norm) => map_key(&args[0])
                .map(|k| format!("{}[{k}]", m.norm))
                .into_iter()
                .collect(),
            _ => Vec::new(),
        },
        _ => Vec::new(),
    }
}

/// May the statement assign the whole variable `root` (`m := ...;`, not
/// `m[k] := ...;`) anywhere inside it, or, for a module-level variable,
/// call a procedure that might? A map's item stored never removes a key
/// (LN-1520).
fn stmt_replaces_root(s: &Stmt, root: &str, global: bool) -> bool {
    let in_block = |b: &Block| b.stmts.iter().any(|s| stmt_replaces_root(s, root, global));
    match &s.kind {
        // `m := m.add(k, v);` adds a key, and removes none (LN-1524).
        StmtKind::Assign { target, value }
            if matches!(
                crate::builtins::in_place_method(target, value),
                Some((_, Method::Add, _))
            ) =>
        {
            false
        }
        StmtKind::Assign { target, .. } | StmtKind::AssignList { target, .. } => {
            matches!(&target.kind, ExprKind::Name(n) if n.norm == root)
        }
        StmtKind::Call(e) => {
            global
                && !matches!(&e.kind, ExprKind::Call { callee, .. }
                    if builtins::find(&callee.norm).is_some())
        }
        StmtKind::Context { arms, default, .. } => {
            arms.iter().any(|a| in_block(&a.body)) || default.as_ref().is_some_and(in_block)
        }
        StmtKind::On { branches, .. } => branches.iter().any(|br| in_block(&br.body)),
        _ => false,
    }
}

/// May the statement assign to the variable `root` anywhere inside it (or,
/// for a module-level variable, call a procedure that might)? Built-in
/// procedures (`write_output`) write no variables.
fn stmt_assigns_root(s: &Stmt, root: &str, global: bool) -> bool {
    let in_block = |b: &Block| b.stmts.iter().any(|s| stmt_assigns_root(s, root, global));
    match &s.kind {
        StmtKind::Assign { target, .. } | StmtKind::AssignList { target, .. } => {
            root_name(target).is_some_and(|n| n.norm == root)
        }
        StmtKind::Call(e) => {
            global
                && !matches!(&e.kind, ExprKind::Call { callee, .. }
                    if builtins::find(&callee.norm).is_some())
        }
        StmtKind::Context { arms, default, .. } => {
            arms.iter().any(|a| in_block(&a.body)) || default.as_ref().is_some_and(in_block)
        }
        StmtKind::On { branches, .. } => branches.iter().any(|br| in_block(&br.body)),
        _ => false,
    }
}

/// LN-1524, after checking: `m := m.add(k, v);` stores `v` under `k`, as
/// the engines' map store does, so everything after the checker sees
/// `m[k] := v;`. The store's place spans the whole `m.add(k, v)`, after
/// the `:=`, which is how `guard_map_updates` tells an add from an update.
pub fn lower_map_adds(program: &mut Program) {
    struct Adds;
    impl crate::walk::VisitMut for Adds {
        fn stmt(&mut self, s: &mut Stmt) {
            crate::walk::walk_stmt(self, s);
            let StmtKind::Assign { target, value } = &mut s.kind else {
                return;
            };
            let Some((m, Method::Add, [_, _])) = crate::builtins::in_place_method(target, value)
            else {
                return;
            };
            if !is_map_name(&m.norm) {
                return;
            }
            let m = m.clone();
            let ExprKind::MethodCall { args, .. } = &mut value.kind else {
                return;
            };
            let v = args.pop().expect("a value");
            let k = args.pop().expect("a key");
            *target = Expr {
                id: crate::ast::NodeId::NONE,
                kind: ExprKind::Index {
                    base: m,
                    indices: vec![k],
                },
                span: value.span,
            };
            *value = v;
        }
    }
    for item in &mut program.items {
        if let Item::Function(f) = item {
            crate::walk::walk_block(&mut Adds, &mut f.body);
        }
    }
}

/// Is this store `m[k] := v;` an update, written so, rather than an add
/// lowered by `lower_map_adds` (whose place holds its value)?
fn map_update(target: &Expr, value: &Expr) -> bool {
    matches!(&target.kind, ExprKind::Index { base, .. } if is_map_name(&base.norm))
        && !target.span.contains(&value.span)
}

/// Is this store `m[k] := v;` an add, `m := m.add(k, v);` lowered by
/// `lower_map_adds` (whose place holds its value)?
fn map_add_store(target: &Expr, value: &Expr) -> bool {
    matches!(&target.kind, ExprKind::Index { base, .. } if is_map_name(&base.norm))
        && target.span.contains(&value.span)
}

/// LN-1524, for the engines: each update `m[k] := v;` is kept by a check
/// that the key is present, which stops the program (L1026) if it isn't,
/// on every engine, before the store; and each add `m := m.add(k, v);`
/// by a check that it is missing, which stops it (L1027) if it is there
/// (LN-1550), as Ada's `Insert` raises `Constraint_Error`.
pub fn guard_map_updates(program: &mut Program) {
    fn block(b: &mut Block, n: &mut usize) {
        let stmts = std::mem::take(&mut b.stmts);
        for mut s in stmts {
            match &mut s.kind {
                StmtKind::Context { arms, default, .. } => {
                    for a in arms.iter_mut() {
                        block(&mut a.body, n);
                    }
                    if let Some(d) = default {
                        block(d, n);
                    }
                }
                StmtKind::On { branches, .. } => {
                    for br in branches.iter_mut() {
                        block(&mut br.body, n);
                    }
                }
                StmtKind::Assign { target, value }
                    if map_update(target, value) || map_add_store(target, value) =>
                {
                    let add = map_add_store(target, value);
                    *n += 1;
                    let name = Name {
                        text: format!("context_key_kept_{n}"),
                        norm: format!("context_key_kept_{n}"),
                        span: s.span,
                        id: crate::ast::NodeId::NONE,
                    };
                    // The key: the place's, the whole `m.add(k, v)` for an
                    // add, so the lookup is `m[k]` either way.
                    let ExprKind::Index { base, indices } = &target.kind else {
                        unreachable!("a map's store")
                    };
                    let lookup = Expr {
                        id: crate::ast::NodeId::NONE,
                        kind: ExprKind::Index {
                            base: base.clone(),
                            indices: indices.clone(),
                        },
                        span: if add { indices[0].span } else { target.span },
                    };
                    let shown = crate::units::show(&lookup);
                    let missing = Expr {
                        id: crate::ast::NodeId::NONE,
                        kind: ExprKind::IsNull {
                            value: Box::new(lookup),
                            negated: add,
                        },
                        span: target.span,
                    };
                    let (code, message) = if add {
                        (
                            "L1027",
                            format!(
                                "`{}.add(...)` adds a key that is already in the map: update it with `{shown} := ...;` (LN-1550)",
                                base.text
                            ),
                        )
                    } else {
                        (
                            "L1026",
                            format!(
                                "`{shown}` updates a key that isn't in the map: add it with `add` (LN-1524)"
                            ),
                        )
                    };
                    let stop = Expr {
                        id: crate::ast::NodeId::NONE,
                        kind: ExprKind::Stop { code, message },
                        span: target.span,
                    };
                    let body = Block {
                        open: s.span,
                        close: s.span,
                        stmts: vec![Stmt {
                            kind: StmtKind::Discard(stop),
                            span: s.span,
                        }],
                        proofs: Vec::new(),
                    };
                    b.stmts.push(Stmt {
                        kind: StmtKind::Context {
                            name: name.clone(),
                            each: None,
                            arms: vec![Branch {
                                cond: missing,
                                body,
                            }],
                            default: None,
                            end_name: name,
                        },
                        span: s.span,
                    });
                }
                _ => {}
            }
            b.stmts.push(s);
        }
    }
    let mut n = 0;
    for item in &mut program.items {
        if let Item::Function(f) = item {
            block(&mut f.body, &mut n);
        }
    }
}

/// R102, after checking: an array indexed by a choice is an array of as
/// many elements as the choice has members, in member order. Replace each
/// dimension that names a choice (of a declaration or a record field) with
/// the number of members, and put each list that names its members in
/// member order, so the unit checker and the engines see plain arrays. A
/// list the checker rejected (a missing or unknown member) is left as it
/// is; the program does not run.
pub fn lower_choice_arrays(program: &mut Program) {
    let mut members: HashMap<String, Vec<String>> = HashMap::new();
    for item in &program.items {
        if let Item::Choice(c) = item {
            members
                .entry(c.name.norm.clone())
                .or_insert_with(|| c.members.iter().map(|m| m.norm.clone()).collect());
        }
    }
    if members.is_empty() {
        return;
    }
    let lower = Lower { members };
    // An imported constant indexed by a choice (LN-1101): the importer's
    // checker read its choice, and everything after reads its size.
    for imp in &mut program.imported {
        if let Item::Decl(d) = &mut imp.item {
            d.dims.iter_mut().for_each(|e| lower.dim(e));
        }
    }
    for item in &mut program.items {
        match item {
            Item::Decl(d) => lower.decl(d),
            Item::Function(f) => {
                f.requires.iter_mut().for_each(|e| lower.expr(e));
                f.ensures.iter_mut().for_each(|e| lower.expr(e));
                f.decreases.iter_mut().for_each(|e| lower.expr(e));
                f.recursion.iter_mut().for_each(|e| lower.expr(e));
                lower.block(&mut f.body);
            }
            Item::Record(r) => {
                for f in &mut r.fields {
                    f.dims.iter_mut().for_each(|d| lower.dim(d));
                }
            }
            Item::Choice(_)
            | Item::TextType(_)
            | Item::Unit(_)
            | Item::Outcome(_)
            | Item::Encoding(_) => {}
        }
    }
}

struct Lower {
    /// Each choice's members, in order.
    members: HashMap<String, Vec<String>>,
}

impl Lower {
    fn dim(&self, d: &mut Expr) {
        if let ExprKind::Name(n) = &d.kind {
            if let Some(m) = self.members.get(&n.norm) {
                d.kind = ExprKind::Int(m.len().to_string().into());
            }
        }
    }

    /// The members, in order, of the choice `key` is a member of.
    fn members_of(&self, key: &Name) -> Option<&Vec<String>> {
        self.members.values().find(|m| m.contains(&key.norm))
    }

    /// A member's position in its choice.
    fn position(&self, key: &Name) -> Option<usize> {
        self.members
            .values()
            .find_map(|m| m.iter().position(|x| *x == key.norm))
    }

    fn decl(&self, d: &mut Decl) {
        d.dims.iter_mut().for_each(|e| self.dim(e));
        if let Some(init) = &mut d.init {
            self.init(init);
        }
    }

    fn init(&self, i: &mut Init) {
        match i {
            Init::Expr(e) | Init::Fill { value: e, .. } => self.expr(e),
            Init::List { items, keys, .. } => {
                items.iter_mut().for_each(|i| self.init(i));
                if keys.is_empty() || keys.len() != items.len() {
                    return;
                }
                if keys[0].norm == "all" {
                    // `{ all := d, MEMBER := v, ... }` (LN-482): every
                    // member, `d` where none is named.
                    let Some(order) = keys.get(1).and_then(|k| self.members_of(k)) else {
                        return;
                    };
                    let mut full: Vec<Option<Init>> = vec![None; order.len()];
                    for (k, item) in keys[1..].iter().zip(&items[1..]) {
                        let Some(at) = order.iter().position(|m| *m == k.norm) else {
                            return;
                        };
                        if full[at].is_some() {
                            return;
                        }
                        full[at] = Some(item.clone());
                    }
                    let rest = items[0].clone();
                    *items = full
                        .into_iter()
                        .map(|i| i.unwrap_or_else(|| rest.clone()))
                        .collect();
                    keys.clear();
                    return;
                }
                let at: Option<Vec<usize>> = keys.iter().map(|k| self.position(k)).collect();
                let Some(at) = at else { return };
                let mut sorted: Vec<usize> = at.clone();
                sorted.sort_unstable();
                sorted.dedup();
                if sorted.len() != at.len() {
                    return;
                }
                let mut paired: Vec<(usize, Init)> = at.into_iter().zip(items.drain(..)).collect();
                paired.sort_by_key(|(k, _)| *k);
                *items = paired.into_iter().map(|(_, i)| i).collect();
                keys.clear();
            }
        }
    }

    fn expr(&self, e: &mut Expr) {
        match &mut e.kind {
            ExprKind::Named { .. } => unreachable!("dims::resolve lowers every named index first"),
            ExprKind::RecordLit { fields, .. } => {
                fields.iter_mut().for_each(|f| self.init(&mut f.init))
            }
            ExprKind::Index { indices, .. } => indices.iter_mut().for_each(|i| self.expr(i)),
            ExprKind::Call { args, .. } => args.iter_mut().for_each(|a| self.expr(a)),
            ExprKind::Element { base, indices } => {
                self.expr(base);
                indices.iter_mut().for_each(|i| self.expr(i));
            }
            ExprKind::MethodCall { receiver, args, .. } => {
                self.expr(receiver);
                args.iter_mut().for_each(|a| self.expr(a));
            }
            ExprKind::Length { base, .. }
            | ExprKind::DimLength { base, .. }
            | ExprKind::Transposed { base, .. }
            | ExprKind::Last { length: base }
            | ExprKind::Field { base, .. }
            | ExprKind::Unary { operand: base, .. }
            | ExprKind::IsNull { value: base, .. }
            | ExprKind::Convert { value: base, .. }
            | ExprKind::RangeCheck { value: base, .. } => self.expr(base),
            ExprKind::Binary { .. } => e.chain_mut(|n, is_base| {
                if is_base {
                    return self.expr(n);
                }
                if let ExprKind::Binary { rhs, .. } = &mut n.kind {
                    self.expr(rhs);
                }
            }),
            ExprKind::View {
                base,
                start,
                length,
                rest,
            } => {
                self.expr(base);
                self.expr(start);
                if let Some(l) = length {
                    self.expr(l);
                }
                for part in rest {
                    self.expr(&mut part.start);
                    if let Some(Some(l)) = &mut part.length {
                        self.expr(l);
                    }
                }
            }
            ExprKind::Int(_)
            | ExprKind::Bits(_)
            | ExprKind::Bool(_)
            | ExprKind::Decimal(_)
            | ExprKind::Float { .. }
            | ExprKind::Str(_)
            | ExprKind::Holes { .. }
            | ExprKind::Name(_)
            | ExprKind::Stop { .. }
            | ExprKind::Null
            | ExprKind::First
            | ExprKind::Restarts(_) => {}
        }
    }

    fn block(&self, b: &mut Block) {
        for p in &mut b.proofs {
            self.expr(&mut p.expr);
        }
        for s in &mut b.stmts {
            match &mut s.kind {
                StmtKind::Decl(d) => self.decl(d),
                StmtKind::Assign { target, value } => {
                    self.expr(target);
                    self.expr(value);
                }
                StmtKind::AssignList { target, init } => {
                    self.expr(target);
                    self.init(init);
                }
                StmtKind::Call(e) | StmtKind::Discard(e) => self.expr(e),
                StmtKind::Return { value, cond } => {
                    value.iter_mut().for_each(|e| self.expr(e));
                    cond.iter_mut().for_each(|e| self.expr(e));
                }
                StmtKind::Leave { cond, .. } | StmtKind::Restart { cond, .. } => {
                    cond.iter_mut().for_each(|e| self.expr(e));
                }
                StmtKind::Context {
                    each,
                    arms,
                    default,
                    ..
                } => {
                    if let Some(fe) = each {
                        self.expr(&mut fe.array);
                    }
                    for a in arms {
                        self.expr(&mut a.cond);
                        self.block(&mut a.body);
                    }
                    if let Some(d) = default {
                        self.block(d);
                    }
                }
                StmtKind::On {
                    value, branches, ..
                } => {
                    self.expr(value);
                    branches.iter_mut().for_each(|b| self.block(&mut b.body));
                }
            }
        }
    }
}

pub fn is_terminator(s: &Stmt) -> bool {
    match &s.kind {
        StmtKind::Return { cond: None, .. } => true,
        StmtKind::Leave { cond: None, .. } | StmtKind::Restart { cond: None, .. } => true,
        // Control never continues after a context that always runs (it has
        // an `else` or no condition) and that nothing inside leaves.
        // (A for-each context ends when its items run out, so control can
        // always continue after it.)
        StmtKind::Context {
            name,
            each: None,
            arms,
            default: Some(d),
            ..
        } => {
            arms.iter()
                .all(|a| terminates(&a.body) && !leaves(&a.body, &name.norm))
                && terminates(d)
                && !leaves(d, &name.norm)
        }
        // An `on` always runs exactly one branch.
        StmtKind::On { name, branches, .. } => branches
            .iter()
            .all(|b| terminates(&b.body) && !leaves(&b.body, &name.norm)),
        _ => false,
    }
}

/// A block whose only statement is a bare `leave`, `restart`, or `return;`.
fn exit_only(b: &Block) -> bool {
    b.stmts.len() == 1
        && matches!(
            b.stmts[0].kind,
            StmtKind::Leave { cond: None, .. }
                | StmtKind::Restart { cond: None, .. }
                | StmtKind::Return {
                    value: None,
                    cond: None
                }
        )
}

/// The condition of a context that acts as a guard (R82): one arm, no
/// `else`, not a for-each, and every path through the arm ends in
/// `return`, in leaving or restarting an enclosing context, or in
/// restarting this one (which tests the condition again), never in
/// leaving it. Control reaches the lines after it only when the condition
/// was false.
fn guard_context(s: &Stmt) -> Option<&Expr> {
    match &s.kind {
        StmtKind::Context {
            name,
            each: None,
            arms,
            default: None,
            ..
        } if arms.len() == 1 => {
            let arm = &arms[0];
            (terminates(&arm.body) && !leaves(&arm.body, &name.norm)).then_some(&arm.cond)
        }
        _ => None,
    }
}

/// Does anything in the block `leave` the named context?
fn leaves(b: &Block, name: &str) -> bool {
    b.stmts.iter().any(|s| match &s.kind {
        StmtKind::Leave { target, .. } => target.norm == name,
        StmtKind::Context { arms, default, .. } => {
            arms.iter().any(|a| leaves(&a.body, name))
                || default.as_ref().is_some_and(|d| leaves(d, name))
        }
        StmtKind::On { branches, .. } => branches.iter().any(|br| leaves(&br.body, name)),
        _ => false,
    })
}

/// Every path through the block ends in `leave`, `restart`, or `return`.
pub fn terminates(b: &Block) -> bool {
    b.stmts.last().is_some_and(is_terminator)
}

/// What follows a position in a message: nothing for an index (`None`),
/// or a view's end (LN-010), `.. last` for one to the end or the start
/// plus its length minus one.
type Tail<'a> = Option<Option<&'a Expr>>;

/// The text after `start` (as shown) in a message about the position
/// `start` of an index or a view.
fn tail_text(start: &str, tail: Tail) -> String {
    match tail {
        None => String::new(),
        Some(None) => " .. last".to_string(),
        Some(Some(n)) if matches!(&n.kind, ExprKind::Int(v) if v == "1") => format!(" .. {start}"),
        Some(Some(n)) => {
            let count = match &n.kind {
                ExprKind::Binary { .. } => format!("({})", crate::units::show(n)),
                _ => crate::units::show(n),
            };
            format!(" .. {start} + ({count} - 1__count_i)")
        }
    }
}
