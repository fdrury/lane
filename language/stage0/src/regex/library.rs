//! Patterns compiled while running (LN-1836, design notes 10.6a):
//!
//! ```text
//! variable compiled__pattern_result := compile_basic(argument(2__count_i));
//! start context_pattern on compiled__pattern_result {
//!     COMPILED__PATTERN_RESULT {
//!         found__pattern_match_n := line__text.find_compiled(compiled__pattern_result.compiled__compiled_pattern);
//!         ...
//! ```
//!
//! `compile_basic(p)`, `compile_extended(p)`, `compile_backtracking_basic(p)`
//! and `compile_backtracking_extended(p)` give a `pattern_result` of the
//! language's recipe: `COMPILED__PATTERN_RESULT` with a `compiled_pattern`,
//! the program in the capacity the language fixes (4096 instructions,
//! encoded as [`super::Program::encode`] encodes one), or
//! `MALFORMED__PATTERN_RESULT` with a `pattern_error` and where. The first
//! two refuse a back-reference, as `find_basic` does (L1221).
//!
//! The compiler is Lane code, `compiler.lane`, which this pass adds to a
//! program that calls one of the four, rewriting each call into a call of
//! it: every engine runs the same code, so the VM and native code agree by
//! construction, as bounded fractions do (`fractions.rs`). It follows
//! `parse.rs` and `compile.rs` step for step, and the tests hold it to
//! them: the same program for every pattern, and the same refusal at the
//! same place. The library is written once for text and once for bytes
//! (a command line's words are bytes, LN-246); the argument's unit
//! chooses, as every value's name says its type (R1): a name, a view or a
//! field whose unit is `byte`, or `argument(k)`, takes the bytes version.
//!
//! A `compiled_pattern` comes only from these: the program inside is read
//! by the searches as it is, so a record literal of it, or an assignment
//! into one, is refused (L1226).

use crate::ast::*;
use crate::diag::Diagnostic;
use crate::span::Span;
use crate::walk::{self, VisitMut};

/// The file number of `compiler.lane`'s functions, so a stop inside one
/// says where it is.
pub const FILE: u16 = 0xFFF2;
/// The name `compiler.lane` is shown by.
pub const PATH: &str = "<run-time patterns>";
/// The compiler, with `@NAME@`, `@KIND@`, `@USED@` and `@CODE@` for the
/// text and bytes versions to fill.
pub const SOURCE: &str = include_str!("compiler.lane");

/// The records the compiler's parts give, besides the language's recipe.
const RECIPE: &str = "record pattern_interval_scan {
    least__count_i range 0 .. 256__count_i;
    most__count_i range -1__count_i .. 256__count_i;
    next__count_i range 0 .. 4_611_686_018_427_387_903__count_i;
    error__count_i range 0 .. 17__count_i;
}

record pattern_bracket_scan {
    low__bits64;
    high__bits64;
    next__count_i range 0 .. 4_611_686_018_427_387_903__count_i;
    error__count_i range 0 .. 17__count_i;
    error_at__count_i range 0 .. 4_611_686_018_427_387_903__count_i;
}

record pattern_element_scan {
    set__flag;
    code__count_i range 0 .. 127__count_i;
    low__bits64;
    high__bits64;
    next__count_i range 0 .. 4_611_686_018_427_387_903__count_i;
    error__count_i range 0 .. 17__count_i;
    error_at__count_i range 0 .. 4_611_686_018_427_387_903__count_i;
}
";

/// The functions a program calls: their names, whether their syntax is
/// basic, whether they allow a back-reference, and whether they ignore
/// case (LN-1838).
pub const COMPILERS: [(&str, bool, bool, bool); 8] = [
    ("compile_basic", true, false, false),
    ("compile_extended", false, false, false),
    ("compile_backtracking_basic", true, true, false),
    ("compile_backtracking_extended", false, true, false),
    ("compile_basic_ignoring_case", true, false, true),
    ("compile_extended_ignoring_case", false, false, true),
    ("compile_backtracking_basic_ignoring_case", true, true, true),
    (
        "compile_backtracking_extended_ignoring_case",
        false,
        true,
        true,
    ),
];

