//! Diagnostics: stable error codes, human and JSON rendering, and the
//! `lane explain` registry.

use crate::span::Span;

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Severity {
    Error,
    Warning,
}

impl Severity {
    fn as_str(self) -> &'static str {
        match self {
            Severity::Error => "error",
            Severity::Warning => "warning",
        }
    }
}

#[derive(Debug, Clone)]
pub struct Diagnostic {
    pub code: &'static str,
    pub severity: Severity,
    pub message: String,
    pub span: Span,
    pub help: Option<String>,
}

impl Diagnostic {
    pub fn error(code: &'static str, span: Span, message: impl Into<String>) -> Self {
        Diagnostic {
            code,
            severity: Severity::Error,
            message: message.into(),
            span,
            help: None,
        }
    }

    pub fn warning(code: &'static str, span: Span, message: impl Into<String>) -> Self {
        Diagnostic {
            code,
            severity: Severity::Warning,
            message: message.into(),
            span,
            help: None,
        }
    }

    pub fn with_help(mut self, help: impl Into<String>) -> Self {
        self.help = Some(help.into());
        self
    }
}

/// Render one diagnostic for a terminal, with the offending source line.
pub fn render_human(d: &Diagnostic, file: &str, source: &str) -> String {
    let mut out = format!(
        "{}[{}]: {}\n  --> {}:{}:{}\n",
        d.severity.as_str(),
        d.code,
        d.message,
        file,
        d.span.line,
        d.span.col
    );
    if let Some(text) = source.lines().nth(d.span.line.saturating_sub(1) as usize) {
        let gutter = d.span.line.to_string();
        let pad = " ".repeat(gutter.len());
        let start = d.span.col.max(1) as usize;
        let width = if d.span.end_line == d.span.line && d.span.end_col > d.span.col {
            (d.span.end_col - d.span.col) as usize
        } else {
            1
        };
        out.push_str(&format!("{pad} |\n{gutter} | {text}\n{pad} | "));
        out.push_str(&" ".repeat(start - 1));
        out.push_str(&"^".repeat(width));
        out.push('\n');
    }
    if let Some(h) = &d.help {
        out.push_str(&format!("  = help: {h}\n"));
    }
    out.push_str(&format!("  = explain: lane explain {}\n", d.code));
    out
}

fn json_escape(s: &str) -> String {
    let mut out = String::with_capacity(s.len() + 2);
    for c in s.chars() {
        match c {
            '"' => out.push_str("\\\""),
            '\\' => out.push_str("\\\\"),
            '\n' => out.push_str("\\n"),
            '\r' => out.push_str("\\r"),
            '\t' => out.push_str("\\t"),
            c if (c as u32) < 0x20 => out.push_str(&format!("\\u{:04x}", c as u32)),
            c => out.push(c),
        }
    }
    out
}

/// Render diagnostics as a single JSON document (stable, machine-readable).
pub fn render_json(items: &[(String, Diagnostic)]) -> String {
    let mut out = String::from("{\"diagnostics\":[");
    for (i, (file, d)) in items.iter().enumerate() {
        if i > 0 {
            out.push(',');
        }
        out.push_str(&format!(
            "{{\"code\":\"{}\",\"severity\":\"{}\",\"message\":\"{}\",\"file\":\"{}\",\
             \"line\":{},\"column\":{},\"end_line\":{},\"end_column\":{},\"help\":{}}}",
            d.code,
            d.severity.as_str(),
            json_escape(&d.message),
            json_escape(file),
            d.span.line,
            d.span.col,
            d.span.end_line,
            d.span.end_col,
            match &d.help {
                Some(h) => format!("\"{}\"", json_escape(h)),
                None => "null".to_string(),
            }
        ));
    }
    out.push_str("]}");
    out
}