/// The record a pattern is compiled into.
pub const COMPILED: &str = "compiled_pattern";

/// The library for text (`bytes` false) or bytes.
pub fn source(bytes: bool) -> String {
    let (name, kind, used, code) = if bytes {
        ("bytes", "byte", "capacity", "to_count")
    } else {
        ("text", "text", "used", "character_code")
    };
    SOURCE
        .replace("@NAME@", name)
        .replace("@KIND@", kind)
        .replace("@USED@", used)
        .replace("@CODE@", code)
}

/// The shared part of the library (written once even when both versions
/// are used): everything before the first `@NAME@` function.
fn split(source: &str) -> (&str, &str) {
    let at = source
        .find("// The code of the pattern's character")
        .unwrap_or(0);
    source.split_at(at)
}

/// The compiler function a call is rewritten into.
pub fn compiler_name(bytes: bool) -> String {
    format!(
        "pattern_{}_compiled__pattern_result",
        if bytes { "bytes" } else { "text" }
    )
}

/// Whether an argument is bytes, by its unit: `word__byte`,
/// `words__byte[first .. last]`, `r.word__byte`, or `argument(k)`.
fn is_bytes(e: &Expr) -> bool {
    let unit_is_byte = |n: &Name| {
        let norm = n.norm.trim_end_matches("_n");
        norm.rsplit_once("__")
            .is_some_and(|(_, unit)| unit == "byte")
    };
    match &e.kind {
        ExprKind::Name(n) | ExprKind::Index { base: n, .. } => unit_is_byte(n),
        ExprKind::Field { field, .. } => unit_is_byte(field),
        ExprKind::Element { base, .. } | ExprKind::View { base, .. } => is_bytes(base),
        ExprKind::Call { callee, .. } => callee.norm == "argument" || unit_is_byte(callee),
        _ => false,
    }
}

/// Rewrites each compiler call, and notes which versions are used.
struct Rewrite {
    text: bool,
    bytes: bool,
    diags: Vec<Diagnostic>,
}

impl Rewrite {
    fn call(&mut self, e: &mut Expr) {
        let (name, mut args) = match &mut e.kind {
            ExprKind::Call { callee, args } => (callee.clone(), std::mem::take(args)),
            ExprKind::MethodCall {
                receiver,
                method,
                args,
            } if COMPILERS.iter().any(|c| c.0 == method.norm) => {
                let mut all = vec![(**receiver).clone()];
                all.append(args);
                (method.clone(), all)
            }
            _ => return,
        };
        let Some(&(_, basic, backtracking, folded)) = COMPILERS.iter().find(|c| c.0 == name.norm)
        else {
            if let ExprKind::Call { args: a, .. } = &mut e.kind {
                *a = args;
            }
            return;
        };
        if args.len() != 1 {
            self.diags.push(
                Diagnostic::error(
                    "L1225",
                    e.span,
                    format!(
                        "`{}` takes one pattern, and this call gives {}",
                        name.text,
                        args.len()
                    ),
                )
                .with_help(format!(
                    "give the pattern as text or bytes: `{}(argument(1__count_i))` gives a `pattern_result`",
                    name.text
                )),
            );
            args.truncate(1);
            if args.is_empty() {
                args.push(Expr::new(ExprKind::Str(String::new()), e.span));
            }
        }
        let bytes = is_bytes(&args[0]);
        if bytes {
            self.bytes = true;
        } else {
            self.text = true;
        }
        let span = e.span;
        args.push(Expr::new(ExprKind::Bool(basic), span));
        args.push(Expr::new(ExprKind::Bool(backtracking), span));
        args.push(Expr::new(ExprKind::Bool(folded), span));
        let callee_text = compiler_name(bytes);
        let callee = Name {
            norm: callee_text.to_ascii_lowercase(),
            text: callee_text,
            span: name.span,
            id: name.id,
        };
        e.kind = ExprKind::Call { callee, args };
    }
}

impl VisitMut for Rewrite {
    fn expr(&mut self, e: &mut Expr) {
        walk::walk_expr(self, e);
        self.call(e);
    }
}

/// Whether a name's unit is `compiled_pattern`.
fn names_compiled(n: &Name) -> bool {
    let norm = n.norm.trim_end_matches("_n");
    norm.rsplit_once("__")
        .is_some_and(|(_, unit)| unit == COMPILED)
}

/// Whether an assignment's target goes into a compiled pattern: a field,
/// or an element of one, of a value whose name says it is one.
fn into_compiled(target: &Expr) -> bool {
    let mut e = target;
    let mut inside = false;
    loop {
        match &e.kind {
            ExprKind::Field { base, field } => {
                if inside && names_compiled(field) {
                    return true;
                }
                inside = true;
                e = base;
            }
            ExprKind::Element { base, .. } => {
                inside = true;
                e = base;
            }
            ExprKind::Index { base, .. } | ExprKind::Name(base) => {
                return inside && names_compiled(base);
            }
            _ => return false,
        }
    }
}

/// Refuses what would make a compiled pattern other than by compiling.
struct Guard {
    diags: Vec<Diagnostic>,
}

impl Guard {
    fn refuse(&mut self, at: Span, what: &str) {
        self.diags.push(
            Diagnostic::error(
                "L1226",
                at,
                format!("{what}: a `compiled_pattern` is made only by compiling a pattern"),
            )
            .with_help(
                "the searches run the program inside a compiled pattern as it is, so only `compile_basic`, `compile_extended` and the backtracking versions make one; read its `groups__count_i` and `back_references__flag`, and copy it whole",
            ),
        );
    }
}

impl VisitMut for Guard {
    fn expr(&mut self, e: &mut Expr) {
        walk::walk_expr(self, e);
        if let ExprKind::RecordLit { ty, .. } = &e.kind {
            if ty.norm == COMPILED {
                self.refuse(e.span, "a record literal of `compiled_pattern`");
            }
        }
    }

    fn stmt(&mut self, s: &mut Stmt) {
        walk::walk_stmt(self, s);
        match &s.kind {
            StmtKind::Assign { target, .. } | StmtKind::AssignList { target, .. }
                if into_compiled(target) =>
            {
                self.refuse(target.span, "an assignment into a compiled pattern");
            }
            _ => {}
        }
    }
}

/// Rewrite each call of a pattern compiler into a call of the library,
/// add the library the program uses, and refuse a compiled pattern made
/// any other way (L1226).
pub fn add(program: &mut Program) -> Vec<Diagnostic> {
    let mut guard = Guard { diags: Vec::new() };
    walk::walk_items(&mut guard, &mut program.items);
    let mut r = Rewrite {
        text: false,
        bytes: false,
        diags: guard.diags,
    };
    walk::walk_items(&mut r, &mut program.items);
    if r.text || r.bytes {
        add_library(program);
    }
    r.diags
}

/// The whole library: the shared part, then the text and bytes versions.
pub fn full_source() -> String {
    let text = source(false);
    let bytes = source(true);
    let (shared, own_text) = split(&text);
    let (_, own_bytes) = split(&bytes);
    format!("{shared}{own_text}{own_bytes}")
}

/// The scan records and the library.
fn add_library(program: &mut Program) {
    let mut diags = Vec::new();
    let tokens = crate::lexer::lex_declarations(RECIPE, &mut diags, &mut Vec::new());
    let mut parser = crate::parser::Parser::new(&tokens);
    let mut items = parser.parse_recipe();
    for item in &mut items {
        if let Item::Record(r) = item {
            r.file = Some(PATH.to_string());
        }
    }
    let parsed = crate::parse_file(&full_source(), FILE);
    debug_assert!(
        diags.is_empty() && parsed.diags.is_empty(),
        "{diags:?} {:?}",
        parsed.diags
    );
    items.append(&mut program.items);
    items.extend(parsed.program.items);
    program.items = items;
}