/// Registry for `lane explain`: (code, title, explanation).
pub const EXPLANATIONS: &[(&str, &str, &str)] = &[
    (
        "L0101",
        "Invalid character",
        "Lane source files are 7-bit ASCII. Characters outside ASCII (and most control \
      characters) are not allowed anywhere, including comments and strings.\n\
      Units such as degree or micro are spelled out in names (e.g. `__microsecond`) and \
      rendered as symbols by the editor.",
    ),
    (
        "L0102",
        "Unterminated string",
        "A string literal must close with `\"` on the same line.",
    ),
    (
        "L0103",
        "Invalid escape sequence",
        "Strings support only these escapes: \\\\  \\\"  \\n  \\t",
    ),
    (
        "L0104",
        "A lone `=` is not an operator",
        "Lane uses `:=` for assignment and `==` for equality (R19). A single `=` is always \
      an error, so C's `if (a = b)` bug cannot happen.\n\
      Fix: write `x := 5;` to assign or `x == 5` to compare.",
    ),
    (
        "L0105",
        "A lone `!` is not an operator",
        "Lane writes logical negation as `not`. `!` only appears in `!=`.",
    ),
    (
        "L0106",
        "Malformed number",
        "Numbers are written as digits, optionally followed by `.` and more digits \
      (e.g. `42`, `0.05`). Exponents and suffixes are not supported.",
    ),
    (
        "L0108",
        "Block comments are not supported",
        "Lane has only `//` line comments (R40). Block comments can be left unterminated \
      and swallow code, or nest confusingly. Start every comment line with `//`.",
    ),
    (
        "L0109",
        "Expected `:=`",
        "A lone `:` is not an operator. Assignment is written `:=`.",
    ),
    (
        "L0201",
        "Syntax error",
        "The parser expected something different at this point. The message names what was \
      expected.",
    ),
    (
        "L0202",
        "Unsupported construct in stage 0",
        "This construct is reserved for the language but the stage 0 bootstrap compiler does \
      not implement it yet.",
    ),
    (
        "L0208",
        "Use `procedure` for no result",
        "Lane follows Ada: a `function` returns exactly one value and takes only by-value \
      (`in`) parameters; a `procedure` returns nothing and may take `in out`/`out` \
      parameters. Write `procedure name(...)` instead of `function void name(...)`.",
    ),
    (
        "L0209",
        "Conditions belong to contexts",
        "Every conditional is a named context: `start context_name if condition { ... } \
      end context_name`. Choices add arms on the start line: \
      `start context_x if a { ... } else if b { ... } else { ... } end context_x`.",
    ),
    (
        "L0210",
        "Silent `else` needs a comment",
        "An `else` arm that does nothing but exit must explain why in a comment, e.g. \
      `// nothing to do: other characters are ignored`. This follows MISRA C Rule 15.7: \
      the final `else` contains an action or a comment saying why no action is taken.",
    ),
    (
        "L0211",
        "`else if` chain needs `else`",
        "A context whose arms include `else if` ends with an `else` arm (MISRA C Rule 15.7), \
      so the case where no condition holds is handled deliberately. A single `if` (including \
      a loop) needs no `else`: when its condition is false the context is skipped.",
    ),
    (
        "L0110",
        "No `*=` or `/=`",
        "Lane has `+=` and `-=` (statements only, with a single-term right side), but no `*=` \
      or `/=`: multiplication and division change scale and rounding, so write them out: \
      `x := x * 2;`.",
    ),
    (
        "L0114",
        "`+=` takes a single term",
        "`x += term;` and `x -= term;` are statements on their own (R51). The right side must \
      be one term (a name, number, call, or element) or parenthesized, so `x -= a - b;` must \
      be written `x -= (a - b);` and can't be misread as `x - a - b`.",
    ),
    (
        "L0215",
        "`.length` vs `.size()`",
        "`.length` (no parentheses) is a fixed capacity that never changes. `.size()` (with \
      parentheses) is how much is currently in use: the used length of padded text, or later \
      the number of items in a container.",
    ),
    (
        "L1015",
        "Negative shift amount",
        "Shift and rotation amounts are counts of bits, so they can't be negative. Every \
      non-negative amount is defined (R63): shifting by the width or more gives 0, and \
      rotating by n rotates by n mod width. (In C, shifting a 32-bit value by 32 is undefined \
      behaviour.)",
    ),
    (
        "L1017",
        "Bit width mismatch",
        "Bit patterns have an exact width (`__bits8/16/32/64`). Literals take the width of \
      where they are used and must fit; patterns of different widths can't be combined \
      without an explicit conversion.",
    ),
    (
        "L0116",
        "No `%` operator",
        "Lane writes the remainder as `a rem b` (sign of a, pairs with `/`, which truncates \
      toward zero) and the modulo as `a mod b` (sign of b, so `-7 mod 3` is 2). The `%` \
      suffix means wrapping on bit patterns (`+%`, `<<%`).",
    ),
    (
        "L0409",
        "Representation letter",
        "A number's name ends with a single letter after its unit saying how it is stored \
      (R70): `_i` whole number, `_q` fixed point (the Q format embedded engineers know), \
      `_r` bounded fraction (rational), `_f` floating point. Example: \
      `steps__count_i`, `altitude__feet_q`, `gear__ratio_r`, `drag__newtons_f`. Flags, \
      characters, text, and bit patterns (`__flag`, `__character`, `__text`, `__bits32`) are \
      not numbers and take no letter.",
    ),
    (
        "L0410",
        "Value named like a function",
        "A variable, constant, or parameter may not have the same name as a function, even \
      though the `( )` of a call would tell them apart (R73). Names ignore case, so \
      `STEP_X__COUNT_I` and `step_x__count_i` are the same name. Name the value after what \
      it holds.",
    ),
    (
        "L0411",
        "Array argument mismatch",
        "Array parameters say so (R75): `name[]` takes an array of any length (its length \
      travels with it, available as `name.length`), and `name[32]` takes exactly 32 \
      elements. A parameter without brackets takes a single value.",
    ),
    (
        "L0413",
        "Parameters take any length",
        "An array parameter is written `name[]`, never `name[32]` (R75): one way to declare       it. When a function needs a particular size, add a precondition such as       `requires name.length == 16;`.",
    ),
    (
        "L0412",
        "`for` needs an array",
        "`start context_each for item in array { ... }` visits each element of an array \
      (R76). `restart` moves to the next element and `leave` stops early. The current \
      position is `context_each.restarts()`.",
    ),
    (
        "L0905",
        "`restarts() <=` (warning)",
        "`.restarts()` starts at 0, so `context_x.restarts() < N` runs exactly N times and       `<= N` runs N + 1 times, a classic off-by-one. If N + 1 passes are intended, say so       with `< N + 1`.",
    ),
    (
        "L0407",
        "One name per function",
        "Functions no longer have a separate result name: write `function name__unit_i(...)` \
      instead of `function result__unit_i name(...)` (R66).",
    ),
    (
        "L0111",
        "Increment only as a statement",
        "`x++;` and `x--;` are statements on their own line. They can't appear inside an \
      expression or a call, and there is no prefix form (`++x`), so a line never both \
      changes and uses a variable.",
    ),
    (
        "L0212",
        "Keyword from another language",
        "Lane uses different words for some familiar constructs: loops and `if` are named \
      contexts (`start context_x if ... { } end context_x`), `break`/`continue` are \
      `leave`/`restart`, functions are `function`/`procedure`, and variables are declared \
      with `variable name__unit_i := value;`.",
    ),
    (
        "L0213",
        "Missing semicolon",
        "Every statement ends with `;`. The error points at the end of the line that needs it.",
    ),
    (
        "L0207",
        "`else` without `if`",
        "`else` must directly follow the closing brace of an `if` or `else if` branch.",
    ),
    (
        "L0301",
        "Mixed operators require parentheses",
        "Lane has no operator precedence (R14). An expression may chain only the same \
      associative operator (`a + b + c`, `a * b * c`, `p and q and r`). Anything else \
      must be parenthesized.\n\
      Fix: write `(a * b) / c` instead of `a * b / c`, and `(x > 0) and (y > 0)` instead \
      of `x > 0 and y > 0`.",
    ),
    (
        "L0302",
        "Operator cannot be chained",
        "Non-associative operators (`-`, `/`, comparisons) cannot be chained, because the \
      grouping changes the meaning.\n\
      Fix: write `(a - b) - c`, or use `and` to combine comparisons: \
      `(a < b) and (b < c)`.",
    ),
    (
        "L0401",
        "Context name must start with `context_`",
        "Every context name starts with the reserved prefix `context_` (R39), e.g. \
      `start context_scan_sensors {`.",
    ),
    (
        "L0402",
        "`context_` prefix is reserved",
        "Only contexts may use names beginning with `context_` (R39). Rename this item.",
    ),
    (
        "L0403",
        "Malformed name",
        "Names are snake_case words separated by single underscores, with at most one \
      double underscore `__` separating the unit: `left_wheel_speed__metres_per_second_i`. \
      Names may not start or end with `_` or contain `___`.",
    ),
    (
        "L0404",
        "Mismatched context end",
        "The name after `end` must match the name after `start`.",
    ),
    (
        "L0405",
        "Function and procedure names",
        "A function's name carries the unit of its result, and stands for that result in \
      `ensures` (R66): `function ground_speed__knots_i(airspeed__knots_i, wind__knots_i) {`. A \
      procedure returns nothing, so its name has no unit.",
    ),
    (
        "L0501",
        "Unknown context target",
        "`leave` and `restart` must name a context that encloses this statement within the \
      same function.",
    ),
    (
        "L0502",
        "Context can fall off its end",
        "Every path through a context must end in an explicit `leave` or `restart` (R7). \
      Falling off the end is not allowed.",
    ),
    (
        "L0503",
        "Branch can fall off its end",
        "Every arm of a context must end in `leave`, `restart`, or `return` (R7, R9).",
    ),
    (
        "L0504",
        "Function can fall off its end",
        "Every path through a function must end in `return` (explicitly, even for `void`).",
    ),
    (
        "L0506",
        "Missing return value",
        "A function with a result must return a value: `return <expression>;`.",
    ),
    (
        "L0507",
        "Void function returns a value",
        "A `void` function returns with a bare `return;`.",
    ),
    (
        "L0508",
        "Unreachable code",
        "Code after `leave`, `restart`, or `return` can never run. Dead code is a compile \
      error (DO-178C requires dead code to be removed from source).",
    ),
    (
        "L0601",
        "Array initializer size mismatch",
        "The number of items in an array initializer must equal the declared size (R42).",
    ),
    (
        "L0602",
        "Missing trailing comma",
        "Every item in an array initializer ends with a comma, including the last (R42).",
    ),
    (
        "L0603",
        "One item per line",
        "Array initializer items each go on their own line, with the closing brace on its \
      own line (R42). Fill forms such as `{ all 0 }` may stay on one line.",
    ),
    (
        "L0604",
        "Duplicate declaration",
        "This name is already declared in the same scope. Names are case-insensitive (R28), \
      so `Speed__knots_i` and `speed__knots_i` are the same name.",
    ),
    (
        "L0605",
        "Undeclared name",
        "This name is not declared in any enclosing scope.",
    ),
    (
        "L0606",
        "Assignment to a read-only value",
        "Constants and parameters cannot be assigned. Parameters are read-only copies; \
      declare a local variable to work on.",
    ),
    (
        "L0607",
        "Shadowing is not allowed",
        "A local declaration may not reuse a name from an enclosing scope, including global \
      names and parameters.",
    ),
    (
        "L0608",
        "Wrong kind of name",
        "A function was used as a value, or a value was called as a function.",
    ),
    (
        "L0609",
        "Wrong number of indices",
        "Index an array with one index per dimension, e.g. `grid__each_i[2][3]`.",
    ),
    (
        "L0611",
        "Procedure used as a value",
        "A procedure produces no value and can only be called as a statement.",
    ),
    (
        "L0612",
        "Result discarded",
        "A function's result must be used. Assign it or use it in an expression.",
    ),
    (
        "L0614",
        "Function writes global state",
        "Functions are free of side effects (R37). Only procedures may write module-level \
      variables.",
    ),
    (
        "L0615",
        "Array size must be constant",
        "Array sizes are compile-time constants (R5): an integer literal or a constant whose \
      value is an integer literal.",
    ),
    (
        "L0616",
        "Scalar initialized with a list",
        "Only arrays take `{ ... }` initializers.",
    ),
    (
        "L0617",
        "Array needs a list initializer",
        "Arrays are initialized with `{ ... }` listing every item, or a fill form \
      `{ all <value> }`.",
    ),
    (
        "L0618",
        "Wrong number of arguments",
        "A call must pass exactly one argument per declared parameter.",
    ),
    (
        "L0619",
        "Recursion is not allowed",
        "Functions and procedures may not call themselves, directly or through other calls \
      (R5: the stack must be statically bounded). Use a restartable context instead.",
    ),
    (
        "L0620",
        "Text longer than the array",
        "A text literal must fit in the character array it initializes. Shorter text is \
      padded with spaces (R21); longer text is never truncated silently.",
    ),
    (
        "L0621",
        "Not a writable place",
        "Assignment targets must be variables or array elements.",
    ),
    (
        "L0622",
        "Function calls a procedure",
        "Functions are free of side effects (R37), so they may not call procedures.",
    ),
    (
        "L0623",
        "No entry point",
        "There is no `main`: the build names where a program starts. Until manifests exist, \
      stage 0 takes it on the command line: `lane run file.lane --start solve` runs \
      `procedure solve(void)`.",
    ),
    (
        "L0701",
        "Not supported by the native back end yet",
        "`lane build` compiles a subset of what `lane run` runs. Native code needs each \
      value's machine type when compiling, so a value must keep one type, its name must \
      agree with it (`__flag`, `__character`, `__text`, `__bits32`, `_i`), arguments must \
      match their parameters' types, and array results need a size known when compiling. \
      Fixed point, fractions, and floats (`_q`, `_r`, `_f`) are not supported natively \
      yet. `lane run` still runs the program. See language/stage0/src/native/README.md.",
    ),
    (
        "L0624",
        "Parameters are passed by value",
        "Every parameter is a read-only copy (R37). A function returns one value (which may be \
      a record); a call never changes its arguments, so every change to a variable is \
      visible as an assignment: `grid := step(grid);`.",
    ),
    (
        "L1001",
        "Index out of bounds (run time)",
        "An array index was outside the array. The prover will rule this out at compile \
      time; stage 0 checks it while running.",
    ),
    (
        "L1002",
        "Division by zero (run time)",
        "The divisor was zero. The prover will rule this out at compile time.",
    ),
    (
        "L1005",
        "No guard true (run time)",
        "No branch condition was true and there is no `else` branch.",
    ),
    (
        "L1007",
        "Input too large (run time)",
        "The file has more characters than the array can hold. Declare a larger array.",
    ),
    (
        "L1008",
        "Cannot read file (run time)",
        "The file could not be read, or is not ASCII. Paths are relative to the program file \
      (for a program built with `lane build`, to the executable).",
    ),
    (
        "L1009",
        "Arithmetic overflow (run time)",
        "A result exceeded the stage 0 interpreter's 128-bit range (64-bit in a program \
      built with `lane build`). Range proofs will rule \
      this out at compile time.",
    ),
    (
        "L1010",
        "Type mismatch (run time)",
        "Stage 0 has no static types yet, so mismatched values (for example adding a \
      character to a number) are caught while running.",
    ),
    (
        "L1011",
        "Length mismatch (run time)",
        "Arrays and text must be the same length to compare or assign.",
    ),
    (
        "L1012",
        "Decimal numbers not supported yet",
        "The stage 0 interpreter handles whole numbers only. Fixed-point support comes with \
      recipe files.",
    ),
    (
        "L1013",
        "Precondition failed (run time)",
        "A `requires` condition was false when the function was called: the caller broke the \
      contract. The prover will check every call at compile time; stage 0 checks while \
      running.",
    ),
    (
        "L1014",
        "Postcondition failed (run time)",
        "An `ensures` condition was false when the function returned: the function broke its \
      promise. The prover will check this at compile time; stage 0 checks while running.",
    ),
    (
        "L0901",
        "Constant casing",
        "Constants are written in UPPER_SNAKE_CASE (R31). Names are case-insensitive, so this \
      is a style rule the formatter enforces.",
    ),
    (
        "L0902",
        "Name casing",
        "Variables, functions, and parameters are written in lower snake_case (R31).",
    ),
    (
        "L0904",
        "One statement per line",
        "Each statement goes on its own line (R13).",
    ),
];

pub fn explain(code: &str) -> Option<String> {
    let code_upper = code.to_ascii_uppercase();
    EXPLANATIONS
        .iter()
        .find(|(c, _, _)| *c == code_upper)
        .map(|(c, title, text)| format!("{c}: {title}\n\n{text}\n"))
}
