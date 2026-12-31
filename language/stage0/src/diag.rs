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
    /// The recipe file the problem is in; `None` for the program itself.
    pub file: Option<String>,
    /// Found while the program ran (a failed run-time check), not when
    /// checking: it decides `lane run`'s exit status (`exit`).
    pub run_time: bool,
}

impl Diagnostic {
    pub fn error(code: &'static str, span: Span, message: impl Into<String>) -> Self {
        Diagnostic {
            code,
            severity: Severity::Error,
            message: message.into(),
            span,
            help: None,
            file: None,
            run_time: false,
        }
    }

    pub fn warning(code: &'static str, span: Span, message: impl Into<String>) -> Self {
        Diagnostic {
            code,
            severity: Severity::Warning,
            message: message.into(),
            span,
            help: None,
            file: None,
            run_time: false,
        }
    }

    pub fn with_help(mut self, help: impl Into<String>) -> Self {
        self.help = Some(help.into());
        self
    }

    /// The same, found while the program ran.
    pub fn at_run_time(mut self) -> Self {
        self.run_time = true;
        self
    }

    /// A stop that is the outside world's failure, not the program's: a
    /// failed write to standard output (L1022). It is shown as nothing,
    /// and the program exits 1, on every engine, as GNU tools do (LN-166,
    /// LN-361).
    pub fn is_quiet(&self) -> bool {
        self.code == "L1022"
    }
}

/// L0718: a rounding method by its name from before the five methods
/// (R25): `round_down`, `round_up`, or `round_nearest`.
pub fn renamed_rounding(method: &crate::ast::Name) -> Diagnostic {
    let new = crate::ast::Rounding::renamed(&method.norm).map_or("", crate::ast::Rounding::method);
    Diagnostic::error(
        "L0718",
        method.span,
        format!("`{}` is now `{new}`", method.text),
    )
    .with_help(format!(
        "write `.{new}()`; the five rounding methods name their direction: `.round_toward_negative()`, `.round_toward_positive()`, `.round_toward_zero()`, `.round_away_from_zero()`, and `.round_nearest_even()` (R25)"
    ))
}

/// Render one diagnostic for a terminal, with the offending source line.
pub fn render_human(d: &Diagnostic, file: &str, source: &str) -> String {
    if d.is_quiet() {
        return String::new();
    }
    // A stop inside the functions a bounded fraction's operators become
    // (LN-066) shows their own source.
    let library = crate::regex::library::full_source();
    let (file, source) = if d.span.file == crate::fractions::FILE && d.file.is_none() {
        (crate::fractions::PATH, crate::fractions::SOURCE)
    } else if d.span.file == crate::regex::library::FILE && d.file.is_none() {
        (crate::regex::library::PATH, library.as_str())
    } else {
        (file, source)
    };
    // A diagnostic about the whole file (an unknown start, LN-1466) has
    // no line of its own: it names the file alone.
    let mut out = if d.span.line == 0 {
        format!(
            "{}[{}]: {}\n  --> {}\n",
            d.severity.as_str(),
            d.code,
            d.message,
            file
        )
    } else {
        format!(
            "{}[{}]: {}\n  --> {}:{}:{}\n",
            d.severity.as_str(),
            d.code,
            d.message,
            file,
            d.span.line,
            d.span.col
        )
    };
    let line = if d.span.line == 0 {
        None
    } else {
        source.lines().nth(d.span.line.saturating_sub(1) as usize)
    };
    if let Some(text) = line {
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

/// The exit statuses of `lane` itself (LN-358), from BSD's `sysexits.h`
/// where one fits, so a script can tell what went wrong, and so none is a
/// status a Lane program commonly sets for itself (0, 1, 2, as GNU tools
/// do). A program run by `lane run`, or built by `lane build`, exits with
/// the status it sets (R122), 0 by default, or `CHECK_FAILED`.
///
/// How others do it: GCC, Clang, rustc and javac exit 1 on a compile
/// error; a Rust panic exits 101, a Go panic 2, an uncaught Python
/// exception or Java exception 1, C's `abort` dies by SIGABRT (134 in a
/// shell). `go run` and `cargo run` fold the program's status into their
/// own. Lane keeps the three apart.
pub mod exit {
    /// The command line is wrong (`EX_USAGE`).
    pub const USAGE: u8 = 64;
    /// The program has compile errors: it was not run or built
    /// (`EX_DATAERR`: the input is incorrect).
    pub const COMPILE: u8 = 65;
    /// A source file can't be read (`EX_NOINPUT`).
    pub const NO_INPUT: u8 = 66;
    /// A run-time check failed (L10xx) on the VM or natively
    /// (`EX_SOFTWARE`: an internal software error).
    pub const CHECK_FAILED: u8 = 70;
    /// An output file can't be written (`EX_CANTCREAT`).
    pub const CANT_CREATE: u8 = 73;
    /// The compiler itself failed (a panic): as Rust's panics.
    pub const INTERNAL: u8 = 101;
    /// Standard output couldn't be written (L1022): the outside world's
    /// failure, so the program exits 1 quietly, as GNU tools do (LN-166).
    pub const WRITE_FAILED: u8 = 1;

    /// The status for a program that didn't finish: standard output
    /// failed, a run-time check failed, or it didn't start.
    pub fn of_failure(diags: &[super::Diagnostic]) -> u8 {
        if diags.iter().any(|d| d.run_time && d.is_quiet()) {
            WRITE_FAILED
        } else if diags.iter().any(|d| d.run_time) {
            CHECK_FAILED
        } else {
            COMPILE
        }
    }
}

/// Registry for `lane explain`: (code, title, explanation).
pub const EXPLANATIONS: &[(&str, &str, &str)] = &[
    (
        "L0270",
        "IR text that can't be read",
        "`lane run --ir` and `lane build --ir` read the Lane IR text that `lane ir` writes \
      (LN-1129). A line isn't in the form `lane ir` gives it: an opcode, a built-in, a \
      method, an error code or a type that doesn't exist, a number or a span that \
      isn't one, a table entry out of order (`failure#3` before `failure#2`), or text \
      that isn't Lane IR at all (its `ir 1` line gives the form's version). The \
      file must be ASCII text: PowerShell's `>` writes UTF-16, so write the IR with \
      `lane ir file.lane --main head -o file.ir`.",
    ),
    (
        "L0271",
        "IR that names what isn't there",
        "The Lane IR text reads, but something it names isn't there: a table entry past \
      its table (`path#9` of 4 paths), a slot past its function's slots, a function \
      called by a name no function has, a call with the wrong number of arguments, a \
      jump out of its function, code that isn't well-formed stack code (an \
      instruction takes more values than the ones before it give), functions whose \
      instructions don't follow one another, or a main procedure (`start`) that isn't \
      a procedure with no parameters. The IR is checked before any of it runs or is \
      compiled.",
    ),
    (
        "L0272",
        "IR text not as `lane ir` writes it",
        "The Lane IR text reads and names only what is there, but `lane ir` writes the \
      program it describes differently at the line shown: spaces, a note, an \
      instruction's operands (`%n`), its template, or a statement's comment. The IR \
      is read only in the one form `lane ir` writes (only `\\r\\n` line ends are \
      read as `\\n`), so a compiler that writes it (stage 1) is compared with \
      `lane ir` line by line, and printing a program read back gives the same text. \
      Write the IR again with the compiler, not by hand.",
    ),
    (
        "L0101",
        "Invalid character",
        "Lane source files are 7-bit ASCII. Characters outside ASCII (and most control \
      characters) are not allowed anywhere, including comments and strings.\n\
      Units such as degree or micro are spelled out in names (e.g. `__microseconds`) and \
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
        "Text and character literals support only these escapes: `\\\\` (a backslash), \
      `\\\"` (a quote), `\\n` (a line break, 10), `\\t` (a tab, 9), `\\r` (a carriage \
      return, 13), `\\a` (alert, 7), `\\b` (backspace, 8), `\\e` (escape, 27), `\\f` (form \
      feed, 12), and `\\v` (vertical tab, 11): the control characters C and the GNU tools \
      name (`\\e` is GCC's and Bash's; ISO C has none for 27). Each is one character, so \
      `\"\\r\"` is a character: `leave context_x if symbol__character == \"\\r\";` skips the \
      carriage return of a CRLF line break. There is no `\\x` escape: every other \
      character is written as itself, and a code with no escape comes from \
      `character_from_code(...)` with a named constant (R108).\n\
      Fix: write one of these, or `\\\\` for a backslash itself.",
    ),
    (
        "L0104",
        "A lone `=` is not an operator",
        "Lane uses `:=` for assignment and `==` for equality (R19). A single `=` is always \
      an error, so C's `if (a = b)` bug cannot happen.\n\
      Fix: write `x := y;` to assign or `x == y` to compare.",
    ),
    (
        "L0105",
        "A lone `!` is not an operator",
        "Lane writes logical negation as `not`. `!` only appears in `!=`.",
    ),
    (
        "L0106",
        "Malformed number",
        "Numbers are written as digits, optionally followed by `.` and more digits, with \
      `_` between groups of digits (L0107), and every number but 0 carries its name \
      after `__` (L0311): `42__count_i`, `0.05__volts_q`, `0.5__count_f`. A float (`_f`, \
      R59, R60) always shows its fractional part: `1.0__count_f`, never `1__count_f` \
      (L0312) or `1.__count_f`. Zero alone is bare, in each form: `0`, `0.0`, `0.0f`. A \
      float literal names the binary64 value nearest it (ties to even), so it must have \
      one: not too large (about 1.8 * 10^308 at most), and not so near zero that it \
      would become 0; in a unit whose floats are binary32 (LN-620) it names the binary32 \
      value nearest it, rounded once from its decimal, and must have one of those (about \
      3.4 * 10^38 at most). One that isn't exact in binary (`0.1__count_f`) is accepted, \
      and `lane floats` lists it with the float it names (LN-624). A float may have an \
      exponent after its fraction, its sign always written (LN-621): \
      `6.022e+23__count_f`, `1.0e-300__count_f`; `1.0e300__count_f` is this error, so a \
      lost `-` shows, and only a float has one (`1.0e+3__count_q` is this error). C, \
      Rust and Fortran write `6.022e23` with the sign optional; Ada writes `6.022E+23` \
      and allows `E23` too. A named float has no `f` (LN-1144; its form is L0312). A \
      whole number written in binary or hex and named (LN-994, LN-1144) is at most 2^255 \
      - 1 (`0x7FFF` and fifteen more groups of `FFFF`, LN-1576, LN-1940), as one in \
      decimal is: `constant TOO_BIG__COUNT_I := \
      0x8000_0000_0000_0000_0000_0000_0000_0000_0000_0000_0000_0000_0000_0000_0000_0000__count_i;` is this error. A whole number \
      written in decimal is at most 256 \
      bits (LN-1343, LN-1403, LN-1940): one beyond 64 bits is held in 128, one beyond 128 \
      in 256, as a range beyond them makes a value one (L0866), up to 2^255 - 1 \
      (`57_896_044_618_658_097_711_785_492_504_343_953_926_634_992_332_820_282_019_728_792_003_956_564_819_967`, \
      about 5.8 * 10^76), and 2^255 only straight after a `-`, the least whole number; \
      `constant BIG__COUNT_I := \
      1_000_000_000_000_000_000_000_000_000_000_000_000_000_000_000_000_000_000_000_000_000_000_000_000_000_000__count_i;` is this error when checking, never a stop \
      when the program runs. A larger quantity needs a larger unit, or a float.",
    ),
    (
        "L0107",
        "Digit grouping",
        "Long numbers group their digits with `_` so that a dropped or extra digit shows \
      (R105), and every number is grouped one way:\n\
      - a decimal number of four or more digits groups them by threes from the right: \
      `1_000`, `2_016`, `35_651_584`, `-9_223_372_036_854_775_808`; a fraction of four or \
      more digits groups them by threes from the point (`0.000_5`, `0.123_45`) (LN-1402);\n\
      - a decimal number, or a fraction, of three or fewer digits has no `_`: `999`, \
      `0.125`;\n\
      - a hex or binary number of more than four digits groups them by fours from the \
      right: `0xFFFF_FFFF`, `0b1010_0101`; one of four or fewer has no `_`: `0xFF`, \
      `0xFFFF`.\n\
      `_` goes only between digits. The message shows the number as it should be \
      written.",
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
        "A lone `:` is not an operator. Assignment is written `:=`. (A `:` is written only \
      between a dimension's name and its size or position, `grid__flag[x: 140__count_i][y: 140__count_i]`, R56.)",
    ),
    (
        "L0117",
        "Text over several lines",
        "A long text is written over several lines as adjacent literals, which are joined \
      when compiling, as in C (LN-343):\n\
      \x20   constant EXAMPLE__TEXT :=\n\
      \x20           \"line one\\n\"\n\
      \x20           \"line two\\n\";\n\
      Each part goes on its own line, in the layout of a continued line (R117), so two \
      literals on one line are an error: they are one literal. Holes work in every part \
      (`\"{x__count_i}\"`), each part holding its own holes whole. C and C++ join adjacent \
      literals the same way; Python does too, but also on one line; Rust and Java join \
      with `+` or `concat!`, and Rust's `\\` at a line's end drops the next line's \
      indentation, a second way to write the same text.",
    ),
    (
        "L0115",
        "A hole in text",
        "A text literal may hold holes: a name in braces, whose value is shown there \
      (LN-253): `write_output(\"Flew {distance__kilometres_i} km\\n\");`. A hole holds \
      a name (a variable, constant, or parameter), a field (`{car.speed__count_i}`), an \
      element (`{grid__character[first + k]}`), or a function's call \
      (`{total__count_i(xs__count_i)}`), and these of one another (LN-1240): inside its \
      brackets any expression goes, but no operator stands outside them and no text \
      literal inside the braces, so a value that needs one is computed into a constant \
      first. A brace itself is written twice: `{{` for `{` and `}}` for `}`.\n\
      This error is a hole with no closing `}`, an empty hole `{}`, an operator outside a \
      hole's brackets, or a lone `}`. Rust's `format!` holds names only; C#'s `$\"{xs[k]}\"` \
      holds any expression, and Python's f-strings and Swift's `\\(x)` do too.",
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
      not implement it yet. `compare` is written only on a context's start line: \
      `start context_x on compare(a, b) { above { ... } overlap { ... } below { ... } } end \
      context_x;` (R20, L0880).",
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
      end context_name;`. Choices add arms on the start line: \
      `start context_x if a { ... } else if b { ... } else { ... } end context_x;`.",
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
        "No compound assignment",
        "Lane has no `+=`, `-=`, `*=`, or `/=` (LN-316): a change is an assignment, written \
      out, `x := x + term;`, `x := x - (a - b);`, `x := x * FACTOR__COUNT_I;`. One way to \
      change a value, which shows what is read and what is written. C, Java, Python, Go, \
      and Rust have compound assignment; Ada and Fortran have none, and Ada writes \
      `X := X + 1;` as Lane does.",
    ),
    (
        "L0114",
        "Retired: `+=` took a single term",
        "`+=` and `-=` were removed (LN-316), and with them the rule that their right side \
      was one term. A change is an assignment, `x := x - (a - b);` (L0110).",
    ),
    (
        "L0215",
        "`.capacity()` and `.used()` take parentheses",
        "`.capacity()` is the fixed capacity, which never changes: an array's length, a \
      text's or a collection's capacity. `.used()` is how much is in use now: a text's \
      characters, or a collection's items. Both are written with parentheses, as methods \
      are (LN-006).",
    ),
    (
        "L0240",
        "`.length` is now `.capacity()`",
        "The fixed capacity was written `.length` before LN-006, and is now `.capacity()`: \
      `grid__count_i.capacity()`, `grid__flag.x.capacity()`, `line__text.capacity()`. Two \
      spellings that differed only by their parentheses (`.length` and `.size()`) were easy \
      to swap; the new words say what each one is. Compared: Ada has `'Length` and a bounded \
      string's `Max_Length`, Rust `len()` and `capacity()`, C++ `size()` and `capacity()`.",
    ),
    (
        "L0241",
        "`.size()` is now `.used()`",
        "How much is in use was written `.size()` before LN-006, and is now `.used()`: a \
      text's characters (`line__text.used()`) or a collection's items \
      (`todo__point_queue.used()`). An array is always full, so it has no `.used()`: its \
      length is `.capacity()`.",
    ),
    (
        "L0112",
        "A proof line goes on without `-- `",
        "A proof line (`-- requires`, `-- ensures`, `-- decreases`, `-- invariant`, \
      `-- recursion`, `-- derives`) ends at its `;`. When it is long it may go on over \
      several lines, and each line it goes on to starts with `-- ` too, so proof material \
      always reads apart from the code (LN-206): `-- requires (a__count_i + b__count_i)` then \
      `--         <= LIMIT__COUNT_I;`. The original SPARK marked every annotation line \
      `--#`; ACSL (Frama-C) puts annotations in `/*@ ... */` comments, which may span \
      lines with no mark. Lane marks every line, as SPARK did. Fix: start the line with \
      `-- `, or end the proof line with `;` on the line before.",
    ),
    (
        "L0217",
        "A contract without `-- `",
        "Contracts are proof lines (LN-206): `-- requires condition;` and `-- ensures \
      condition;` after a function's signature, before its `{`. The `-- ` sets proof \
      material apart from the code, as SPARK 2005's `--#` annotations did; SPARK 2014 and \
      Ada 2012 moved contracts into the code as aspects (`with Pre => ...`), and Eiffel \
      and Dafny write `require`/`requires` as plain clauses. Lane keeps them on lines of \
      their own that every compiler reads: they are not comments. Fix: put `-- ` before \
      `requires` or `ensures`, and before each line the contract goes on to.",
    ),
    (
        "L0218",
        "A proof line where none belongs",
        "Each proof line has its place (LN-206). After a signature, before `{`: `-- requires`, \
      `-- ensures`, `-- decreases` (a recursion's measure), `-- recursion <= N;`, and \
      `-- derives x from (a, b);`. First in a loop's block, before its declarations: \
      `-- decreases` and `-- invariant`. Right after a variable's declaration: \
      `-- invariant`, the variable's predicate (LN-546). A routine has one `-- decreases` \
      and one `-- recursion`. Anywhere else a proof line is refused, so a reader always \
      knows what a line is about from where it stands.",
    ),
    (
        "L0219",
        "An end takes a `;`",
        "A context ends with `end`, its name, and a `;`, as every statement does (R39, \
      LN-1515), as Ada writes `end loop;`: `start context_x { leave context_x; } end \
      context_x;`, and `} end loop_x;` after a loop's block. A function or procedure ends \
      the same way, `} end solve;` (LN-1653). A missing `;` is this error, reported once, \
      and the line is read as if it were there.",
    ),
    (
        "L0220",
        "A function or procedure ends `} end name;`",
        "Every function and procedure ends with `end`, its own name, and a `;` after its \
      last `}` (LN-1653), as a context does (R39): `function twice__count_i(x__count_i \
      range 0 .. 9__count_i) range 0 .. 18__count_i { return x__count_i * 2__count_i; } \
      end twice__count_i;`. So every block of Lane ends one way, and the end of a long \
      routine says which routine it ends; the compiler checks the name (L0404). A body \
      ending in a bare `}` is this error, reported at that `}` and read as if the end were \
      there. Ada ends a subprogram `end Twice;` and checks the name; C, Rust and Go end \
      with `}` alone. The VS Code extension writes the end when the routine's `{` is typed \
      (`lane.contexts.addEnd`). Fix: write `end name;` after the `}`.",
    ),
    (
        "L0221",
        "One bracket per dimension",
        "Each dimension of an array is written in its own bracket, with its name (R56, \
      LN-1656): declared `variable grid__count_i[y: 3__count_i][x: 3__count_i] range 0 .. \
      9__count_i := { all := 0 };`, an element `grid__count_i[y: first + 1__count_i][x: \
      first + 2__count_i]`, a row `grid__count_i[y: first + 1__count_i]` (a dimension an \
      index doesn't name is whole, R84), and a parameter `grid__count_i[y:][x:]`. Every \
      dimension in one bracket with commas, `[y: first, x: first]`, was the form before \
      LN-1656; it is this error, reported once, and read as if each `,` were `][`, so \
      nothing else is reported. One form means a row and an element read alike: the \
      bracket for `y` is the same whether `x` follows or not. Compared: C, Java and Rust \
      write `a[i][j]` and a row as `a[i]`; Ada, Fortran and NumPy write `a(i, j)` or \
      `a[i, j]`, where NumPy's `a[i]` is a row too and Fortran needs `a(i, :)`. Lane takes \
      C's brackets and keeps the names. Fix: write `][` for each `,`.",
    ),
    (
        "L0230",
        "A range is written `LOW .. HIGH`",
        "A whole number's or a fixed-point value's range is written with `..` between its \
      bounds, both included (LN-010): `variable floor__count_i range -10_000__count_i .. 10_000__count_i := \
      0;`, `range 0.0 .. 60.0 delta 0.001`. Views are written with the same `..` (L0231), \
      so a range has one spelling everywhere. The form before, `range 0 to 120__count_i`, used `to`, \
      which now belongs to `narrow(raw to dest)` alone (K9). Ada writes `range 0 .. 120__count_i` \
      too; Rust's `0..=120` includes its end only with `=`, and Pascal writes `0..120`. \
      Fix: write `..` for `to`.",
    ),
    (
        "L0231",
        "A view is written `[start .. end]`",
        "A view (R84) and a run of bits in an encoding (R23) are written from their first \
      position to their last, both included and both counted from an anchor (R99, \
      LN-010): `line__text[first + 6__count_i .. first + 12__count_i]` is 7 characters, `line__text[first + \
      6__count_i .. last]` runs to the end, and `bits[first + 3 .. first + 14]` is 12 bits. A view \
      of `n` from `first + i` ends at `first + i + n - 1__count_i`; an empty one ends one before \
      it starts. The form before, `[first + 6__count_i for 7__count_i]` and `[first + 6__count_i for all]`, wrote a \
      length after `for`. The help gives the end to write. Ada slices are `S (7 .. 13)`, \
      the end included; Rust's `&s[6..13]` leaves it out; Python's `s[6:13]` too.",
    ),
    (
        "L0232",
        "A view's end before its start",
        "A view's end is its last position, included (LN-010), so a view of one element \
      ends where it starts, `x[first + i .. first + i]`, and an empty view ends one before \
      it starts, `x[first + i .. first + i - 1__count_i]`. \
      An end further back than that, known when compiling, is this error; one known only \
      when the program runs stops it (L1001). Fix: write the end from the same anchor as \
      the start, at or after one before it.",
    ),
    (
        "L0233",
        "A fill is written `{ all := value }`",
        "A fill gives every element of an array one value: `variable grid__flag[x: 140__count_i][y: \
      140__count_i] := { all := false };`, and `grid__flag := { all := false };` refills it (R113). \
      `all` is a key, like a choice member in `{ NORTH__HEADING := 1__count_i, ... }` (R102), so a \
      fill is written as a keyed list with one key (LN-482). The form before, `{ all false \
      }`, had no `:=`. Ada writes `(others => False)`; C fills with `{0}` or `memset`; Rust \
      with `[false; 140]`. Fix: write `:=` after `all`.",
    ),
    (
        "L0234",
        "`all` comes first, and alone has no comma",
        "In an array indexed by a choice, a list may start with `all := value,` and then name \
      only the members that differ, one per line (LN-482): `{ all := 0, NORTH__HEADING := \
      5__count_i, }` gives every member 0 but `NORTH__HEADING`. `all` comes first, so the default \
      reads before the exceptions; a member named twice is L0828. A fill with nothing after \
      it is written without a comma, `{ all := 0 }`, so each array has one spelling. Ada's \
      aggregates put `others` last, `(North => 5, others => 0)`; Lane puts it first, as \
      the owner chose. Fix: move `all := value,` to the first line, or drop the comma of a \
      fill alone.",
    ),
    (
        "L0235",
        "An encoding names its type first",
        "An encoding gives a choice's or a record's values at a boundary, in a recipe, the \
      type first and then the boundary (K5): `encoding head_status exit_code { \
      SUCCESS__HEAD_STATUS := 0, FAILED__HEAD_STATUS := 1, }`, and a record's bit layout \
      `encoding wheel_speed chassis_can { ... }`. The order before K5, `encoding \
      exit_code of head_status`, gave `of` a second meaning beside `reading of`, and each \
      keyword has one meaning (R27). Ada names the type first too, `for Head_Status use \
      (...)`; C and Rust number the enum itself. Fix: swap the two names and leave out \
      `of`.",
    ),
    (
        "L0250",
        "A whole number is written in a hole",
        "`write_output` and `write_error` write bytes, text and characters; a whole number \
      is written in a hole, `write_output(\"{count__count_i}\");`, so every number is \
      written one way, with any text around it in the same call (LN-292). A hole holds \
      a name, a field, an element, or a call (LN-1240): `write_output(\"{total__count_i(xs__count_i)}\\n\");`. \
      A number computed with an operator is named first (L0115): `constant \
      NEXT__COUNT_I := count__count_i + 1__count_i;`, then `write_output(\"{NEXT__COUNT_I}\\n\");`. \
      C's `printf(\"%d\", n)` and Rust's `print!(\"{n}\")` also format a number through \
      text; Ada's `Put` of an `Integer` is the form dropped. Fix: write the number in a \
      hole, as the help shows.",
    ),
    (
        "L0251",
        "Only a choice is `ordered`",
        "`ordered` goes before `choice` in a recipe or a `.liner` spec: `ordered choice \
      run_status { SUCCESS__RUN_STATUS, FAILURE__RUN_STATUS, }` gives the choice's members \
      `<`, `<=`, `>`, `>=`, `minimum` and `maximum`, by the order they are listed (LN-300). \
      A choice without it compares only with `==` and `!=` (L0810), so an order is used only \
      where it was declared on purpose, as Rust orders an enum only where it derives \
      `PartialOrd`. A record's fields have no one order to compare by. Fix: leave out \
      `ordered`, or compare the fields one at a time.",
    ),
    (
        "L0260",
        "A renamed import",
        "An imported function, procedure, or constant may take a new name in the importing \
      file with `as` on its `use` line (R119, LN-668): `use local common::parsing { \
      line_length__count_i as width__count_i };`. The new name is its only name in the file, \
      so the old one may name something else there. A new name renames only the part \
      before `__`: the unit after it is the item's, so `width__metres_i` for a `count_i` item \
      is this error, since a reader must see each value's unit (R3). It keeps the kind of \
      name too, a constant's capitals and a routine's lower case, and it renames something \
      (`x as x` is this error). A type is not renamed: its name is part of every value's \
      name (`span__text_span`), every routine that gives one, and every member of a choice, \
      so a new name would rename all of those (LN-1340); import it by its own name. Rust \
      (`use a::b as c;`) and Python (`from a import b as c`) rename any item; Ada renames \
      with a declaration (`function C renames A.B;`).",
    ),
    (
        "L0242",
        "An array has no `.used()`",
        "`.used()` is how much is in use: a text's characters, or a collection's items \
      (LN-006). An array is fully initialized and always full, so its length is \
      `.capacity()`, and a character array is an array like any other (LN-195). Fix: \
      write `.capacity()`, or declare text (`name__text[80__count_i]`) if it holds fewer characters \
      than its capacity.",
    ),
    (
        "L0243",
        "Text has one size",
        "Text's one size, in brackets, is its capacity: `line__text[80__count_i]` (LN-231). Two \
      sizes would read two ways, as an array of texts or as a grid of characters, so \
      neither is written that way. An array of texts names a text type from a recipe \
      (`type room_name is text[80__count_i];`, then `rooms__room_name[100__count_i]`), so each text's \
      capacity is declared once; a grid of characters is a character array with named \
      dimensions (`keypad__character[row: 5__count_i][column: 5__count_i]`). Compared: Ada declares the \
      bounded string type first and an array of it after, as Lane does; C writes `char \
      names[100][80]`, which is either.",
    ),
    (
        "L0244",
        "A literal fills a character array only at its exact length",
        "A character array (`row__character[5__count_i]`) is a plain array, fully initialized, and \
      none of its characters is padding (LN-195), so a literal fills it only when it has \
      exactly as many characters: `variable row__character[5__count_i] := \"12345\";`. A shorter \
      literal is not padded, since a space is a character like any other. Fix: write \
      every character, fill it with one (`{ all := \" \" }`), or declare text \
      (`row__text[5__count_i]`), which holds up to 5 characters and knows how many it holds.",
    ),
    (
        "L0245",
        "Text isn't filled",
        "Text holds the characters it is given, and knows how many (LN-195): it starts \
      from text, empty (`variable line__text[80__count_i] := \"\";`) or from a literal or another \
      text. A fill, `{ all := \" \" }`, made padded text before LN-195 and would now make \
      80 spaces of data. Fix: start it from `\"\"`; for a row of characters that are all \
      data, declare a character array (`row__character[80__count_i] := { all := \" \" }`).",
    ),
    (
        "L0246",
        "`.used()` is not an anchor",
        "While text was padded, `x.size()` was a third anchor of a position (R99), the \
      end of the used part. Positions in text are now only inside the used part, and \
      `last` is its last character (LN-231), so the anchor is retired: `x[x.used() - 1]` \
      is `x[last]`. The anchors are `first` and `last`, plus or minus a count.",
    ),
    (
        "L0247",
        "A character array is not text",
        "Text and character arrays are two types (LN-195, LN-230): text has a capacity and \
      a length, a character array only its characters. Text is built with holes \
      (LN-234), so a character array becomes text through one: `line__text := \
      \"{row__character}\";`. The other way needs no word: text is stored in a character \
      array of its length, and passed to a `name__character[]` parameter, as its \
      characters. Compared: Ada converts with `To_String` and `To_Bounded_String`, Rust \
      with `String::from_utf8`; Lane's hole is the one way to build text.",
    ),
    (
        "L0249",
        "A context has one method, `.restarts()`",
        "A context's name (`loop_walk`, `context_find`) is not a value, so it has no fields \
      and one method: `.restarts()`, the number of times the context has restarted so far, \
      from 0 on its first pass (R39). `loop_walk.repeats()` or `loop_walk.count()` is \
      this error, and its help writes `loop_walk.restarts()`. Compared: C, Rust and Ada \
      have no count of a loop's passes; a Lane loop counts them itself, so no counter \
      variable is needed. Example: `write_output(\"{loop_walk.restarts()}\");` prints 0, \
      1, 2, ... on each pass.",
    ),
    (
        "L0291",
        "A scenario runs back in time (run time)",
        "A test program's scenario drives the system in logical time (LN-1265): \
      `run_until(t);` runs every instant from the run's time to just before `t`, and the \
      scenario then acts at `t`. Time never goes back, so a `t` before the run's time stops \
      the run: what the system did before it can't be undone. A scenario reads in time \
      order, as a test of a real system runs.\n\
      Fix: write the scenario's steps in time order, each `run_until` at or after the last \
      (`release_time()` gives the run's time).",
    ),
    (
        "L0290",
        "Two parts of a program's system with one name in `task_part`",
        "A program with tasks gets a choice, `task_part`, made from its bakery (LN-1301): one \
      member for each task, interrupt, and health step, by its name (`idle_control` is \
      `IDLE_CONTROL__TASK_PART`), and one for each channel, by the description before its \
      `__` (`faults__fault_event_channel` is `FAULTS__TASK_PART`). A `task_fault` names its \
      source by it, and a test program's scenario names an interrupt to raise or a task to \
      overrun by it, so each part needs a member of its own: a task named like a channel's \
      description, two channels with one description, or a task's name with `__` in it \
      would not have one. The members are sorted, so the bakery's order changes nothing.\n\
      Fix: rename the task or the channel.",
    ),
    (
        "L0280",
        "Only a choice's own module encodes it",
        "A `.liner` may hold the encoding of a choice it declares (LN-1161): `choice verdict { \
      PASSED__VERDICT, FAILED__VERDICT, }` and `encoding verdict exit_code { PASSED__VERDICT := 0, \
      FAILED__VERDICT := 1, }` side by side in `common/answers.liner`. The encoding comes with the \
      choice: a program that lists `verdict` in its `use` line gets both, and one that doesn't gets \
      neither, so no recipe has to name a choice some of its programs don't import. A choice declared \
      in a `.liner` is encoded only there, never by an importer's recipe, so every program that uses \
      it gets the same codes; and a `.liner` encodes only the choices it declares. A record's bit \
      encoding stays in a recipe. Ada puts a representation clause in the package spec beside its \
      type, and Rust's `#[repr]` sits on the enum: both travel with the type, as this does. Fix: move \
      the encoding into the `.liner` that declares the choice, or declare the choice where it is \
      encoded.",
    ),
    (
        "L0216",
        "Trailing comma in parameters or arguments",
        "Parameters and arguments are separated by commas and end at `)`: `f(a, b)`, never \
      `f(a, b,)` (LN-394), as a `use` list's items are, so each call and each signature has \
      one spelling. Members and items that stand one per line (choices, outcomes, record \
      literals, list initializers) end each with a comma instead (L0602). Go, Rust, Python, \
      and JavaScript allow the trailing comma in calls, for one-per-line argument lists; C, \
      Java, and Ada forbid it. Lane keeps arguments on one line or breaks them where R117 \
      says, so it takes the stricter rule. Fix: remove the comma before `)`.",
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
        "L0120",
        "Nested too deeply",
        "A program may nest at most 256 levels deep (LN-351): each pair of parentheses or \
      brackets, each call's arguments, each step of `a.f.g` or `x[i]`, each list literal, \
      and each block of a context or function is a level. A chain of one operator, \
      `a + b + c + ...`, is one level however long (LN-474); its operators are bounded on \
      their own (L0121). The limit bounds how deeply every pass of the compiler recurses, \
      so no program can make it run out of stack, and gives the self-hosted compiler, \
      which has no recursion (R5), a fixed size for its work stacks. C11 requires \
      compilers to accept at least 63 levels of parentheses and 127 of blocks; C++ \
      recommends 256; Clang stops at 256 brackets. A project may change the limit in its \
      bakery, `limits {` with `nesting: 64,` (LN-525), from 1 to 4096; more than 256 is \
      for generated code.\n\
      Fix: give an inner part its own name (a local constant or variable), or move a \
      deeply nested block into a procedure.",
    ),
    (
        "L0121",
        "Expression too long",
        "An expression may be at most 10,000 operators deep when every operator of a chain \
      counts (LN-474). A chain of one operator, `a + b + c + ...`, is flat for nesting \
      (L0120), so a generated sum of a thousand terms is accepted, but the compiler holds \
      it as a tree leaning left, one level per operator, and its passes recurse into it; \
      the operators of the chains inside its operands add to it. C sets no limit on an \
      expression's length, and compilers that recurse into such a tree (javac, CPython) \
      can run out of stack on a long enough one; Go reads a chain in a loop, as Lane does. \
      A project may change the limit in its bakery, `limits {` with `operators: 20_000,` \
      (LN-582), from 1 to 100_000, for generated code.\n\
      Fix: split the chain into named partial results (local constants), each a chain of \
      its own, and add them up.",
    ),
    (
        "L0116",
        "No `%` operator",
        "Lane writes the remainder as `a rem b` (sign of a: what `(a / b).round_toward_zero()` \
      leaves) and the modulo as `a mod b` (sign of b, so `-7 mod 3` is 2: what \
      `(a / b).round_toward_negative()` leaves when b is positive). The `%` suffix means \
      wrapping on bit patterns (`+%`, `<<%`).",
    ),
    (
        "L0409",
        "Representation letter",
        "A number's name ends with a single letter after its unit saying how it is stored \
      (R70): `_i` whole number, `_q` fixed point (the Q format embedded engineers know), \
      `_r` bounded fraction (LN-066), `_f` floating point. Example: \
      `steps__count_i`, `altitude__feet_q`, `gear__ratio_r`, `drag__newtons_f`. A value of a record, \
      choice, outcome, or text type has the type as its unit and no letter \
      (`here__point`), and the type is declared in a recipe or imported from a `.liner` \
      (`use local common::parsing { text_span };`); a name whose unit is neither is this \
      error. Flags, characters, text, and bit patterns (`__flag`, `__character`, \
      `__text`, `__bits32`) are not numbers and take no letter. A value that may be \
      missing (R82) ends in one more part, `_n`, always last: `best__position_i_n`, \
      `found__flag_n`; on an array it marks the elements \
      (`signals__count_i_n[729__count_i]`). The older spelling with `n` before the \
      letter (`best__position_ni`) is refused, and the help gives the new name (LN-005).",
    ),
    (
        "L0410",
        "Value named like a function",
        "A variable, constant, or parameter may not have the same name as a function, even \
      though the `( )` of a call would tell them apart (R73). Names ignore case, so \
      `STEP_X__COUNT_I` and `step_x__count_i` are the same name. Name the value after what \
      it holds. Until it is renamed, the value is not declared, and its uses (which would \
      find the function) are not reported again.",
    ),
    (
        "L0411",
        "Array argument mismatch",
        "Array parameters say so (R75): `name[]` takes an array of any length (its length \
      travels with it, available as `name.capacity()`), and its size is never written \
      (`name[32]` is L0413): a routine that needs one states it, `-- requires \
      name.capacity() == 32__count_i;`. A parameter without brackets takes a single \
      value. One exception, as when storing (R21): a single character (`\"Y\"`, \
      `line__text[first + at__count_i]`) passed to a text parameter (`name__text[]`, \
      `name__character[]`, or a named text type) is a text of one.",
    ),
    (
        "L0414",
        "A context's name used twice in one routine",
        "Every context in a function or procedure has its own name (R39, LN-1527), even \
      when the two don't nest, so `leave context_x;`, `restart loop_x;` and `end \
      context_x;` each name one place, and a search for the name finds it. Two contexts \
      in a row both named `context_read` are this error: name each after what it does, \
      `context_read_rows` and `context_read_columns`. A context inside another of the \
      same name is L0607.",
    ),
    (
        "L0413",
        "Parameters take any length",
        "An array parameter is written `name[]`, never `name[32]` (R75): one way to declare \
      it. When a function needs a particular size, add a precondition such as `-- \
      requires name.capacity() == 16__count_i;`.",
    ),
    (
        "L0412",
        "`for` needs an array or a collection",
        "`start loop_each for item in array { ... }` visits each element of an array \
      (R76), or each item of a collection (R92): a queue oldest first, a set in sorted \
      order, and a map's keys in sorted order. `restart` moves to the next item and \
      `leave` stops early. The current position is `loop_each.restarts()`. The items \
      are copied when the context starts, so changing the collection inside doesn't \
      change what is visited.",
    ),
    (
        "L0905",
        "`restarts() <=` (warning)",
        "`.restarts()` starts at 0, so `loop_x.restarts() < N` runs exactly N times and \
      `<= N` runs N + 1 times, a classic off-by-one. If N + 1 passes are intended, say so \
      with `< N + 1`.",
    ),
    (
        "L0907",
        "Counting back from the end by hand (warning)",
        "`x[first + x.capacity() - 1__count_i]` and `x[first + x.capacity() - k]` count back from the \
      end by hand, naming the array twice; a different array, or `.used()` for `.capacity()`, \
      is an easy slip. Write `x[last]` and `x[last - k + 1__count_i]` instead (R99): `last` is \
      the last position of exactly what is indexed. (Without `first +`, `x[x.capacity() - k]` \
      isn't anchored at all, which is L0827, with the same fix.)",
    ),
    (
        "L0927",
        "A loop that is one array operation (warning)",
        "A counted loop whose body stores each element of an array from the elements of \
      arrays at the same position, single values, and the operators that work on arrays \
      is one array operation (LN-590, LN-597): `start loop_add if loop_add.restarts() < \
      N__COUNT_I { c__count_i[first + loop_add.restarts()] := a__count_i[first + \
      loop_add.restarts()] + 1__count_i; restart loop_add; } end loop_add;` is \
      `c__count_i[first .. first + N__COUNT_I - 1__count_i] := a__count_i[first .. \
      first + N__COUNT_I - 1__count_i] + 1__count_i;`. The array form has no counter, \
      no bound to prove, and one statement to cover. A warning, never an error, on in \
      every build; it flags only loops whose array form gives the same results (no early \
      exit, no condition on an element, no element read at another position, the counter \
      used only as a position), so there is nothing to silence. A loop with a condition, \
      a call, an early exit, or a dependence between elements stays a loop. Loops \
      counted by a variable (`i := i + 1__count_i;`) are not read yet (LN-683).\n\
      Fix: write the replacement the help gives.",
    ),
    (
        "L0928",
        "A loop that is one reduction (warning)",
        "A loop over an array whose body only adds each element to a total, counts the \
      elements equal to a value, keeps the largest or the smallest, or folds flags with \
      `and` or `or`, is one reduction (LN-592, LN-598): `start loop_rows for row__flag \
      in grid__flag { start loop_cells for cell__flag in row__flag { ... } ... }` that \
      counts the lit cells is `lit__count_i := lit__count_i + grid__flag.count_of(true);`. \
      The reduction's range is worked out from the declarations, where the loop's total \
      needs a bound for each pass (R98). A warning, never an error (LN-597); a loop that \
      leaves early (a search) is not flagged, since stopping at the first match is the \
      point. A minimum or maximum of an array whose length may be 0 is null (LN-593).\n\
      Fix: write the replacement the help gives.",
    ),
    (
        "L0407",
        "One name per function",
        "Functions no longer have a separate result name: write `function name__unit_i(...)` \
      instead of `function result__unit_i name(...)` (R66).",
    ),
    (
        "L0111",
        "No `++` or `--`",
        "Lane has no `++` or `--`, in any position (LN-316): a change is an assignment, \
      `x := x + 1__count_i;` and `x := x - 1__count_i;`. One way to write each thing: `x++`, `x += 1`, and \
      `x := x + 1__count_i` were three spellings of one change, and the `1` of `++` hid which unit \
      it adds (LN-317). C, Java, and JavaScript have `++` and `--`; Python, Rust, Swift \
      (since 3), Ada, and Go's expressions have none (Go keeps `x++` as a statement).",
    ),
    (
        "L0212",
        "Keyword from another language",
        "Lane uses different words for some familiar constructs: loops and `if` are named \
      contexts (`start context_x if ... { } end context_x;`), `break`/`continue` are \
      `leave`/`restart`, functions are `function`/`procedure`, and variables are \
      declared with `variable`, the type and unit in the name: `variable total__count_i \
      range ? := 0;`. A start line takes `if`, `for` or `on`: `start loop_x while c {` \
      is `start loop_x if c {` with `restart loop_x;` ending the body (LN-1643), and a \
      jump named another language's way (`repeat loop_x;`, `continue loop_x;`, `break \
      loop_x;`) gets the help with Lane's word and the context's name (LN-1645).",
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
        "L0300",
        "A module path is joined with `::`",
        "A `use` line names its module by its path, the names joined by `::` (R26, LN-006): \
      `use local common::parsing { line_length__count_i };` reads `common/parsing.lane` \
      and `common/parsing.liner`, and `use lib geodesy::distance { ... }` the module \
      `distance` of the dependency `geodesy`. The bakery writes a program's path the same \
      way (`program tools::compare_routes`), and the two colons are written with no space \
      between them. `.` stays for fields and methods, so a path never reads like a field \
      (`common.parsing` was the earlier spelling). Rust writes `use common::parsing`, C++ \
      `common::parsing`; Ada writes `with Common.Parsing`, where `.` also selects fields.\n\
      Fix: write `use local common::parsing { ... };` for `use local common::parsing { ... };`; \
      the help gives the whole line's path.",
    ),
    (
        "L0301",
        "Mixed operators require parentheses",
        "Lane has no operator precedence (R14). An expression may chain one associative \
      operator (`a + b + c`, `a * b * c`, `p and q and r`), or `+` and `-` in any mix, \
      which reads left to right (LN-1655): `a + b - c`, and `a - b - c` is `(a - b) - c`, \
      so `x[first + w - 1__count_i]` needs no parentheses. Every other mix is \
      parenthesized, since `a + b * c` reads one way in C and another in Smalltalk. \
      `not` has no binding order either (LN-007): an operand that starts with `not` takes \
      parentheses in a chain of `and` or `or`, since `not p and q` could mean `(not p) \
      and q` or `not (p and q)`. Beside `xor` it needs none: both readings are the same.\n\
      Fix: write `(a * b) / c` instead of `a * b / c`, `a + (b * c)` instead of `a + b * \
      c`, `(x > 0) and (y > 0)` instead of `x > 0 and y > 0`, and `(not p) and q` \
      instead of `not p and q`. The help writes both groupings from the line.",
    ),
    (
        "L0302",
        "Operator cannot be chained",
        "Operators whose grouping changes the value (`/`, `rem`, `mod`, `-%`, the shifts, \
      comparisons) cannot be chained: `a / b / c` could be `(a / b) / c` or `a / (b / \
      c)`. `-` is not one of them: a chain of `+` and `-` reads left to right (LN-1655), \
      `a - b - c` being `(a - b) - c`.\n\
      Fix: write `(a / b) / c` or `a / (b / c)`, whichever is meant, or use `and` to \
      combine comparisons: `(a < b) and (b < c)`.",
    ),
    (
        "L0303",
        "A fixed-point value needs its delta, and only it takes one",
        "A fixed-point (`_q`) value is a stored whole number times its delta, the step \
      between its values (LN-108), so every `_q` declaration states it: after the range \
      (`variable speed__metres_per_second_q range 0.0 .. 60.0__metres_per_second_q delta \
      0.001 := 0;`), or after a constant's name (`constant GAIN__COUNT_Q delta 1/256 := \
      1.5__count_q;`), on parameters, results, record fields, and payloads too. Nothing \
      else has a delta.\n\
      Fix: add `delta 0.01` (or the step you need) to the `_q` declaration, or remove \
      the delta from a value that isn't fixed point.",
    ),
    (
        "L0304",
        "Not a delta",
        "A delta is 1/N for a whole number N from 2 to 10^18 whose only prime factors are \
      2 and 5, written as a decimal (`0.01`, `0.05`, `0.25`) or a fraction (`1/256`). \
      Decimal steps suit values people write in decimals (sensor scalings, money); \
      binary steps make a rescale a shift (DSP code, hardware). Both have an exact, \
      finite decimal, so every value shows exactly. `0.3` (not 1/N) and `1/3` (no \
      exact decimal) are not deltas.\n\
      Fix: write a step of the form 1/N, such as `0.01` or `1/1_024`.",
    ),
    (
        "L0305",
        "A literal that isn't a multiple of its delta",
        "A number written where a fixed-point value is named (a constant's value, a range's \
      bounds) becomes a whole number of steps of the delta (LN-108), so it must be a \
      multiple of the delta and fit 128 bits (LN-1573): at delta 0.01, `120.5` is 12_050 steps, \
      and `0.125` has no exact step. A fixed-point range's bound is a number or a \
      fixed-point constant of the same delta. A decimal number is always fixed point: \
      one stored where a whole number goes, or where nothing gives it a delta, is an \
      error too.\n\
      Fix: write the number with at most the delta's places, or choose a finer delta; \
      write whole numbers where whole numbers go.",
    ),
    (
        "L0306",
        "Two deltas in one operation",
        "`+`, `-`, comparisons, `minimum`, `maximum`, `compare`, `rem`, and `mod` need one \
      unit and one delta on both sides (LN-108): as with units (R25), nothing converts \
      inside an operation, so each change of delta, and its rounding, is written where a \
      value is stored. A fixed-point value and a whole number of one unit are two \
      deltas as well.\n\
      Fix: store one side first where its delta is the other's \
      (`variable fine__volts_q range ? delta 0.001 := coarse__volts_q;`, with a rounding \
      method if the delta grows), or make a whole number fixed point with `to_fixed(n)`.",
    ),
    (
        "L0307",
        "A loop is named `loop_`",
        "A context that loops is named `loop_`, and any other `context_` (R39, LN-311, \
      LN-1012, LN-1383), so a reader knows from the start line whether the block can run \
      again, without reading every arm for a `restart`. Every for-each is a loop, whatever \
      its body, as Ada's and C's `for` is; any other context loops when a `restart` names \
      it, from any of its arms or from a context inside it: a context whose arms are \
      tested again (a while loop), and an `on` that looks at its value again. A context \
      no `restart` names and no `for` drives runs at most once, a block, an `if`, or a \
      dispatch. `leave` and `return` don't make a loop. A for-each that never restarts \
      reads only its first item, which is L0918, a warning. Ada and C mark a loop by its \
      keyword (`loop`, `while`, `for`); in Lane one construct is both the block and the \
      loop, so the name carries the mark.\n\
      Fix: rename the context as the help says, at `start`, at `end`, and wherever a \
      `leave`, `restart`, or `.restarts()` names it: `start loop_find for item__count_i \
      in items__count_i { ... restart loop_find; } end loop_find;`.",
    ),
    (
        "L0308",
        "A whole number and fixed point mixed",
        "A whole number becomes fixed point only by `to_fixed(n)` (exact), and fixed point \
      becomes a whole number only by a rounding method stored into a `_i` name \
      (`x__volts_q.round_toward_zero()`), even when nothing rounds (LN-929, L0715), as \
      floats need `to_float` (LN-108). So a whole \
      number, or a number parsed from text, stored into a `_q` name is an error, and so \
      is a fixed-point value given to what takes a whole number: an index, `to_count`, \
      `to_bits8` to `to_bits64`, `to_byte`, or `character_from_code`. `to_float(x)` of a \
      fixed-point value is a float (LN-923), and `to_fixed` takes a whole number or a \
      float with a unit, never a literal: write a literal as a fixed-point constant.\n\
      Fix: write `to_fixed(n)`, or round the fixed-point value into a `_i` name first.",
    ),
    (
        "L0261",
        "A float made fixed point where nothing gives its delta",
        "`to_fixed(y)` of a float (LN-923) rounds `y` at the delta of the fixed-point name \
      it is stored in, by the method written after it: `v__volts_q := \
      to_fixed(model__volts_f).round_nearest_even();`. So it is the whole value of a \
      declaration, assignment, argument, or result into a `_q` name. Inside an operation \
      (`to_fixed(y).round_toward_zero() + x__volts_q`) it has no delta yet, as a quotient \
      by a fixed-point value has none (L0309), and stored into a whole number (`_i`) there \
      is no delta at all: a float becomes a whole number by a rounding method alone \
      (`model__volts_f.round_toward_zero()`). Fix: store it first in a `_q` name, then use \
      that name.",
    ),
    (
        "L0262",
        "Fixed point and floats convert in one unit",
        "`to_float(x)` gives a float in `x`'s own unit, and `to_fixed(y).round_x()` fixed \
      point in `y`'s (LN-923). A destination in another unit of the same dimension would \
      add a unit conversion to the same step, and two conversions on one line hide which \
      one rounded: `x__kilovolts_f := to_float(v__volts_q);` is this error. Fix: convert \
      the unit on its own line, where it is exact or names its rounding (a fixed-point \
      value at another delta or unit, R25; a float, implicitly, LN-900), then change the \
      kind of number. Ada's `Float (X)` changes the kind of number only; the unit is a \
      separate type conversion there too.",
    ),
    (
        "L0309",
        "A quotient by a fixed-point value has no delta here",
        "`a / b` where `b` is fixed point is computed at its destination's unit and delta, \
      as `(a × P) / (b × Q)` with P/Q fixed when compiling, and rounded once by the \
      method after it (LN-108). Only a destination says the delta, so the quotient must \
      be the whole value of a declaration, an assignment, an argument, or a result.\n\
      Fix: store the quotient first: `variable rate__metres_per_second_q range ? delta \
      0.001 := (d__metres_q / t__seconds_q).round_nearest_even();`, then use the name.",
    ),
    (
        "L0310",
        "Fixed point isn't supported here yet",
        "Stage 0 doesn't hold fixed-point values in queues, sets, or maps yet (LN-108): a \
      collection declares one range for every whole number it holds, and no delta. \
      Nor does a fixed-point hole take a bakery format yet (`{x__volts_q:money}`): with \
      none, it shows its exact decimal at its delta.\n\
      Fix: hold the values in an array, or keep whole numbers of steps in a `_i` \
      collection; show a fixed-point value without a format, or store it at the delta \
      it should show first.",
    ),
    (
        "L0401",
        "Context name must start with `context_` or `loop_`",
        "Every context name starts with a reserved prefix (R39): `loop_` for a context \
      that loops, one a `restart` names (`start loop_scan if ... { ... restart loop_scan; \
      } end loop_scan;`), and `context_` for any other (`start context_check {`). L0307 \
      says which one a context needs. The prefix is followed by a word saying what the \
      context does: `loop_`, `context_`, or `loop` alone is only the prefix (LN-1650).",
    ),
    (
        "L0402",
        "`context_` and `loop_` prefixes are reserved",
        "Only contexts may use names beginning with `context_` or `loop_` (R39, LN-1012). \
      Rename this item.",
    ),
    (
        "L0403",
        "Malformed name",
        "Names are snake_case words separated by single underscores, with at most one \
      double underscore `__` separating the unit: `left_wheel_speed__metres_per_second_i`. \
      Names may not start or end with `_` or contain `___`. Checks that read the unit, \
      such as the representation letter (L0409), wait until the name's shape is fixed.",
    ),
    (
        "L0404",
        "Mismatched end",
        "The name after `end` is the name of what it ends: a context's, after `start` \
      (`start loop_walk ... } end loop_walk;`, R39), or a function's or procedure's, after \
      `function` or `procedure` (`procedure solve(void) { ... } end solve;`, LN-1653). A \
      different name is this error, which names what the `}` before it closes. Ada checks \
      `end Solve;` against `procedure Solve` the same way; C, Rust and Go end every block \
      with `}` alone, so a long body's end says nothing of what it ends.",
    ),
    (
        "L0406",
        "A value's name has no unit",
        "Every value's name ends with `__` and its unit (R1, R96): a variable, a constant, a \
      parameter, a for-each item, a record's field, an outcome's payload: `steps__count_i`, \
      `done__flag`, `line__text`, `front__wheel_state`. The unit says the value's type, so \
      every type is known from the names alone, and a store of the wrong kind \
      (`x := \"a\"` into a number) is found when checking, never when the program runs \
      (LN-380). Ada and Pascal declare a type beside every name (`X : Integer`), and Rust \
      infers most; Lane puts it in the name, so it is seen at every use. Fix: name the type and unit, e.g. \
      `index__count_i` for a whole number with no other unit.",
    ),
    (
        "L0405",
        "Function and procedure names",
        "A function's name carries the unit of its result, and stands for that result in \
      `ensures` (R66): `function ground_speed__knots_i(airspeed__knots_i, wind__knots_i) {`. A \
      procedure that gives a result names its unit the same way \
      (`procedure read_word__text(...)`, R37); a procedure with no unit in its name gives \
      nothing.",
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
        "Every path through a function or a procedure ends in `return`, a procedure that \
      gives nothing too: `return;` (R37).",
    ),
    (
        "L0506",
        "Missing return value",
        "A function with a result must return a value: `return <expression>;`.",
    ),
    (
        "L0507",
        "A procedure that gives nothing returns a value",
        "A procedure that gives nothing (no `__` part in its name) returns with a bare \
      `return;`. To give a result, name the procedure for it, `parsed__count_i(...)`, or \
      write a function (R37).",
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
        "Every item in an array initializer ends with a comma, including the last (R42). \
      The same holds for the fields of a record literal and the members of a choice.",
    ),
    (
        "L0603",
        "One item per line",
        "Array initializer items each go on their own line, with the closing brace on its \
      own line (R42). Fill forms such as `{ all := 0 }` may stay on one line. Record fields \
      (in a recipe and in a record literal) and choice members also go one per line.",
    ),
    (
        "L0604",
        "Duplicate declaration",
        "This name is already declared in the same scope. Names are case-insensitive (R28), \
      so `Speed__knots_i` and `speed__knots_i` are the same name. A file-level value \
      named like an outcome or choice member (`LENGTH__MEASURED_LENGTH`) clashes with the \
      member, which the message names (see L0607).",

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
      declare a local variable to work on, starting as a copy: `variable copy__count_i \
      range 0 .. 9__count_i := n__count_i;` for a single value, and for an array \
      parameter one of its shape, `variable copy__count_i[same as xs__count_i] range 0 .. \
      9__count_i := xs__count_i;` (LN-058), with the most it holds stated in the routine's \
      `-- requires` (L0869).",
    ),
    (
        "L0627",
        "Declarations come first in every block",
        "Each block (a function or procedure body, a context arm, a for-each or `on` \
      branch body) lists its `constant` and `variable` declarations before any other \
      statement (R97), so a reader finds every name a block introduces at its top, and \
      the logic below reads them. A declaration after a statement is an error; the \
      message names the line where the block's logic starts.\n\
      Fixes, in order of preference:\n\
      - move it up: an initializer can call functions, including ones that return \
      arrays, records, or collections, so the computation usually goes with it \
      (`variable input__text[20_000__count_i] := read_file(\"input.txt\");`);\n\
      - if its value needs the statements above it, start a nested context there and \
      declare it first inside: `start context_x { constant TOTAL__COUNT_I := ...; ... \
      leave context_x; } end context_x;`;\n\
      - or declare it at the top with no value (`variable total__count_i range ?;`, R112) and \
      assign it where it was: the compiler proves it is assigned before it is read \
      (L0628).\n\
      Names stay scoped to their block, and a name may not reuse one from an \
      enclosing block in any case (L0607).",
    ),
    (
        "L0628",
        "Read before it is assigned",
        "A variable declared with no value (`variable space__count_i_n range ?;`, R112) must be \
      assigned on every path before anything reads it. The compiler follows the \
      statements in order:\n\
      - only `x := ...;` (or `x := { ... };`, R113) assigns `x`; writing an element or a \
      field (`x[first] := 1__count_i;`) needs `x` assigned whole first, as reading it does;\n\
      - every other use is a read, conditions and indices included;\n\
      - after a context, `x` is assigned only if every way out of it assigned it: each \
      `leave`, the way past it when no `if` arm is taken (no `else`), and a for-each \
      with no items;\n\
      - a loop's body counts only what it assigns before the read on every pass, the \
      first included: an assignment later in the body doesn't help a read earlier in it.\n\
      The message names the read and a path on which nothing assigned it. Java and C# \
      call this definite assignment; Rust does the same, and also refuses a variable \
      assigned only in part.\n\
      Fix: assign it on that path (an `else` arm, or before the context), or give it \
      its value where it is declared.",
    ),
    (
        "L0629",
        "Needs its value",
        "A constant is its value, so it is always declared with one: `constant \
      LIMIT__COUNT_I := 10__count_i;`. A file-level variable needs one too: any procedure may \
      read it, so no path in statement order can show it assigned first. Only a \
      variable in a block may be declared with no value (`variable space__count_i_n range ?;`, \
      R112) and assigned later.",
    ),
    (
        "L0607",
        "Shadowing is not allowed",
        "A local declaration may not reuse a name from an enclosing scope, including global \
      names and parameters.\n\
      The members of outcomes and choices are global names too, and names ignore case \
      (R28), so a value can't take a member's name: in an outcome `measured_length` with the \
      member `LENGTH__MEASURED_LENGTH`, a parameter `length__measured_length` is that \
      member's name. The message names the member and its outcome or choice, and the \
      value's uses in its block are the value's, so nothing else is reported for them.\n\
      Fix: name the value after what it holds (`result__measured_length`). A member whose \
      description is a likely value name (`length`, `marker`) invites this clash; a \
      fuller description (`MEASURED__MEASURED_LENGTH`) avoids it.",
    ),
    (
        "L0608",
        "Wrong kind of name",
        "A function was used as a value, or a value was called as a function.",
    ),
    (
        "L0609",
        "Wrong number of indices",
        "Index an array with one position per dimension, e.g. `grid__each_i[y: first + \
      y__count_i][x: first + x__count_i]` (R56 names them). A row (the later dimensions \
      `all`, `grid__each_i[y: first + y__count_i]`) is a whole array: it can be \
      assigned (`grid__each_i[y: first + y__count_i] := row__each_i;`, same length; \
      text is padded) and read where an array is read (a `name[]` parameter, \
      `write_output`, `for`, the right of `:=`, `==`, a text method, a view). A view has one \
      bracket part per dimension too, at most as many as the array has dimensions (R84).",
    ),
    (
        "L0611",
        "Procedure used as a value",
        "A procedure whose name has no unit gives no value, so it can only be called as a \
      statement. To give a value, name its unit: `procedure read_word__text(...)` (R37).",
    ),
    (
        "L0612",
        "Result discarded",
        "A function's or a procedure's result must be used. Assign it or use it in an \
      expression. To ignore a result on purpose, say so: `null := f(...);`. The \
      language's methods change nothing (R92), so a call of one alone, `q.first();` or \
      `s.contains(x);`, does nothing, and is this error: use the result.",
    ),
    (
        "L0614",
        "Function writes global state",
        "Functions are free of side effects (R37). Only procedures may write file-level \
      variables.",
    ),
    (
        "L0615",
        "Array size must be constant",
        "Array sizes and collection capacities are compile-time constants (R5), and must be \
      positive. A size is constant arithmetic, worked out when checking: integer \
      literals, constants whose own value is constant arithmetic, `+`, `-`, `*`, `/` \
      (exact, or rounded as written, R104), `rem`, `mod`, negation, and parentheses, \
      e.g. `ways__count_i[CAPACITY__LITRES_I + 1__litres_i]` or `constant SIZE__LITRES_I \
      := CAPACITY__LITRES_I + 1__litres_i;`. An array's or a text's `.capacity()` whose \
      size is known, a constant text's `.used()`, and constants made from them are known \
      too (LN-1532): `constant WIDTH__COUNT_I := LINE__TEXT.used();` sizes \
      `row__character[WIDTH__COUNT_I]`. Variables, calls, and a constant worked out while \
      the program runs (from its input, an argument, or a call) are not: declare the most \
      the input can need as a constant, `[MAX_WIDTH__COUNT_I]`, and use the part in use. \
      A constant declared later in the file can't be used yet. A parameter's \
      `.capacity()` is known only when the program runs, so it isn't a size either: a \
      local of a parameter's shape is `[same as xs__count_i]` (LN-058).",
    ),
    (
        "L0616",
        "Scalar initialized with a list",
        "Only arrays take `{ ... }` initializers, in a declaration or an assignment \
      (`grid := { all := 0 };`, R113). A single value is assigned itself, and a collection \
      changes through its methods or by assigning another collection.",
    ),
    (
        "L0617",
        "Array needs a list initializer",
        "Arrays are initialized with `{ ... }` listing every item, or a fill form \
      `{ all := <value> }`.",
    ),
    (
        "L0618",
        "Wrong number of arguments",
        "A call must pass exactly one argument per declared parameter.",
    ),
    (
        "L0619",
        "Recursion without a bound",
        "A routine may call itself, directly or through others, only with a stated bound \
      (R5, LN-065): after its signature, `-- recursion <= N;` says at most `N` calls of the \
      cycle run below the first, and `-- decreases e;` gives a whole number at least 0 \
      that every recursive call makes smaller. Every routine of the cycle states both, with \
      the same depth. The stack is then known: `N + 1` frames of the cycle at most, which \
      the stack report and the target's `stack__kibibytes` count (L0888). SPARK allows \
      recursion with a `Subprogram_Variant` proved to decrease, and its stack is bounded by \
      a separate tool; MISRA C (rule 17.2) and the JSF rules (rule 119) forbid recursion; \
      Ada's Ravenscar profile restricts tasking only, so recursion stays allowed and \
      unbounded unless a project adds Annex H's `No_Recursion`. Lane writes the bound where \
      the reader and the stack report find it.\n\
      Fix: add the two lines to every routine in the cycle (`-- recursion <= \
      MAX_DEPTH__COUNT_I;`, `-- decreases n__count_i;`), or rewrite it with a restartable \
      context and a queue as a stack.",
    ),
    (
        "L0620",
        "Text longer than where it is stored",
        "Text is never cut (LN-232). A literal, or any text whose length is known when \
      compiling, with more characters than the capacity it is stored in is this error: \
      `variable code__text[2__count_i] := \"abc\";` is this error. Text whose length is \
      known only when the program runs is checked then (L1011) in a development build, \
      and a proven build (`--checks none`) refuses to build until it is proved to fit. Fix: \
      declare a larger capacity, or store a shorter view.",
    ),
    (
        "L0621",
        "Not a writable place",
        "Assignment targets must be variables, array elements, or fields of a variable \
      (`front__wheel_state.speed__count_i`). A function's result is not a place.",
    ),
    (
        "L0622",
        "Function calls a procedure",
        "Functions are free of side effects (R37), so they may not call procedures, nor \
      the built-ins that act on or read the world outside the program: `read_file`, \
      `file_length`, `argument_count`, `argument`, `standard_input`, and the file \
      built-ins (LN-015, LN-201). A function's result depends on its parameters alone.\n\
      Fix: make the function a procedure, or read in the procedure that calls it and pass \
      what was read as a parameter.",
    ),
    (
        "L0623",
        "Where a program starts",
        "A program starts at its main procedure (R45, K10), which the bakery names \
      (`program head {` with `main: head__head_status,`) or the command line does: \
      `lane run file.lane --main solve` runs `procedure solve(void)`. No procedure is the \
      main one by its name. A program always starts with a procedure with no \
      parameters (R37): a function is pure, so it can't read input or write output, and the \
      main procedure is where a program's effects begin. Its result, if it gives one, is \
      the exit status (L0631).",
    ),
    (
        "L0701",
        "Not supported by the native back end yet",
        "`lane build` compiles a subset of what `lane run` runs. Native code needs each \
      value's machine type when compiling, so a value must keep one type, its name must \
      agree with it (`__flag`, `__character`, `__text`, `__bits32`, `_i`), arguments must \
      match their parameters' types, and array results need a size known when compiling. \
      Fixed point, fractions, and floats (`_q`, `_r`, `_f`), and nullable text and bit \
      patterns, are not supported natively yet. `lane run` still runs the program. See language/stage0/src/native/README.md.",
    ),
    (
        "L0710",
        "Undeclared unit",
        "Lane ships no units (R96): every unit a name uses (`teaspoons` in \
      `amount__teaspoons_i`) is declared by the project in a recipe, so its spelling and \
      its dimension are written down once. Only `count` (dimensionless), `index` (a \
      position, a reading of `count`), `flag`, `character`, `text`, `byte`, and `bits8` \
      to `bits64` are built in. Declare a base unit, which is its own dimension, with \
      `unit teaspoons;`, or a compound unit from declared units with `unit \
      kilometres_per_second is kilometres / seconds;`. Each undeclared unit is reported \
      once, at its first name. If the value is really a number of things, name it \
      `__count_i` instead (R44).",
    ),
    (
        "L0711",
        "Bad unit declaration",
        "A recipe declares a unit once (names ignore case), as `unit metres;` (a base unit), \
      `unit metres_per_second is metres / seconds;` (a compound unit), or \
      `unit feet equals 381/1_250 * metres;` (a scaled unit, R25), or \
      `unit celsius is reading of kelvin offset 27_315/100;` (a reading scale, R101). A compound unit \
      is a product and quotient of declared units (and `count`): `*` and `/`, with \
      parentheses wherever operators mix, since Lane has no precedence (R14): \
      `unit metres_per_second_squared is metres / (seconds * seconds);`. A unit can't be \
      defined as one other unit (that would be a second spelling, R74), can't be \
      dimensionless (that is `count`), and can't be defined in terms of itself. Its name \
      is lower-case words, and can't be a built-in unit, a record, choice, or named text \
      type, or end like a representation letter or collection kind (`_i`, `_i_n`, `_n`, \
      `_set`). A scaled unit's factor is an exact positive number (`1_000`, `381/1_250`, or \
      `0.304_8`, read exactly) followed by the units it applies to, which may be compound \
      (`unit knots equals 1_852/3_600 * metres_per_second;`); a factor of 1 would be a second \
      spelling. A factor of zero or below, and an offset after `equals`, are errors: a \
      scale with an offset measures readings. A reading scale is a reading of its \
      difference unit, which is declared and is not a reading or `count`; its offset, \
      where its 0 is in the difference unit, is an exact number of either sign, and \
      absent is 0 (`unit timestamp_seconds is reading of seconds;`). A reading can't be \
      part of another unit: build units from its difference unit. Before the `;`, \
      `float 32` makes the unit's floats IEEE 754 binary32 (LN-620), `unit volts float \
      32;`; no width, or `float 64`, is binary64, and any other width is this error.",
    ),
    (
        "L0712",
        "Units differ in an operation",
        "Units come from names (R3), and are compared as dimensions after expanding compound \
      units, so `metres / seconds` is the same as a declared `metres_per_second`. `+`, \
      `-`, `==`, `!=`, `<`, `<=`, `>`, `>=`, `minimum`, and `maximum` need \
      the same unit on both sides. `*` and `/` multiply and divide units. \
      `rem` and `mod` keep the left side's unit, and the right side has that unit or is \
      `count`. `count` is dimensionless: it only scales other units, so `count_i * \
      metres_i` is metres, but `count_i + metres_i` is an error. A literal (`3`) or a \
      number parsed from text (`parse_integer()`) takes whatever unit its context needs. \
      Fix a name, fix the arithmetic, or strip a unit deliberately with `to_count(x)`, \
      which `lane units` lists. Units with the same dimension but different scales (`feet` \
      and `metres`) are different here too: units convert only where a value is stored \
      (R25), so store one side first (`variable a__metres_i range ? := a__feet_i.round_nearest_even();`) \
      and the conversion and its rounding happen in one visible place. Readings and \
      differences (R101) have their own rules (L0716); a reading moves only by \
      differences in its own difference unit.",
    ),
    (
        "L0713",
        "Unit doesn't match the destination",
        "A value stored somewhere must have the unit of the place it goes: an assignment's \
      target, a declaration, a parameter, a function's result (its name's unit, R66), a \
      record field, a for-each item, a collection's item, or a map's key. Units are \
      compared as dimensions, so `speed__kilometres_per_second_i * flown__seconds_i` can \
      go into `distance__kilometres_i` when the recipe declares \
      `unit kilometres_per_second is kilometres / seconds;`. A number read from \
      somewhere as a `count` gets a unit by multiplying it by one of that unit \
      (`steps__count_i * ONE__FEET_I`); a unit is stripped deliberately with \
      `to_count(x)`, which `lane units` lists. A unit of the same dimension at another \
      scale (`feet` stored in `metres`) converts (R25): by the exact factor from the \
      recipes (a reading: and the exact offset between the zeros, R101), rounded once as \
      written if it can round (L0715), and `lane units` lists every such conversion. It \
      never converts into a set item or a map key (two keys could become one), a \
      for-each item, or a built-in's argument, never a whole array, and never a value \
      that may be null into a nullable one.",
    ),
    (
        "L0715",
        "Say how a conversion rounds, and only there",
        "A conversion (R25) the checker proves exact for its source and destination is \
      implicit: kilometres into metres, or celsius into hundredths of a kelvin above \
      absolute zero, can't leave a fraction for a whole number. One that can (feet into \
      metres, × 381/1_250) is an error unless the value is followed by its rounding \
      direction, a method on the converted value: \
      `variable d__metres_i range ? := distance__feet_i.round_toward_negative();`, \
      `.round_toward_positive()`, `.round_toward_zero()`, `.round_away_from_zero()`, or \
      `.round_nearest_even()`. Rounding follows the mathematical value:\n\
      - toward negative (infinity): -2.5 becomes -3, 2.5 becomes 2;\n\
      - toward positive (infinity): -2.5 becomes -2, 2.5 becomes 3;\n\
      - toward zero: -2.5 becomes -2, 2.5 becomes 2;\n\
      - away from zero: -2.5 becomes -3, 2.5 becomes 3;\n\
      - nearest even: the nearer whole number, and a tie goes to the even one (-2.5 \
      becomes -2, 2.5 becomes 2, 3.5 becomes 4).\n\
      The method applies to the conversion where the value is stored, so it goes right \
      after the whole value (`(a__feet_i + b__feet_i).round_toward_positive()`); written \
      where nothing converts, or where the conversion is exact, it has nothing to round \
      and is an error too, with one exception: a fixed-point value stored into a whole \
      number (`_i`) always names its method, even when the conversion is exact (LN-929), \
      as a float does. With `x__kilovolts_q` at delta 0.001, \
      `variable n__volts_i range ? := x__kilovolts_q.round_toward_zero();` (each method \
      gives the same value there), so a reader sees where fixed point is left. A float made \
      fixed point names its method too, `v__volts_q := \
      to_fixed(model__volts_f).round_nearest_even();` (LN-923): a float is almost never \
      a whole number of steps, and at delta 0.01 12.345 is 12.34 toward zero and 12.35 \
      away from zero. `lane units` lists every conversion as exact or with its \
      rounding. Whole-number division `/` says how it rounds with the same methods \
      (L0717).",
    ),
    (
        "L0716",
        "Readings and differences",
        "A reading is a point on a scale whose 0 is a choice: a temperature in celsius, a \
      time stamp (R101). A recipe declares a reading scale as a reading of its difference \
      unit: `unit celsius is reading of kelvin offset 27_315/100;`. Reading minus reading \
      (the same unit) is a difference (kelvin); reading plus or minus a difference is a \
      reading, and so is a difference plus a reading. Adding two readings, subtracting a \
      reading from a difference, multiplying, dividing, negating, or taking the absolute \
      value of a reading are errors, since each would depend on where the scale puts 0. \
      Readings compare with readings, and `minimum` and `maximum` of readings are \
      readings; a reading never compares with, or is stored as, a difference, nor the \
      other way round. A reading converts by its scale and offset (celsius into \
      fahrenheit is × 9/5 + 32), a difference by its scale only. The built-in `index` is \
      a reading of `count` (LN-1013): a position minus a position is how many, a position \
      moves by a count, and two positions never add, so `x[first + at__index_i]` is this \
      error (write `x[at__index_i]`), and so is storing a position in a `__count_i` name \
      (`at__index_i - first` is its count from the start).",
    ),
    (
        "L0717",
        "Say how a division rounds",
        "Whole-number division `/` says how it rounds unless the compiler proves it exact \
      (R104), with the same five methods as a conversion (R25), written after the \
      division in parentheses: `(total__count_i / parts__count_i).round_toward_zero()`.\n\
      - `.round_toward_negative()`: -7 / 2 is -4, 7 / 2 is 3;\n\
      - `.round_toward_positive()`: -7 / 2 is -3, 7 / 2 is 4;\n\
      - `.round_toward_zero()`: -7 / 2 is -3, 7 / 2 is 3 (the remainder is dropped; `rem` \
      gives it);\n\
      - `.round_away_from_zero()`: -7 / 2 is -4, 7 / 2 is 4;\n\
      - `.round_nearest_even()`: the nearer whole number, and a tie goes to the even one \
      (-7 / 2 is -4, 5 / 2 is 2, 7 / 4 is 2).\n\
      A division needs no method only when the proof is one a reader can repeat: its \
      divisor is the constant 1 (or -1), or both sides are constants (literals, or \
      constants whose value is constant arithmetic) and the divisor divides the dividend: \
      `constant HALF__COUNT_I := GRID__COUNT_I / 2__count_i;` with an even `GRID__COUNT_I`. \
      Declared ranges don't prove a division exact, so a range declared elsewhere never \
      decides whether a method is needed. `rem` and `mod` need no method: they give the \
      remainder, exactly.",
    ),
    (
        "L0718",
        "Renamed rounding method",
        "The rounding methods name their direction (R25): `round_down` is now \
      `round_toward_negative`, `round_up` is `round_toward_positive`, and `round_nearest` \
      is `round_nearest_even` (ties to even). With them come `round_toward_zero` and \
      `round_away_from_zero`. The old names are reserved, so a program that still uses \
      one gets this message rather than an unknown name.",
    ),
    (
        "L0714",
        "Index or size is not a position or a count",
        "An array's index and a view's start are positions, `index` values (LN-1013): an \
      anchor (`first`, `last`, or a value named `__index_i`) plus or minus a `count`. \
      Array sizes, collection capacities, and a view's length are how many, so they are \
      `count` (or a literal). A measurement used as a position, such as a volume indexing \
      a table of ways, is converted deliberately with `to_count(volume__litres_i)`, which \
      `lane units` lists, and written after an anchor; a value that is really a number of \
      things is named `__count_i` (R44).",
    ),
    (
        "L0720",
        "Missing range",
        "A whole number (`_i`, or nullable `_i_n`) declares the values it can hold (R22), \
      written after its name and any sizes: `variable floor__count_i range -10_000__count_i .. 10_000__count_i \
      := 0;`, `variable grid__count_i[x: 10__count_i][y: 10__count_i] range 0 .. 9__count_i := { all := 0 };` (each \
      element), `variable q__count_i_queue[64__count_i] range 0 .. 99__count_i := {};` (every whole number a \
      collection holds: items, keys, and values). Parameters (`x__count_i range 0 .. 100__count_i`), \
      function results (after the parameter list: `function lights__count_i(grid__flag[x:][y:]) range 0 .. \
      1_000_000__count_i`), record fields and outcome payloads (`speed__count_i range 0 .. 300__count_i;`), \
      and file-level variables declare an explicit range: they are boundaries. A local \
      variable declares one or `range ?`, which the compiler calculates from everything \
      stored in it (R98). A constant declares none: its value is its range. The width a \
      range implies comes next (R86); `lane ranges` shows it.",
    ),
    (
        "L0721",
        "Range where none belongs",
        "Only whole numbers take a range (R22): a flag, character, text, choice, record, or \
      named text has none, and a bit pattern (`__bits32`) has its width. A constant needs \
      none, since its value is its range, and a procedure has no result to range. `range ?` \
      is for local variables only: parameters, results, record fields, and file-level \
      variables declare their range explicitly, because ranges are declared at boundaries \
      and calculated in between (R98).",
    ),
    (
        "L0722",
        "Bad range",
        "A range is written `range LOW .. HIGH`, after the name and any array sizes, with \
      bounds known when compiling: numbers, constants whose values are known when \
      compiling, an array's or a text's `.capacity()`, a constant text's `.used()` \
      (LN-1532), and arithmetic on them (`range 0 .. GRID_SIZE__COUNT_I - 1__count_i`, \
      `range 0 .. WAYPOINT__TEXT.capacity()`), folded when compiling. A constant worked \
      out while the program runs, from its input or a call, has no value yet, so it \
      can't be a bound: write the largest value it can reach. The lower bound comes \
      first, and both fit 256 bits: a range beyond 64 bits is held in 128, one beyond 128 \
      in 256 (LN-1403, LN-1573, LN-1940).",
    ),
    (
        "L0723",
        "Range can't be calculated",
        "`range ?` asks the compiler to calculate a local's range from every value stored in \
      it: the initializer and the assignments, using the ranges of \
      everything they read and interval arithmetic (R98). A store that keeps growing the \
      value, such as a running total in a loop, is calculated only when it adds or subtracts \
      (`x + d`, possibly clamped with `minimum`/`maximum`) and the number of passes is \
      bounded: a for-each over an array or collection of known size, `start loop_x if \
      loop_x.restarts() < N`, or a counter on the start line (`if i__count_i < \
      LIMIT__COUNT_I`, with `i__count_i` stepped by at least 1 before every `restart`). \
      Then the range is the stored values plus the passes times the step. A range that \
      passes 64 bits makes the local a 128-bit one, one that passes 128 bits a 256-bit one, \
      and what is stored in it is calculated in that width (`variable p__count_i range ? := \
      a__count_i * b__count_i;` takes any product of two 64-bit numbers, LN-1753, and the \
      cube of one takes 256 bits, LN-1940); a range calculated beyond 256 bits, the widest \
      a whole number is held in, is this error, and the message says so. Otherwise declare a range (`range LOW .. HIGH`), which is checked where the \
      value is stored, or bound the loop. The message names the store that makes the range \
      unbounded, or the range calculated.",
    ),
    (
        "L0724",
        "Value always outside its range",
        "The value's range, from interval arithmetic, lies wholly outside the range of where it \
      is stored (R22): the store would always stop the program. Store a value in the range, \
      or widen the range.",
    ),
    (
        "L0727",
        "Division by zero, certain",
        "The divisor of `/`, `rem`, or `mod` is 0 whatever the program does, so the \
      division would always stop the program (L1002), and it is reported when checking \
      (R100, LN-1487): `(i__count_i / 0).round_toward_zero()`, or a divisor whose range \
      is 0 to 0. Divide by a value that can't be 0, or guard the division with a \
      condition that leaves first. GCC and Clang warn of a division by a literal 0 \
      (`-Wdiv-by-zero`); Rust refuses it (`unconditional_panic`); Lane refuses every \
      divisor it knows is 0.",
    ),
    (
        "L0728",
        "Condition always true or always false",
        "A condition that chooses a path, an arm's (`if`, `else if`, a loop's start line, \
      tested on every pass) or a guard's (`leave`, `restart`, `return ... if`), or a part \
      of one joined by `and` or `or`, can't go both ways, so the path it closes or the test \
      itself is dead code (R100, LN-1488). The checker reads it where it is tested, with \
      what is known there, and the parts before it in an `and` (true) or an `or` (false): \
      the literals `true` and `false`; both sides written the same (`n__count_i == \
      n__count_i`); a remainder against its own divisor (`(i__count_i rem COLUMNS__COUNT_I) \
      != COLUMNS__COUNT_I` is always true, since a remainder is below its divisor); and a \
      comparison the ranges settle (`i__count_i > 20__count_i` when `i__count_i` is 0 to 9, \
      or `i__count_i < n__count_i` inside an arm that already tested it). The ranges hold \
      on every pass: a loop's `loop_x.restarts() < N` is never constant, since the count \
      reaches N on the pass that ends the loop. A routine is read on its own, by its \
      parameters' declared ranges, its `-- requires`, and its body, never by what its \
      callers pass, so the test is dead in every program, and the fix is in the routine. A \
      comparison of named constants only (`WIDTH__COUNT_I > 80__count_i`) is a choice of \
      configuration and is left alone, and a value from outside the program enters with \
      its raw range, so the test that validates it is live. Remove the test (keeping what \
      it guards when it is always true), or correct it if it was meant to test something \
      else. MISRA C (rule 14.3) forbids such a condition; GCC warns of a comparison its \
      type settles (`-Wtype-limits`) and GNATprove of a condition it proves constant; Lane \
      makes it an error, as it does all dead code.",
    ),
    (
        "L0726",
        "Index or view always past its array",
        "An index, or a view's start, length, or index (R84), lies outside a dimension \
      whose size is known whatever the program does, so the program would always stop \
      there (L1001) (R100, LN-1487): `xs__count_i[first + 5__count_i]` and \
      `xs__count_i[last + 1__count_i]` of a 3-element array, or `xs__count_i[first .. \
      first + LONG__COUNT_I - 1__count_i]` of a 2-element array, with `LONG__COUNT_I` \
      larger than 2 (LN-431). It is the position's form of L0724. GNAT compiles Ada's `X \
      (1 .. 10)` of a 5-element array with a warning that `Constraint_Error` will be \
      raised; Rust refuses `a[10]` of a 5-element array (the `unconditional_panic` lint) \
      but lets `&a[0..10]` panic when it runs. Lane makes every such index and view an \
      error. Index or take a view inside the array, or declare the array large enough.",
    ),
    (
        "L0725",
        "Array or collection stored whole outside its range",
        "An array or collection stored as a whole (assigned, passed, returned, or used as an \
      initializer) is not checked item by item, so its range must lie inside the \
      destination's (R22). Declare the source with the destination's range (`variable \
      out__count_i[3__count_i] range 0 .. 9__count_i := ...;`), so each element is checked where it is stored, \
      or copy it item by item.",
    ),
    (
        "L0624",
        "Parameters are passed by value",
        "Every parameter is a read-only copy (R37). A function returns one value (which may be \
      a record); a call never changes its arguments, so every change to a variable is \
      visible as an assignment: `grid := step(grid);`.",
    ),
    (
        "L0625",
        "Constant arithmetic fails",
        "Constant arithmetic (an array size, a capacity, or a constant's initializer made of \
      literals and constants, L0615) is worked out when checking, so its failures are \
      reported then, not when the program runs: a step that divides by zero (`/`, `rem`, \
      `mod`), or a value outside the range of whole numbers its operands are held in: 64 \
      bits (-9_223_372_036_854_775_808 to 9_223_372_036_854_775_807), or 128 or 256 bits \
      where an operand is a constant beyond 64 or 128 bits (LN-1403, LN-1940).",
    ),
    (
        "L0626",
        "File-level value used before it is initialized",
        "File-level constants and variables are initialized once, in the order they are \
      declared, before the main procedure runs. An initializer may call functions \
      (`constant SIX__COUNT_I := twice__count_i(3__count_i);`), but it may use only values declared \
      above it, directly or through the functions it calls, since the later ones hold \
      nothing yet. Move the declaration it needs above it.",
    ),
    (
        "L1001",
        "Index out of bounds (run time)",
        "An array index was outside the array. The message names positions as a program \
      writes them, from `first`, since where counting starts is hidden (R99, LN-1482): \
      \"first + 3 is past last (first + 2)\", \"first - 1 is before first\", or \"first \
      is outside an empty array\" for an array or view with no elements, with \"in \
      dimension 2\" after it in an array of more than one (dimensions counted from 1, in \
      the order they are declared). Lengths stay counts: \"the view from first + 4, 2 \
      long, goes past the end of an array of 5\". Or a view \
      (`line__text[first + at__count_i .. first + at__count_i + WIDTH__COUNT_I - 1__count_i]`, R84) reached past its end: a view needs `first` <= \
      start and start + length <= the array's length. The prover will rule this out at \
      compile time; stage 0 checks it while running.",
    ),
    (
        "L1002",
        "Division by zero (run time)",
        "The divisor was zero: a whole number's, or a float's (`0.0f` or `-0.0f`, R116), \
      since a float division by zero would give an infinity or a NaN, which are never \
      values (LN-025). The prover will rule this out at compile time.",
    ),
    (
        "L1005",
        "No branch of an `on` matched (run time)",
        "The stop after an `on` whose value no branch matched. The checker makes every `on` \
      exhaustive (L0811), so no checked program reaches it: the back end leaves it out, and \
      the listing of a native build names it among the checks it omitted, with the compare \
      on the last branch, which is taken without one. An `if` context whose arms are all \
      false is not an error: it is skipped, and the code after it runs (R47).",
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
        "A result doesn't fit a whole number: every whole number, and every intermediate \
      result of `+ - * / rem mod`, negation, and `absolute_value`, is a 64-bit signed \
      number (-9_223_372_036_854_775_808 to 9_223_372_036_854_775_807), on the VM and \
      natively alike (LN-350). Only `MIN / -1`, `-MIN`, and \
      `absolute_value(MIN)` overflow a quotient, a negation, or an absolute value; `rem` and \
      `mod` always fit. A unit conversion is one operation: only its rounded result must \
      fit; so is a fixed-point product converted where it is stored, `(a__volts_q * \
      b__count_q).round_nearest_even()`, whose product may pass the width (LN-1746). Where the operands' ranges prove a result fits, native code has no check \
      (design notes 5.2a); `lane ranges` lists each overflow check with its proof or why \
      it couldn't be proved. Narrow the ranges of the operands, or compute in smaller \
      steps.\n\
      A float (R116) overflows when a result is too large for binary64 (about 1.8 * \
      10^308 in size), where IEEE 754 would give an infinity, which is never a value \
      (LN-025); and a float converted to a whole number by a rounding method overflows when \
      it is 2^63 or more in size. Tiny results are never an error: they become subnormal, \
      then zero, as IEEE 754 says (no flush to zero).",
    ),
    (
        "L1010",
        "Type mismatch (run time)",
        "A value of one type met another where they never work together (a character added \
      to a number, bytes stored in text) in a way the checker can't see when compiling. \
      The types come from the names' units, so most such mistakes are reported when \
      checking (L0818, L0834); this stop is what is left, where a type isn't certain \
      from the names alone.",
    ),
    (
        "L1011",
        "Length mismatch (run time)",
        "An array is stored only into an array of its length, a list or a copy alike, and \
      `==` on arrays needs one length (`lane check` reports both when the lengths are \
      known when compiling). Text is not an array of a fixed length: two texts compare \
      at any lengths (texts of different lengths differ), and text is stored where its \
      capacity holds it, so text longer than the capacity stops here (L0620 when its \
      length is known when compiling). An argument longer than 65_536 bytes stops here \
      too (`argument(position)`, design notes 13.10).",
    ),
    (
        "L1018",
        "Collection full (run time)",
        "An item was added to a collection that already holds as many items as its \
      capacity (R92): `add` on a full queue, set or map, or a collection copied into a \
      smaller one. The prover will show this can't happen; until then stage 0 checks it \
      while running. Declare a larger capacity, or take items out first.",
    ),
    (
        "L1026",
        "A map's update of a missing key (run time)",
        "`m[k] := v;` updates a key that is in the map (LN-1524); a key is added with `m := \
      m.add(k, v);`. The checker refuses an update it can't show present (L0839), so this \
      stop is the run-time check behind that proof, on every engine: it can't happen in a \
      program that checks.",
    ),
    (
        "L1027",
        "A map's add of a key already there (run time)",
        "`m := m.add(k, v);` adds a key that is missing (LN-1550), as Ada's `Insert` does; \
      `m[k] := v;` updates one that is present. Where the checker knows the key is present, \
      the add is refused when checking (L0878); elsewhere, a run that adds a key already in \
      the map stops here, on every engine, before the map changes, rather than replace its \
      value silently. Fix: update a present key with a store, after asking whether it is \
      there: `start context_new if not m.contains(k) { ... } end context_new;` adds it, and \
      `m[k] := ...` updates it.",
    ),
    (
        "L1019",
        "Not a character code (run time)",
        "`character_from_code(n)` gives the ASCII character with code `n`, the inverse of \
      `character_code`. Lane text is 7-bit ASCII (R21), so `n` must be in 0..127.",
    ),
    (
        "L1020",
        "Value outside its range (run time)",
        "A whole number was stored where its value is outside the declared range: a variable, \
      an array element, a field, a parameter, a function's result, or a collection's item \
      (R22). The message names the value, the range, and where it was stored. Until the \
      prover exists, every store the compiler can't prove in range is checked while the \
      program runs, on the VM and natively; a store it can prove has no check (R100). \
      `lane ranges` lists every check, kept or omitted. Widen the range, or validate the \
      value where it enters the program (from a file or `parse_integer()`, R100).",
    ),
    (
        "L1022",
        "Standard output can't be written (run time)",
        "`write_output` (provisional, design notes 13.10) failed: usually the reader of a pipe \
      has stopped reading (`lane run yes.lane | head -3`), or the disk is full. It is the \
      outside world's failure, not the program's, so every engine stops the program there \
      and exits with status 1, writing nothing, as GNU tools do (LN-166, LN-361): `lane run`, \
      a Windows executable, and a Linux one with `SIGPIPE` ignored. With `SIGPIPE` at its \
      default action, a Linux executable writing to a closed pipe ends at once from the \
      signal, as GNU's do. You never see this code: it is listed so the status 1 has a \
      name. Python prints `BrokenPipeError` and exits 1 (or 120 at exit); Rust's `println!` \
      panics; Go's runtime dies by `SIGPIPE` on standard output.",
    ),
    (
        "L1280",
        "A wrapping range where none can go",
        "`wrapping` after a range's bounds makes it a circle (LN-028): `variable \
      heading__degrees_i range 0 .. 359__degrees_i wrapping := 0;`. It goes on a whole number \
      (`_i`) or a fixed-point value (`_q`): a variable, a parameter, a function's result, or a \
      record field, and arrays of them. Not on a value that may be null, a collection, a \
      float, a bit pattern (which already wraps at its width with `+%`), or an outcome's \
      payload. Ada's modular types are a kind of their own too, but always start at 0; a Lane \
      circle starts where its range does.",
    ),
    (
        "L1281",
        "A wrapping range with bounds no circle has",
        "A wrapping range holds `high - low + 1` values (its modulus), at least two and at most \
      2^61, its bounds inside 64 bits. The bound keeps every step of its arithmetic inside 64 \
      bits, so the ranges prove `+%` and `-%` never overflow and native code has no check \
      (design notes 5.2a). A 32-bit timer, `range 0 .. 4_294_967_295__ticks_i wrapping`, \
      fits; a 64-bit one doesn't yet.",
    ),
    (
        "L1282",
        "Plain arithmetic or an order on a wrapping value",
        "On a circle every wrap is written where it happens (R63): `heading__degrees_i +% \
      turn__degrees_i`, `-%` and `*%` wrap, and plain `+`, `-`, `*`, `/`, `rem`, `mod`, \
      negation, and the built-ins (`minimum`, `absolute_value`, ...) are this error on a \
      wrapping value. So are `<`, `<=`, `>` and `>=`: on a circle 350 degrees is both 10 below \
      0 and 350 above it. `==` and `!=` are allowed. To ask whether two headings are near, \
      write `absolute_value(shortest_difference(a__degrees_i, b__degrees_i)) <= 5__degrees_i`, \
      the shortest way round; to work with the plain number, leave the circle first with \
      `to_plain(heading__degrees_i)`. Rust's `Wrapping<u32>` and C's unsigned numbers wrap \
      their plain `+` silently, and C compares them as plain numbers.",
    ),
    (
        "L1283",
        "A wrapping value stored where a plain number goes",
        "A value of a wrapping range leaves its circle only where `to_plain(x)` is written \
      (LN-028): `bearing__degrees_i := to_plain(...);`, a heading made plain. Storing it straight \
      into a plain range, passing it to a plain parameter, returning it from a function with \
      a plain result, or storing it on another circle is this error. The other way is a store \
      into a range like any other: a plain number stored on a circle is proved in range or \
      checked when the program runs (L1020), and never wraps.",
    ),
    (
        "L1284",
        "Two circles in one operation",
        "Both sides of `+%`, `-%`, `*%`, `==`, `!=` or `shortest_difference` are on one circle \
      (the same bounds and delta), or one side is a plain number: a heading of 0 to 359 \
      degrees and an angle of 0 to 99 have no common wrap. Write `to_plain(x)` for one of \
      them.",
    ),
    (
        "L1285",
        "`*%` on a circle too large, or fixed point",
        "`*%` on a circle multiplies each side's place on it, so the product of two numbers \
      below the modulus must fit 64 bits: at most 3_037_000_499 values. On a fixed-point \
      circle a product would change the delta, so `*%` there isn't built. Add with `+%` \
      instead, or use a smaller circle.",
    ),
    (
        "L1286",
        "`to_plain` or `shortest_difference` written wrongly",
        "`to_plain(x)` takes one value of a wrapping range and gives its plain number; on a \
      plain value it has nothing to do. `shortest_difference(a, b)` takes two points, one of \
      them at least on a circle (the other on the same one, or plain), and gives the signed \
      way round from `b` to `a`: from `-(M / 2)` to `M - 1 - M / 2` for a circle of M values, \
      so -180 to 179 for 360 degrees, and for a 32-bit timer what C writes `(int32_t)(now - \
      then)`.",
    ),
    (
        "L1287",
        "Wrapping arithmetic on a whole array",
        "`+%`, `-%`, `*%`, `to_plain` and `shortest_difference` take single values; on a whole \
      array of a wrapping range they aren't built (array operations, 10.7, are plain). Write \
      them for each item, in a for-each.",
    ),
    (
        "L1288",
        "A wrapping reading used as R101 forbids",
        "A reading scale's 0 is a choice (R101), and so is a wrapping reading's: a free-running \
      timer read as `now__stamp_ticks_i`. `now -% then` of two readings is a difference on \
      the circle; a reading `+%` or `-%` a difference is a reading. Adding two readings, \
      scaling one with `*%`, or subtracting a reading from a plain number is this error.",
    ),
    (
        "L1289",
        "`wrapping` written after the delta",
        "`wrapping` belongs to the range, right after its bounds, and a fixed-point delta \
      comes after it: `variable heading__degrees_q range 0.0 .. 359.99__degrees_q wrapping \
      delta 0.01 := 0;`.",
    ),
    (
        "L1290",
        "A bounded fraction where it isn't built yet",
        "A bounded fraction (`_r`, LN-066) is built as a local, a parameter or a result, one value \
      each. A fraction as a record's field, an outcome's payload or an array's element, one at \
      file level, one from another module, a nullable one, and fixed point or a float meeting a \
      fraction are this error for now (LN-1898). Until they are built, hold such a value as a \
      whole number of a smaller unit, or as fixed point.",
    ),
    (
        "L1291",
        "A fraction's denominator may not fit where it is stored",
        "Each fraction declares the largest denominator it holds, so a value is stored as it is \
      only when its denominator surely fits. The compiler bounds it from the names: a declared \
      fraction's bound, 1 for a whole number, a literal's own (`0.25__ratio_r` has 4), both \
      bounds multiplied for `+`, `-` and `*`, and for `/` the dividend's times the divisor's \
      largest numerator. `variable c__ratio_r range 0 .. 1__ratio_r denominator 10 := \
      1__ratio_r / 30__count_i;` is this error: a thirtieth needs 30. A value that may not fit \
      names its rounding where it is stored, `(...).round_nearest_even()`, the nearest fraction \
      inside the bound (a tie goes to the even numerator, or else the even denominator); \
      `round_toward_negative`, `round_toward_positive`, `round_toward_zero` and \
      `round_away_from_zero` give the nearest on that side. Scheme and Haskell keep every \
      rational exact with no bound, so their storage grows as they compute; Lane's is known.",
    ),
    (
        "L1292",
        "A fraction stored into a whole number without a rounding",
        "A fraction becomes a whole number only where its rounding is written, as a whole \
      division's is: `whole__ratio_i := gear__ratio_r.round_toward_zero();`. `variable \
      w__ratio_i range 0 .. 9__ratio_i := 0.5__ratio_r;` is this error. The other way needs no \
      word: a whole number is a fraction exactly, with denominator 1.",
    ),
    (
        "L1293",
        "A fraction's units don't fit",
        "A fraction keeps its unit (R96). `+`, `-`, comparing and storing need one unit; `*` \
      and `/` need a count on one side, and a fraction over one of its own unit is a count. \
      `variable d__metres_r range 0 .. 10__metres_r denominator 10 := 0.5__ratio_r;` is this \
      error. A product of two other units, and a fraction of a reading scale (R101), aren't \
      built yet (LN-1898).",
    ),
    (
        "L1294",
        "A fraction's rounding away from where it is stored",
        "A fraction rounds only where it is stored, to the denominator its place holds, so the \
      rounding is written there: `c__ratio_r := (a__ratio_r * b__count_r).round_nearest_even();`. \
      Inside arithmetic or a comparison it has no place to round to: `variable c__ratio_r range \
      0 .. 10__ratio_r denominator 10 := 0.5__ratio_r.round_toward_zero() + 1__ratio_r;` is \
      this error. Store the rounded value in a name first.",
    ),
    (
        "L1295",
        "A fraction used where it can't go",
        "A fraction is stored, passed to a fraction's parameter, returned as a fraction, used \
      with `+`, `-`, `*` and `/`, compared, or shown in a hole as `numerator/denominator`. The \
      built-ins (`absolute_value`, `minimum`, ...), an index, and a hole with a format don't \
      take one yet: `variable n__count_i range 0 .. 9__count_i := absolute_value(0.5__count_r);` \
      is this error. Round it to a whole number first.",
    ),
    (
        "L1296",
        "A fraction's declaration without its range and denominator",
        "A bounded fraction declares the values it holds and the largest denominator they \
      have: `variable gear__ratio_r range 0 .. 10__ratio_r denominator 1_000 := 0;`. The \
      bounds are numbers of its unit, the smaller first, and the denominator's bound a whole \
      number from 1 to 2_147_483_647, so a sum or product of two fractions stays inside 64 \
      bits. `variable gear__ratio_r range 0 .. 10__ratio_r := 0;` is this error, and so is a \
      fraction's range with `wrapping`. A constant takes its denominator from its value: \
      `constant THIRD__RATIO_R := 1__ratio_r / 3__count_i;`.",
    ),
    (
        "L1297",
        "A denominator on a name that isn't a fraction",
        "Only a bounded fraction, a name ending `_r`, declares `denominator D`. `variable \
      n__count_i range 0 .. 10__count_i denominator 10 := 0;` is this error. A whole number \
      holds whole numbers, and fixed point its steps of `delta`.",
    ),
    (
        "L1090",
        "Soundness failure: a check proved never to fail fails (audit)",
        "`lane run --checks all` (or the environment variable `LANE_AUDIT_CHECKS`) evaluates \
      every run-time check the range analysis left out because it proved the check can never \
      fail: range checks, the overflow, division, and bounds checks native code leaves out \
      (R100). One that fails here is a bug in the compiler's analysis, not in the program: \
      the message names the check, what failed, and the proof the analysis gave. Please \
      report it; until it is fixed, build without the omission by running on the VM.",
    ),
    (
        "L1012",
        "A decimal literal no type holds (run time)",
        "A decimal literal (`2.5`) is a fixed-point value (`_q`, held as a whole number of its \
      delta, LN-108) or a float (`_f`). The checker refuses one anywhere else (L0305), so no \
      checked program reaches this stop: it would be a decimal the unit checker left \
      unconverted, a bug in the compiler to report.",
    ),
    (
        "L1013",
        "Precondition failed (run time)",
        "A `-- requires` condition was false when the function was called: the caller broke \
      the contract. A development build checks every one on entry (design notes 12.1). The \
      ranges also try to show it at each call (L0909); a proven build needs every call \
      shown, and then has no check.",
    ),
    (
        "L1014",
        "Postcondition failed (run time)",
        "An `-- ensures` condition was false when the function returned: the function broke \
      its promise. A development build checks every one at each `return`; a proven build \
      needs each one proved instead (L0917), and has no check.",
    ),
    (
        "L1023",
        "Loop invariant failed (run time)",
        "A loop's `-- invariant` was false when its block started: on the first pass, or after \
      a `restart` (LN-549). A development build checks it each time the block starts; a \
      proven build needs it proved (L0917). SPARK's `Loop_Invariant`, Dafny's `invariant`, \
      and ACSL's `loop invariant` mean the same; Lane checks it at the top of the block, \
      where it is written.",
    ),
    (
        "L1024",
        "Loop measure failed (run time)",
        "A loop's `-- decreases` measure was below 0 when its block started, or was not smaller \
      at a `restart` than when that pass started (LN-012). Either means the loop might not \
      end: a measure at least 0 that shrinks on every pass bounds the passes. A development \
      build checks both; a proven build needs them proved (L0917). SPARK's \
      `Loop_Variant`, Dafny's `decreases`, and ACSL's `loop variant` are the same idea.",
    ),
    (
        "L1040",
        "Recursion measure failed (run time)",
        "A recursive routine's `-- decreases` measure was below 0 as it was called, or, called \
      by a routine of its own cycle, wasn't smaller than that caller's (R5, LN-065). A list \
      of measures (`-- decreases m__count_i, n__count_i;`, LN-773) is compared in order: \
      the first smaller passes, the first larger fails, and an equal one passes the \
      comparison to the next; all equal fails, and each must be at least 0. Either \
      means the recursion might not end, or might go deeper than its stated depth. A \
      development build checks both at each call of the cycle; a proven build needs them \
      proved (L0917), and has no check. SPARK checks a `Subprogram_Variant` the same way \
      when assertions are on, and Dafny's `decreases` on a recursive method is proved.",
    ),
    (
        "L1041",
        "Recursion deeper than its stated depth (run time)",
        "More calls of a recursive cycle were running than `-- recursion <= N;` allows: `N` \
      below the first (R5, LN-065). The stack the program reserves holds `N + 1` frames of \
      the cycle, so the program stops here, before it could run out of stack. A measure \
      that decreases and starts at most `N` keeps the depth (L1040); a proven build proves \
      that (L0917).",
    ),
    (
        "L1050",
        "A job's built-in outside a job (run time)",
        "`latest`, `publish`, `send`, `received`, `release_time()`, `clock_time()`, and a \
      channel's `.dropped()` act on a running system of tasks (LN-502, LN-509), and a \
      scenario's `run_until`, `raise`, `overrun`, and `watch` drive one (LN-1265). A \
      program with tasks runs its steps in logical time when a test program's scenario \
      drives it (`lane run idle_speed_test.lane`); a main procedure given with `--main` \
      runs alone, with no tasks around it, so it stops here, as a scenario's built-in does \
      in a job.\n\
      Fix: run the program's test program, or call the step from a test with no task \
      built-ins in its path.",
    ),
    (
        "L1025",
        "Variable predicate failed (run time)",
        "A variable's `-- invariant` (its predicate, LN-546) was false after a store into it: \
      its declaration's value, or an assignment to it or into it. Every read assumes it, so \
      a development build checks it after each store; a proven build needs each store \
      proved (L0917). Ada's `Dynamic_Predicate` on a subtype is checked the same way when \
      assertions are on; Lane puts the predicate on the declaration (LN-017).",
    ),
    (
        "L0908",
        "A proof line's expression has the wrong type, or names what it can't",
        "`-- requires`, `-- ensures`, and `-- invariant` hold a condition, a flag; \
      `-- decreases` holds a whole number; the depth of `-- recursion <= N;` is a constant \
      whole number. A routine's lines name its parameters, the program's constants, and \
      functions (never procedures, nor a built-in that reads the world outside the \
      program, such as `read_file` or `argument_count`: a proof line has no effects and \
      depends on the program's values alone); `-- ensures` also names \
      the result by the function's name (R66). A loop's lines name what is in scope where \
      its block starts. Parameters never change (R37), so there is no `old`: an \
      `-- ensures` reads them as they were at the call, as Dafny and SPARK would need \
      `old(x)` or `x'Old` to.",
    ),
    (
        "L0909",
        "A precondition not shown at a call",
        "At each call, the ranges (design notes 5.2a) try to show that the callee's \
      `-- requires` holds, with the arguments put in for the parameters and what is known \
      at the call: declared ranges, constants, conditions and guards before it, array \
      sizes, and the relations between values; what those fixed rules leave open goes to \
      the decision procedure (prover phase 3), which reads the conditions, calls, fields, \
      and choices known there and the callees' `-- ensures`. A call it can't show is an \
      error in every build (LN-601), and `lane ranges` says why. A development build \
      still checks the line when the callee runs (L1013; R110: a proof changes no code). \
      SPARK likewise proves every precondition at its call, but only when asked to prove; \
      Ada and Eiffel check it when the program runs. Fix: guard the call (`leave \
      context_x if n > LIMIT;`), narrow the argument's declared range, pass an array of a \
      declared size, or write what the caller needs as its own `-- requires`, so its \
      callers show it in turn.",
    ),
    (
        "L0910",
        "A loop's proof line on a block that isn't a loop's",
        "`-- decreases` and `-- invariant` first in a block belong to a loop: the block must \
      be the only block of a context that restarts (`start loop_x if c { ... restart \
      loop_x; } end loop_x;`, a plain block, or a for-each). A context with several arms \
      would leave unclear which pass a measure belongs to, so it takes none in stage 0; \
      the body of a function takes none either (a function's own lines go before its \
      `{`). Fix: move the line, or give the loop one block.",
    ),
    (
        "L0911",
        "A predicate that doesn't belong to its variable",
        "`-- invariant` right after a declaration is that variable's predicate (LN-546): it \
      must name the variable, and holds after every store into it. It goes after a \
      variable in a block, not after a constant (whose value never changes) or a \
      file-level variable (which are being removed, LN-545). A relation between a \
      record's fields will go in the record's recipe (LN-546), and isn't built yet.",
    ),
    (
        "L0912",
        "Recursion lines on a routine that doesn't recurse",
        "`-- recursion <= N;` and a routine's `-- decreases` measure state how deep a \
      recursion may go (LN-065, LN-550). They belong only on a routine that calls itself, \
      directly or through others: on any other they describe a recursion that isn't there, \
      and a reader would look for it. Fix: remove both lines. (Before recursion was built, \
      this code refused every recursion line.)",
    ),
    (
        "L0940",
        "A recursive routine with only one of its two lines",
        "A recursive routine states both its depth, `-- recursion <= N;`, and its measure, \
      `-- decreases e;` (R5, LN-550). The depth bounds the stack: `N + 1` frames of its \
      cycle at most. The measure is why the depth holds: a whole number at least 0 that \
      every recursive call makes smaller, so a chain of calls can't be longer than the \
      measure's largest value, which a proven build shows is at most `N` (L0917); a list \
      of measures compared in order (LN-773) bounds it by the lists below its largest \
      start, `(H1 + 1) * ... * (Hk + 1) - 1` with `Hk` each item's largest value at any \
      call of the cycle (LN-989). SPARK \
      asks for the measure only (`Subprogram_Variant`), and leaves the stack to a separate \
      analysis; Lane asks for both, so the stack report needs no other tool.",
    ),
    (
        "L0941",
        "Routines that call each other state different depths",
        "Routines that call each other in a cycle share one depth (R5, LN-550): `-- recursion \
      <= N;` bounds the calls of the whole cycle below the first, whichever routines they \
      are, so the stack holds `N + 1` frames of the cycle's largest. Different numbers on \
      its routines would leave unclear which holds. Fix: write the same depth on each, best \
      as one constant.",
    ),
    (
        "L0999",
        "Routines that call each other state different numbers of measures",
        "A routine's measure may be a list compared in order (LN-773): `-- decreases \
      m__count_i, n__count_i;` says each recursive call makes `m__count_i` smaller, or \
      keeps it and makes `n__count_i` smaller, as Ackermann's calls do. Each list item is \
      a whole number at least 0. A call compares the callee's list with its caller's, \
      item by item, so every routine of a cycle states as many measures, in the same \
      order of importance. Fix: give each routine of the cycle a list of the same \
      length, in its own parameters. Compared: SPARK's `Subprogram_Variant` lists \
      expressions compared in order, and mutually recursive subprograms state compatible \
      ones; Dafny's `decreases` compares tuples of different lengths by padding the \
      shorter with a top value; C and Rust have neither.",
    ),
    (
        "L0913",
        "A `-- derives` line that names the wrong things",
        "`-- derives x from (a, b);` (LN-543, SPARK 2005's form) names an output, the \
      function's result or one of its fields, and the inputs it may be computed from: \
      parameters, or fields of them, each once, or `(void)` for none. Each output once. A \
      procedure with no result has no `-- derives` line: its effects on the outside world \
      are reported, not written (prover proposal 4.6).",
    ),
    (
        "L0914",
        "A result depends on an input its `-- derives` line doesn't list",
        "The compiler derives, for every function, which parameters reach its result: by \
      data (the value is computed from them) or by control (they decide a condition on the \
      way to the value, or whether the function returns early). `lane flow` prints it. A \
      written `-- derives` line must list every input the flow finds; one that leaves an \
      input out is refused, as SPARK's flow analysis refuses a `Depends` contract the \
      body doesn't meet. Fix: add the input, or change the code so it doesn't use it.",
    ),
    (
        "L0915",
        "A `-- derives` line lists an input that is never used (warning)",
        "The listed input never reaches the output by data or by control: the contract is \
      wider than the code. It is a warning, as in SPARK: callers relying on the contract \
      are still safe, but a reviewer would read a coupling that isn't there.",
    ),
    (
        "L0916",
        "A public routine without `-- derives` in a proven build",
        "In a proven build every public function of a module (each one its `.liner` lists) \
      states its flow with `-- derives` lines (LN-544): other modules and reviewers rely on \
      the signature, so the coupling is written where they read. Inside a module, the \
      derived flow is enough, and `lane flow` prints it for every routine.",
    ),
    (
        "L0917",
        "A proof line not proved, in a proven build",
        "A proven build proves every run-time check and every proof line written (LN-552). \
      Stage 0 shows a `-- requires` at each call in every build (L0909); a proven build \
      proves an `-- ensures` where the ranges or the decision procedure show it at each \
      `return`, a loop measure that is a sum of stepped variables (prover phase 2), a \
      loop invariant where a loop of one block starts and after each `restart`, a \
      predicate after every store (phase 3), and a recursion's measure and depth where \
      the ranges show them. A development build checks each one when the program runs \
      (L1014, L1023, L1024, L1025).",
    ),
    (
        "L0918",
        "A for-each that never restarts (warning)",
        "A for-each moves to its next item at `restart`, so one whose every path leaves or \
      returns reads only its first item (LN-1383). It is still a loop, named `loop_` \
      (L0307), as a C or Ada `for` whose body always exits is a loop; C and Ada compilers \
      accept that body, and their linters flag it, as this warning does.\n\
      Fix: `restart` the loop where the next item should be read; or, if only one item is \
      wanted, read it without a loop (`items__count_i[first]`, after checking the array is \
      not empty).",
    ),
    (
        "L0950",
        "A narrowing's destination isn't a local variable with a range",
        "`start context_x on narrow(raw to dest) { ... } end context_x;` (LN-547) validates a \
      value into `dest`, whose declared range is the target: the range is written once, \
      where the value lives. So `dest` is a local variable declared before the narrowing \
      with `range LOW .. HIGH` (not `range ?`, a constant, or a parameter). Ada writes the \
      same check as a membership test, `if Raw in Travel_Range then`, and Rust as \
      `u8::try_from(raw)`, whose error the caller must handle.",
    ),
    (
        "L0951",
        "Narrowing into a variable with a predicate",
        "A destination with an `-- invariant` line (its predicate, LN-546) needs a fourth \
      outcome, `INVALID__NARROWED`, for a value in range that breaks the predicate. That \
      outcome isn't built yet (LN-800): narrow into a variable without a predicate, then \
      test the predicate with a guard.",
    ),
    (
        "L0952",
        "The value narrowed isn't a name or a field",
        "The narrowing compares the value with the destination's bounds and then stores it, \
      so it is read up to three times: it must be a name or a field (a parameter, a \
      constant, a variable, or a field of one), and not nullable. Store a computed value \
      in a constant first, and handle `null` before narrowing.",
    ),
    (
        "L0953",
        "Narrowing between different units",
        "The value and the destination are whole numbers of the same unit (their names end \
      the same, `__millimetres_i`): the destination's bounds are compared with the value \
      as it is. A narrowing that converts on the way (R25) isn't built (LN-801); narrow \
      into the value's own unit, then store it into the other.",
    ),
    (
        "L0954",
        "A narrowing's branches don't match its outcome",
        "`narrow` has the built-in outcome `Narrowed`: `FITS__NARROWED` (the value is in \
      range and has been stored in the destination), `TOO_LOW__NARROWED`, and \
      `TOO_HIGH__NARROWED`. Every member is handled once (R81), and `FITS__NARROWED` has a \
      branch of its own, since only there does the destination hold the value; the other \
      two may share one.",
    ),
    (
        "L0955",
        "A loop not bounded by construction, with no measure",
        "A restarting context that isn't bounded by construction needs a measure for a proven \
      build to show that it ends (R77, LN-548): `-- decreases e;` first in its block, a \
      whole number that is at least 0 on each pass and smaller at each `restart`, as \
      SPARK's `Loop_Variant` and Dafny's `decreases` are. Bounded by construction are a \
      for-each, a guard `loop_x.restarts() < N`, and a counter compared with a limit, \
      whose passes the compiler counts itself. A development build warns, since the \
      program may still end; `lane check --checks none` and `lane build --checks none` refuse it. \
      The measure, like a loop's `-- invariant`, names only what is in scope where the \
      loop starts: values declared before its `start` line, never one its block declares \
      (that one is L0605, whose help writes its value in the measure when it can, \
      LN-1646). \
      Fix: write the measure (`-- decreases last_index__count_i - at__count_i;`), or bound \
      the loop one of those ways.",
    ),
    (
        "L0801",
        "Only type and unit declarations in a recipe",
        "Before checking a file, stage 0 reads every `*.recipe` file in the file's folder and \
      in each folder above it up to the project root (the folder holding `lane.bakery`; \
      without one, only the file's own folder): a recipe applies to its folder and every \
      folder below it. For now a recipe holds only `record`, `choice`, `outcome`, `encoding`, \
      named text type (`type wire_name is text[2__count_i];`), and `unit` declarations; constants, \
      variables, functions, and procedures go in `.lane` files. (Numeric types come later.)",
    ),
    (
        "L0802",
        "Types and units belong in a recipe",
        "Types and units are declared in `.recipe` files (R79, R80, R95, R96), so every \
      program in a folder shares them. Move the `record`, `choice`, `outcome`, `encoding`, \
      `type`, or `unit` declaration to a file such as `types.recipe` in the program's folder.",
    ),
    (
        "L0803",
        "Malformed type declaration",
        "A type name is lower case words with single underscores and no `__` \
      (`wheel_state`); `__` belongs to value names, between description and unit. A record \
      has at least one field and a choice at least one member. A record may not contain \
      itself, directly or through other records: all memory is static (R5), so its size \
      would be infinite.",
    ),
    (
        "L0804",
        "Choice member naming",
        "A choice member is named like a constant, `NAME__CHOICE`, where the part after `__` \
      is the choice's own name (R80): `choice gate { AND__GATE, OR__GATE, }`. Members are \
      numbered in order and have no manual values.",
    ),
    (
        "L0805",
        "Unknown record type",
        "A record literal names a declared record: `wheel_state { ... }`. Records are \
      declared with `record` in a `.recipe` file in the program's folder.",
    ),
    (
        "L0806",
        "Record literal fields",
        "There are no constructors (R87): a record literal names every field exactly once, \
      one per line, each ending with a comma. Fields that need setup logic are filled by an \
      ordinary function that returns the record.",
    ),
    (
        "L0807",
        "No such field",
        "`x.field` reads a field of a record. The value before the `.` must be a record \
      (its name's unit is a record type, as in `front__wheel_state`), and the field must be \
      declared in that record. Arrays are indexed first: `wheels__wheel_state[first].speed__count_i`.",
    ),
    (
        "L0808",
        "Method call",
        "`x.f(args)` means `f(x, args)` (R85): `f` is a user function or procedure whose first \
      parameter takes `x`, so its type must match (the same record or choice, or the same \
      unit and array shape). Built-ins are called directly: `write_output(x)`.",
    ),
    (
        "L0809",
        "No method statement",
        "There is no statement form: `x.f(args);` is this error (R37, R85), since it would \
      change `x` on a line that shows no assignment. A change is always an assignment, \
      written out: `x := x.f(args);`, as in `wheel__wheel_state := \
      wheel__wheel_state.braked__wheel_state(4__count_i);` or `todo__point_queue := \
      todo__point_queue.add(next__point);`. A procedure is called directly: `f(x, \
      args);`.",
    ),
    (
        "L0810",
        "Not defined for records and choices",
        "Choices only compare with `==` and `!=` against the same choice (R80): no arithmetic, \
      no ordering, and no use as an index, since members are names, not numbers. Records \
      compare with `==` and `!=`, field by field, against the same record. Built-ins such \
      as `minimum` work on numbers, characters, and bit patterns only. A choice declared \
      `ordered choice run_status { ... }` in its recipe also takes `<`, `<=`, `>`, `>=`, \
      `minimum` and `maximum` between two of its own members, by the order they are listed \
      (LN-300); on any other choice the help of this error says so.",
    ),
    (
        "L0811",
        "`on` must handle every case exactly once",
        "`start context_x on value { ... } end context_x;` (R81) has one branch per group of \
      cases. Over a choice, every member appears exactly once across the branches (several \
      may share one: `OR__GATE, NOT__GATE { ... }`). Over a nullable value the cases are \
      `null` and `not null`. There is no `else` and no fall-through, so adding a member to a \
      choice makes every `on` that misses it a compile error.",
    ),
    (
        "L0812",
        "`on` needs a choice or a nullable value",
        "`on` acts on a choice or on a nullable value (R81, R82). Over a nullable value, the \
      value must be a variable, parameter, or field (such as `best__position_i_n` or \
      `route.best__cost_i_n`), so the `not null` branch can use it; copy an array element or \
      a call's result into a constant first. For other conditions, use `if` arms.",
    ),
    (
        "L0813",
        "`null` where a value is needed",
        "`null` is assignable only to nullable names (R82), which end in `_n`: after the \
      representation letter for a number (`best__position_i_n`), after the unit or type \
      for anything else (`found__flag_n`, `start__point_n`). It can't be used in arithmetic or passed to a \
      parameter that isn't nullable.",
    ),
    (
        "L0814",
        "Test for null with `is null`",
        "Null tests use SQL's words (R94): `x is null` and `x is not null`. `x == null` and \
      `x != null` are errors, because `null` is not a value to compare with, and so are \
      `x not null` and `x null`, without `is` (LN-1521). In an `on`, the value is named \
      on the start line and each branch only by its case, `null` or `not null`.",
    ),
    (
        "L0815",
        "Nullable value used without a check",
        "A nullable value may be absent, so it can be used only where it is known to be \
      present (R82). It is known present:\n\
      - inside the `not null` branch of `on x { null { ... } not null { ... } }`;\n\
      - in a context whose condition proves it: `start context_c if x is not null { ... }` \
      (also through `and`, and in later arms after `if x is null { ... }`);\n\
      - after a guard: after `leave context_c if x is null;` (or `restart`, or `return null \
      if x is null;` in a function, or `if (x is null) or (y is null)`), `x` is present for \
      the rest of the block, and `return v if x is not null;` reads `x` in `v`;\n\
      - after a store of a value that is never null: after `x := 0;`, or a declaration \
      with such a value, `x` is present until it is assigned again (LN-1522), as \
      Kotlin's and TypeScript's narrowing by assignment;\n\
      - after a context, when every path out of it knows it (LN-1522): each `leave` of \
      the context, and passing it by when no arm runs (an `if` with no `else`, a \
      for-each whose items run out). So after `start context_c if count__count_i_n is \
      null { count__count_i_n := 0; leave context_c; } end context_c;`, `count__count_i_n` \
      is present: that is how a default is written (L0825). The same rule makes a \
      context that acts as a guard: after `start context_c if x is null { ...; return ...; } \
      end context_c;`, with every path through the arm ending in `return` or in leaving \
      an enclosing context, `x` is present.\n\
      A map's lookup whose key is a name, a field, or a literal (`m[k]`, \
      `m[2__count_i]`) is checked as a name is (LN-1520): it is present after \
      `m.contains(k)` is true, after `m[k] is not null`, and after `m := m.add(k, v);`, \
      until `m` is assigned whole (`m := ...;`) or `k` changes; storing another item never \
      removes a key. In a `for k in m` that never assigns `m` whole, `m[k]` is present.\n\
      There is no default (R91, L0825).\n\
      The check is simple and deliberately conservative: a proof covers a variable, a \
      field path, or such a lookup, not an array element or a call. It holds, in \
      statement order, until the end of the block or the first statement that may assign \
      to the variable: an assignment (`x := x.f();` too), or a nested context with an \
      assignment anywhere inside it (or, for a file-level variable, a call to one of the \
      program's procedures; the built-ins write no variables). It ends before that \
      statement, so none of that statement's reads are covered, except the right side of \
      `x := f(x);` (or `x := x.f();`), which is evaluated before the store. A walk such \
      as `if x is not null { total := total + x; x := next(x); restart ...; }` is fine, \
      since `restart` checks the condition again. After the assignment, check the value \
      again. Copy an element or a call result into a constant to test it once.\n\
      Comparing: null is no value, so `==` and `!=` need a present value on each side \
      (null neither equals nor differs from 3). Test it first, in one line: `(x is not \
      null) and (x == 3)` runs the comparison only when `x` is present (R106); for `!=` \
      say what null means, `(x is null) or (x != 3)` if null counts as different.\n\
      An array of nullable values (`starts__count_i_n[8__count_i]`) is never null \
      itself, and neither is a view of it: both are read whole, by `for` or as an \
      argument, and each element is checked where it is used. They go only to a \
      parameter whose elements are nullable too (`xs__count_i_n[]`).",
    ),
    (
        "L0816",
        "Never null",
        "`is null` and `is not null` apply only to nullable values (R82, R94): \
      names that end in `_n` (`best__position_i_n`, `found__flag_n`). This value's \
      name says it is always present, so the test would always give the same answer.",
    ),
    (
        "L0630",
        "A procedure's result inside an expression",
        "A procedure may have effects (R37), so its result is read only as the whole value of \
      a declaration, an assignment, or a `return`: `variable word__text[16__count_i] := \
      read_word__text(file__count_i);`, `return copied__cat_status(file__count_i);`. It \
      is never part of a larger expression, a condition, or an argument, so each statement \
      has at most one effect and their order is plain. Store the result first, then use \
      the value. The built-in procedures that give a result (`open_file`, `read_chunk`, \
      `write_file`, ...) follow the same rule.",
    ),
    (
        "L0631",
        "The main procedure's result: a status the program declares",
        "A program's main procedure may give a result, the status it ends with (R37, R122). \
      There is no built-in exit-status number: the program declares a choice that says \
      what each status means, and, separately, an encoding that gives each member its \
      exit code at the boundary (R80), both in a recipe:\n\
      \n\
      \x20   choice head_status {\n\
      \x20       SUCCESS__HEAD_STATUS,\n\
      \x20       FAILED__HEAD_STATUS,\n\
      \x20   }\n\
      \n\
      \x20   encoding head_status exit_code {\n\
      \x20       SUCCESS__HEAD_STATUS := 0,\n\
      \x20       FAILED__HEAD_STATUS := 1,\n\
      \x20   }\n\
      \n\
      The main procedure, `procedure head__head_status(void)`, ends with `return \
      FAILED__HEAD_STATUS;` to fail, and helpers give their status back to it as members \
      of the same choice: `procedure copied__head_status(...)`. A main procedure is \
      named after its program (`head`), with the program's status as its result, so a \
      build can always name it the same way. A main procedure that gives nothing exits \
      with 0 when it ends normally; a failed run-time check exits with 70. The \
      encoding's rules are L0836.",
    ),
    (
        "L0633",
        "Name every dimension",
        "An array of two or more dimensions names them (R56), so rows and columns can't be \
      mixed up: `variable grid__flag[x: 140__count_i][y: 140__count_i] := { all := false };`, a record field \
      `cells__count_i[x: 10__count_i][y: 10__count_i];`, a parameter `grid__flag[x:][y:]` (any length, R75). \
      Every index and view names the dimensions it fixes or narrows, one bracket each \
      (LN-1656), in any order, and every dimension it doesn't name is whole (LN-2600): \
      `grid__flag[x: first + 3__count_i][y: first + 5__count_i]` is an element, the same \
      as `grid__flag[y: first + 5__count_i][x: first + 3__count_i]`; `grid__flag[y: first + \
      2__count_i]` is a column, `grid__flag[x: first + 2__count_i]` a row, and \
      `grid__flag[x: first + 2__count_i .. first + 4__count_i]` three rows (R84). A length \
      names its dimension, `grid__flag.x.capacity()`. This error is a missing name: an \
      unnamed size or parameter of a multi-dimensional array, brackets without names \
      (`grid[i][j]`, whose help names them), a mapped argument that leaves a dimension \
      unmapped, or a `.capacity()` that doesn't say which. Compared: Fortran, C, and NumPy \
      index by position only, so a column needs `a(:, j)` or `a[:, j]`; xarray \
      (`da.isel(x=3)`) and Julia's NamedDims (`A[x=3]`) name the dimensions they fix, in any \
      order, and keep the rest whole, as Lane does, there optionally.",
    ),
    (
        "L0634",
        "Unknown dimension",
        "A dimension written in an index, a view, or a `.capacity()` is one the array declares \
      (R56): `grid__flag[x: 140__count_i][y: 140__count_i]` has `x` and `y`, so `grid__flag[z: first]` and \
      `grid__flag.z.capacity()` are errors, and the message lists the names it has. A \
      dimension's name is a plain word, such as `x`, `row`, or `column`, not a value's name \
      with a unit, and a dimension has only a length: `grid__flag.x` alone is not a value. \
      When the array's names can't be known where it is indexed (a built-in's result), \
      copy it into a variable declared with them first.",
    ),
    (
        "L0635",
        "Dimension named twice",
        "Each dimension has its own name, once (R56): `grid__flag[x: 10__count_i][x: 10__count_i]` declares \
      two dimensions with one name, and `grid__flag[x: first][x: last]` writes one \
      dimension twice. Name each dimension once, in a declaration and in every index; a \
      dimension an index doesn't name is whole (LN-2600).",
    ),
    (
        "L0636",
        "Retired: dimensions in declaration order",
        "An index once wrote the dimensions in the order the array declares them. An index \
      now names the dimensions it fixes or narrows in any order (LN-2600): for \
      `grid__flag[x: 140__count_i][y: 140__count_i]`, `grid__flag[x: first + 3__count_i][y: \
      first + 5__count_i]` and `grid__flag[y: first + 5__count_i][x: first + 3__count_i]` \
      are the same element, and a dimension it doesn't name is whole (L0633). The \
      declaration's order still fixes how the array is laid out in memory and how a \
      nested list fills it.",
    ),
    (
        "L0637",
        "Dimensions that don't match",
        "A whole array passed, assigned, returned, or stored in a field names the same \
      dimensions as where it goes, in the same order (R56): an argument for \
      `grid__flag[x:][y:]` is an array whose dimensions are `x` and `y`. An array declared \
      `[row: 3][column: 5]` passed there is an error even though both have two dimensions: \
      the names say which is which, and a `[y, x]` array passed as `[x, y]` would be turned \
      without a word. An index names dimensions in any order (LN-2600), but a whole array \
      is laid out in its declaration's order, so passing or storing it in another order \
      would turn it: map the names in the call, `f(grid__flag[x is x][y is y])` for a \
      parameter `[y:][x:]`, to pass it turned (LN-2603). A view keeps the names of the \
      dimensions it keeps \
      (`grid__flag[x: first + 1__count_i .. first + 2__count_i]` is `x` by `y`); a view of one dimension \
      (a row or a column) has no names, and passes to a `name[]` parameter. To pass an \
      array to a parameter whose dimensions have other names, map them in the call \
      (LN-475): `total__count_i(grid__flag[x is row][y is column])`, or \
      `[y is row][x is column]` to pass it turned (L0639).",
    ),
    (
        "L0639",
        "Dimensions mapped or renamed",
        "An argument may take the parameter's names for its dimensions (LN-475): \
      `total__count_i(grid__count_i[x is row][y is column])` passes `grid__count_i`, \
      declared `[x: 4][y: 3]`, to `grid__count_i[row:][column:]`, with `x` as `row`. Every \
      dimension is mapped once, the mappings are written in any order, and an order other \
      than the array's turns it: `[y is row][x is column]` passes it transposed, a view with \
      its steps swapped natively, never a copy. Anywhere else, or beside a position or a \
      range, `x is row` renames a dimension a view keeps whole (LN-596): \
      `grid__count_i + other__count_i[row is x][col is y]` adds an array named `row` by \
      `col` to one named `x` by `y`, moving no data; `[row: first][col is y]` mixes. Its \
      brackets, as an index's, match the dimensions by name in any order (LN-2600), and \
      a dimension it doesn't name keeps its name, whole. A view keeps its dimensions in \
      their declared order, so only an argument with every \
      dimension mapped turns the array; an array without named dimensions has none to \
      rename. Compared: Ada's named associations map a parameter's name to an argument; \
      NumPy's `transpose` and Fortran's `TRANSPOSE` reorder by position, and Fortran's \
      makes a copy; xarray's `rename` and `transpose` work by name, as Lane does.",
    ),
    (
        "L0638",
        "One dimension has no name",
        "An array of one dimension doesn't name it (R56): `line__text[80__count_i]`, \
      `row__count_i[]`, `samples__volts_q[first + i]`. With one dimension there is nothing \
      to confuse, so a name would only be noise; arrays of two or more dimensions name \
      every one. A row or column taken from a named array (`grid__flag[x: first + \
      2__count_i]`) is one-dimensional too, and is indexed and passed without names.",
    ),
    (
        "L0632",
        "`set_exit_status` was removed",
        "The provisional `set_exit_status(status)` set a program-wide status (a hidden global, \
      R53). The main procedure's result is the program's status now (L0631), a choice the \
      program declares with an exit code for each member: `procedure \
      head__head_status(void) { ... return FAILED__HEAD_STATUS; } end head__head_status;`, and a helper that can \
      fail gives its status back to its caller: `procedure copied__head_status(...)`.",
    ),
    (
        "L0835",
        "Bytes are data",
        "A byte (`data__byte`, LN-246) is raw data, a value from 0 to 255, such as a file or an \
      argument holds. It compares only with another byte (`==`, `!=`): `b == \
      to_byte(\"-\")`. A byte's literal is a bit-pattern literal of at most 8 bits, \
      written as a constant's value (R108): `constant DASH__BYTE := 0x2D;`, or an item of \
      a constant array of bytes; a whole-number literal is not a byte (LN-919). \
      `to_byte(x)` makes one from a whole number in 0..255 or a character, \
      `to_count(b)` gives its value (range 0 .. 255), and `to_bits8(to_count(b))` its bits \
      for bit-pattern work. A byte is not a number to compute with, nor a bit pattern, nor \
      a character (text is 7-bit ASCII, R21), so arithmetic, bit operators, and stores \
      between a byte and those are refused, and so is a byte given to a built-in other than \
      `to_count`: `to_bits8(b)` is an error, and `to_bits8(to_count(b))` gives its bits \
      (LN-916).",
    ),
    (
        "L0836",
        "An encoding of a choice",
        "A choice's members have no numbers of their own (R80): where a value leaves the \
      program, an encoding declared in a recipe gives each member its outside value, one \
      line each, written `:=` as in a keyed list (LN-301). The boundary `exit_code` is the \
      status a process exits with, read when the main procedure gives a member of the choice (R122, \
      L0631):\n\n\
      encoding head_status exit_code {\n    SUCCESS__HEAD_STATUS := 0,\n    \
      FAILED__HEAD_STATUS := 1,\n}\n\n\
      The choice (or record, L0890) must be declared; every member is listed exactly once, \
      one per line, each with its code written out (recipes have no constants), in any \
      order; and a type has one encoding at each boundary. An exit code lies in 0 to 255, \
      since operating systems keep 8 bits of it, and members may share one. Any other \
      boundary is a bit encoding's (a bus, a register): a code is the raw bits of a choice \
      field, written in binary or hex (L0837), so each code is written once, and `null := \
      0b11,` names a code that decodes to `null` in a nullable field (LN-276):\n\n\
      encoding wheel_direction chassis_can {\n    STANDSTILL__WHEEL_DIRECTION := 0b00,\n    \
      FORWARD__WHEEL_DIRECTION := 0b01,\n    REVERSE__WHEEL_DIRECTION := 0b10,\n    null := \
      0b11,\n}\n\n\
      `is` for `:=` is refused with the fix. Ada's representation clause, `for Head_Status \
      use (Success => 0, Failed => 1);`, is the model: the values are declared apart from \
      the type, where C's `enum { A = 0 }` and Rust's `#[repr(u8)] enum S { A = 0 }` \
      number the type itself.",
    ),
    (
        "L0837",
        "A code written in the wrong base",
        "A choice's code at a bit boundary (a bus, a register) is raw bits, so it is written \
      in binary or hex, never in decimal (LN-985): `PARK__GEAR_STATE := 0b00,`, `null := \
      0b11,`, or `0x3`. Binary is preferred, and the help writes it as wide as the \
      encoding's widest code, so the codes line up with the field's bits. An exit code is a \
      process status number, not bits, so it is written in decimal: `SUCCESS__HEAD_STATUS := \
      0,`. Bit positions and lengths (`bits[first + 16 .. first + 23]`), a frame's size \
      (`byte[8]`), and an `offset` are counts and values in the field's unit, not raw \
      bits, and stay decimal. DBC files write value tables in decimal, and C enums take any \
      base; Lane makes the base say what the number is, as its byte literals are always hex \
      (LN-919).",
    ),
    (
        "L0839",
        "A map's update of a key that may be missing",
        "A map's key is added with `add`, and updated by a store (LN-1524): `m := m.add(k, \
      v);` adds a missing `k` with the value `v` (adding a present one is L0878, LN-1550), \
      and `m[k] := v;` only updates a key that is in the map. So the store needs the key known present, \
      as a lookup is (L0815): after `m.contains(k)` is true, after `m[k] is not null`, after \
      `m := m.add(k, v);`, or inside a `for k in m` that never assigns `m` whole. Counting \
      words: `start context_new if not seen__word_to_count_i_map.contains(w__word) { \
      ... } end context_new;` adds the key with 0 first, and then \
      `seen__word_to_count_i_map[w__word] := ... + 1__count_i;` updates it. Writing the store first, where the key may be missing, is \
      this error, since a store that silently adds a key hides a key misspelled or never \
      expected. A run that reaches an update of a missing key anyway stops (L1026).",
    ),
    (
        "L0838",
        "A flag compared with `==` or `!=`",
        "A flag is a condition already, so it is tested as it is, never compared with `true` \
      or `false` (LN-144): write `p__flag`, not `p__flag == true`, and `not p__flag`, not \
      `p__flag == false`. Two flags are not compared with `==` or `!=` either: they differ \
      by `xor`, so `a__flag != b__flag` is `a__flag xor b__flag`, and `a__flag == b__flag` \
      is `not (a__flag xor b__flag)`. One way to say each thing, and no `== true` that \
      reads as if a flag could be something else. MISRA C:2012 rule 14.4 asks for an \
      essentially Boolean condition in C for the same reason; Ada and Rust allow `= True` \
      and leave it to linters (`clippy::bool_comparison`).",
    ),
    (
        "L0890",
        "A bit encoding's frame: its shape, byte order, and bit numbering",
        "An encoding of a record is a bit layout at one boundary (LN-207): the record stays \
      ordinary, and the encoding says where each field's bits are in a frame. Its first \
      three lines say what the frame is, each once and in this order: its shape, `byte[8]` \
      for 8 bytes (1 to 65_536); its byte order, `LEAST_SIGNIFICANT_FIRST__BYTE_ORDER` or \
      `MOST_SIGNIFICANT_FIRST__BYTE_ORDER`; and its bit numbering, \
      `ZERO_IS_LEAST_SIGNIFICANT__BIT_NUMBERING` or \
      `ZERO_IS_MOST_SIGNIFICANT__BIT_NUMBERING` (words of the encoding, spelled as \
      members of `byte_order` and `bit_numbering` are). Lane never assumes either, and never takes the \
      target's (LN-274):\n\n\
      encoding wheel_speed chassis_can {\n    byte[8],\n    \
      LEAST_SIGNIFICANT_FIRST__BYTE_ORDER,\n    ZERO_IS_LEAST_SIGNIFICANT__BIT_NUMBERING,\n    \
      braking__flag := bits[first],\n    direction__wheel_direction_n := bits[first + 1 .. first + 2],\n    \
      speed__sixteenth_kilometres_per_hour_i := bits[first + 3 .. first + 14],\n    \
      unused := bits[first + 15 .. last],\n}\n\n\
      The numbering says where each position is: position p is in byte p / 8, at bit p mod \
      8 counted from the byte's least significant bit or from its most significant. The \
      byte order says which end of a field's run is its most significant bit: with \
      `LEAST_SIGNIFICANT_FIRST` the run's first position holds the field's least \
      significant bit, with `MOST_SIGNIFICANT_FIRST` its most significant. All four pairs \
      are allowed. `LEAST_SIGNIFICANT_FIRST` with `ZERO_IS_LEAST_SIGNIFICANT` is Intel order \
      (DBC `@1`), and `MOST_SIGNIFICANT_FIRST` with `ZERO_IS_MOST_SIGNIFICANT` is Motorola \
      and network order (DBC `@0`, RFC diagrams); in the two mixed pairs a field's bits run \
      against its bytes' own order, as in a bit stream sent least significant bit first. \
      Positions are Lane's own: a DBC Motorola start bit s is position 8 * (s / 8) + 7 - s \
      mod 8. Ada separates the two the same way (`Bit_Order`, and GNAT's \
      `Scalar_Storage_Order`), `packed_struct` writes `bit_numbering` and `endian`, and C \
      leaves both to the compiler.",
    ),
    (
        "L0891",
        "Where a field's bits are",
        "Each line of a record's bit encoding places a field, or reserved bits, on a run of \
      the frame's positions, written as a view is (R84, R99): `bits[first + 3 .. first + \
      14]` is 12 bits from position 3, `bits[first]` and `bits[last]` one bit, \
      `bits[first + 15 .. last]` the bits from 15 to the end, all in the encoding's bit \
      numbering (L0890). Numbers are written out, since recipes have no constants. Every \
      run lies inside the frame (a `byte[8]` frame has positions 0 to 63); no two lines \
      share a bit, as no two branches of an `on` share a member; and every bit belongs \
      to a field or to a `unused` line (LN-278), so nothing about the frame is left to \
      guess. Unused bits are written 0 by `encoded` and ignored by `decoded`, as DBC's \
      unused bits and SVD's reserved bits want: a receiver that refused a frame with a 1 \
      there would break when the sender adds a signal. A bit that must be checked is a \
      field the program compares. Ada's representation clause and SVD check overlap the \
      same way; C's bit-fields leave the layout to the compiler, and Erlang's bit syntax \
      takes positions from the order of its segments.",
    ),
    (
        "L0892",
        "A field's values and its bits",
        "Each field placed in a bit encoding must fit its bits, and every raw value its bits \
      can hold must decode (LN-276), so `encoded` never loses a value and `decoded` can't \
      fail. By kind:\n\
      - a flag takes one bit; a `byte` 8; a `bits8`, `bits16`, or `bits32` its own width;\n\
      - a whole number (`_i`) takes up to 62 bits, and its declared range is exactly the \
      values its raw patterns hold: 0 to 2^w - 1 for w bits, or -2^(w-1) to 2^(w-1) - 1 \
      with `TWOS_COMPLEMENT__SIGNEDNESS` after the place, each moved by an `offset`, the \
      value a raw 0 stands for (a bias such as a prescaler's +1, LN-277). A range wider \
      than the bits doesn't fit; a narrower one leaves raw values with no meaning. A range \
      with negative values says how they are stored; `UNSIGNED__SIGNEDNESS` is what no \
      word means, so it isn't written;\n\
      - the scale is the field's unit, never a factor on the line: a field in \
      `sixteenth_kilometres_per_hour` (`unit sixteenth_kilometres_per_hour equals 1/16 * \
      kilometres_per_hour;`) holds the raw count, and converts where it is stored (R25);\n\
      - a choice uses the choice's encoding at the same boundary (L0836): each code fits \
      the bits, and every raw value is a member's code or a `null` code, which needs a \
      nullable field (`_n`);\n\
      - a number has no `null` code (LN-647): a code the sender reserves for \"not \
      available\" (DBC's 0xFFF in 12 bits) is a value of a plain whole-number field whose \
      range is all its bits hold, and the program compares it with the code where the frame \
      is read and gives its own nullable its value. A nullable number field (`_i_n`) is \
      refused, and the help writes the pattern out for it:\n\n\
      constant OIL_NOT_AVAILABLE__KILOPASCALS_I := 0b1111_1111_1111;\n\
      return null if frame__engine_frame.oil__kilopascals_i == \
      OIL_NOT_AVAILABLE__KILOPASCALS_I;\n\n\
      The constant is a whole number written in binary, as a whole-number constant's value \
      may be (LN-994), so the compare is plain.\n\n\
      Fixed-point and other numbers, readings, records, text, arrays, and `bits64` can't be \
      placed yet. Ada and SVD check that a field fits its bits; DBC and C don't check that \
      every raw value means something.",
    ),
    (
        "L0893",
        "A bit encoding lists every field once",
        "A record's bit encoding has one line for each field of the record, in any order, \
      and nothing else but its frame lines (L0890) and `unused` lines: an encoding can't \
      drop a field, or name one the record doesn't have, or give a member a value (that is \
      a choice's encoding, L0836). A choice field needs the choice's own encoding at the \
      same boundary, which gives each member its code. One record may have an encoding at \
      each boundary: an Intel bus and a Motorola bus, a register and its test bench.",
    ),
    (
        "L0894",
        "`encoded` and `decoded`",
        "`encoded(value, boundary)` gives the frame a record is at a boundary, a `byte` array \
      of the encoding's size, and `decoded(frame, boundary)` gives the record a frame holds \
      (LN-279). The boundary is named at each use, and the record must have an encoding \
      there (L0890):\n\n\
      constant WHEEL__WHEEL_SPEED := decoded(message__byte, chassis_can);\n\
      constant FRAME__BYTE := encoded(WHEEL__WHEEL_SPEED, body_can);\n\n\
      `decoded` takes its record's type from where its value goes, as every value's type \
      comes from a name: it is the whole value of a declaration, an assignment, or a \
      `return`. `encoded` reads the record's type from the value: a name, a field, a call, \
      or a record literal, never `null`. A frame of another length stops the program \
      (L1013). Every raw value decodes (L0892), so `decoded` can't fail otherwise. The \
      compiler writes the shifts and masks as Lane functions, which every engine and \
      native code run alike; `lane ir` shows them. `encoded` and `decoded` are built-in \
      names.",
    ),
    (
        "L0817",
        "`null :=` discards a function's result",
        "`null := f(...);` deliberately ignores the result of a function call (it replaces \
      L0612 for that call). The right side must be a call to a function, or to a procedure \
      that gives a result; a procedure that gives nothing has no result to discard, so call \
      it directly. The language's methods (R92) change \
      nothing, so there is nothing to discard from them: to remove an item, write \
      `q := q.without_first();`.",
    ),
    (
        "L0819",
        "Named text type",
        "A recipe may name a text of a fixed length (R95): `type wire_name is text[2__count_i];`. \
      A value whose unit is `wire_name` (`target__wire_name`) is then text of exactly 2 \
      characters, padded with spaces, and takes no representation letter. The name is \
      lower case like every type (L0906 warns otherwise, LN-1317), as it is where it is \
      a unit; it can't look like a built-in unit (`text`, `flag`, `bits32`, \
      ...), a representation letter (`_i`, `_n`), or a collection kind (`_queue`, `_set`, \
      `_map`), and the size is a positive whole number. Only text types can be named for \
      now; ranged numeric types come later.",
    ),
    (
        "L0820",
        "Collection declaration",
        "A collection is an ordinary variable whose name ends with its kind (R92): \
      `variable todo__point_queue[256__count_i] := {};`. The one number in brackets is its \
      capacity, a positive constant: all memory is static (R5). It starts empty (`{}`), \
      with its items one per line (a queue or set), or as a copy of another collection of \
      the same kind. A map starts empty; add entries with `m := m.add(key, value);`. A \
      collection is one value: a parameter takes no brackets (the capacity travels with \
      it), and collections can't be record fields or array elements yet.",
    ),
    (
        "L0821",
        "Collection item types",
        "A collection's name says what it holds (R95): `todo__point_queue` holds `point` \
      records, `seen__count_i_set` whole numbers, and `signals__wire_name_to_count_i_map` \
      maps `wire_name` keys to `count_i` values (the key type comes before `_to_`). Items \
      are records, choices, named text types, numbers, characters, flags, or bit \
      patterns. They can't be nullable (`first()` and `last()` give null when there is nothing), \
      can't be collections, and can't be plain `text` (name a length with \
      `type wire_name is text[2__count_i];`). Set items and map keys are kept sorted (R88), so they \
      must be exact: no `_q`, `_r`, or `_f`.",
    ),
    (
        "L0822",
        "Collection method",
        "Collections have the same methods (R92), and none of them changes the collection: \
      a change is an assignment (R37). `q := q.add(x);` puts an item at the end of a \
      queue or in its place in a set (a map's is `m := m.add(key, value);`, LN-1524). `first()` / \
      `last()` give the first or last item, or null when empty; `q := q.without_first();` \
      / `q := q.without_last();` remove it (an empty collection stays empty). \
      `index_of(x)` gives an item's position in a set, or null; `contains(x)` gives a \
      flag: whether a set holds the item or a map the key. First means oldest in a queue \
      and smallest in a set or map; on a map `first()` and `last()` give the value. \
      `size()` is the item count and `.capacity()` the capacity (R58). With the same variable \
      on both sides, `q := q.add(x);` and `q := q.without_first();` change `q` in place, \
      by rule (LN-312), so they cost no copy. The old `take_first()` / `take_last()` / `peek_first()` / \
      `peek_last()` are gone: read with `first()`, then remove with `without_first()`. Only \
      a map is indexed (`m[key]`, which gives a nullable value), and its values are \
      replaced as a whole.",
    ),
    (
        "L0823",
        "View misuse",
        "A view (R84) is a window into an array: `line__text[first + at__count_i .. first + \
      at__count_i + WIDTH__COUNT_I - 1__count_i]` is the `WIDTH__COUNT_I` elements \
      from `at__count_i` after `first`, and `line__text[first + at__count_i .. last]` \
      runs to the end. An array of more dimensions names the ones a view fixes or narrows \
      (R56), in any order: a position drops its dimension, a range keeps it, and a \
      dimension the view doesn't name is kept whole (LN-2600): `grid[x: first + 2__count_i \
      .. first + 4__count_i][y: first + 4__count_i .. first + 8__count_i]` is a 3 by 5 \
      block, `grid[y: first + 2__count_i]` a column, `grid[x: first + 2__count_i]` a row. \
      `all` is not written in an index, so each view is written one way: `grid[x: \
      all][y: first + 2__count_i]` is this error, whose fix drops the bracket, `grid[y: \
      first + 2__count_i]`, and so is `[x: first .. last]`; naming no dimension but whole \
      ones is the array itself. On a one-dimensional array, `x[all]` is refused the same \
      way: the array is `x`. `{ all := 0 }`, which fills every element, is another use of \
      the word and stays. A view is read \
      where it is written: passed to a parameter with as many dimensions (`b[x:][y:]` \
      for a block, with the same names) or a text method, looped over with `for` (row by \
      row: each item is a row of the view, or an element of a one-dimensional view), \
      compared with `==` / `!=` (same lengths), or copied into an array of its shape on \
      the right of `:=` (into text, where its capacity holds it). A view of a variable's \
      array may be the place of `:=`, which writes the array's elements in place: \
      `grid[x: first + 2__count_i .. first + 4__count_i][y: first + 4__count_i .. first \
      + 8__count_i] := { all := 0 };`, an array or view of the same shape, or a list \
      when its lengths are constants. A constant in a block may hold a view for the rest \
      of the block (LN-1103): `constant LINE__TEXT := input__text[first + at__count_i .. \
      last];` has the view's shape and lengths, its brackets worked out and checked \
      once, and it is the view as it was when declared: if the block writes the array \
      later, the constant holds a copy, as large as the array; otherwise it reads the \
      array in place (`lane ir` shows `declare_view ... in place` or `copied`). A view \
      can't be stored in a variable, a field, or a file-level constant, returned, or \
      made from a single value, and a view of a parameter, a constant, or a call's \
      result can't be assigned to. Its bounds are checked when it is made (L1001).",
    ),
    (
        "L0824",
        "Text method",
        "The text helpers work on text, a named text type, a view of one, or the result \
      of a function named as text (`__text`, `__character`, or a named text type) (R85 \
      call style): `t.starts_with(other)` gives a flag, `t.find(other)` the first \
      position and `t.find_last(other)` the last (`_i_n`, or null), and `t.parse_integer()` reads an optional sign (`-` or `+`) and digits from the \
      start (null if there are none). `other` is text or a single character. Trailing \
      spaces are padding, so they never match: `\"ab  \".find(\" \")` is null, and a text \
      pattern's own trailing spaces are dropped. A character such as `\" \"` matches \
      itself.",
    ),
    (
        "L0825",
        "No null default",
        "Lane has no null default and no shorthand for one (R91): no `??` as in C# and \
      JavaScript, no `?:` as in Kotlin (LN-1521), and `otherwise` was removed, \
      because `x otherwise 0` silently turns \"absent\" into a plausible value, and a \
      missing comma in a line of input became position 0 without a word. Handle the null \
      case where it happens, in one of three ways:\n\
      - act on both cases, when absence means something: `start context_x on x { null { \
      ... } not null { ... } } end context_x;`; inside `not null`, `x` is present (R81, \
      R82);\n\
      - or guard it, when absence means the input is malformed or the work is done: \
      `leave context_x if x is null;`, `restart context_x if x is null;`, or, in a \
      function, `return null if x is null;` (the result is nullable then). After the \
      guard, `x` is known present for the rest of the block;\n\
      - or, when a value is right for the null case, give a variable that value where it \
      is null: `start context_x if count__count_i_n is null { count__count_i_n := 0; leave \
      context_x; } end context_x;`; after it, `count__count_i_n` is present (LN-1522), and \
      a reader sees the default where it is chosen.\n\
      A guard or `on` covers a name, or a map's lookup with a plain key (`m[k]`, L0815): \
      copy a call's result or an array element into a constant first (`constant \
      COMMA__INDEX_I_N := line__text.find(\",\");`). When a value is genuinely right for \
      the null case (a count of things not seen is 0), write it in the `null` branch, or \
      in the context that gives the variable its default, where a reader can see the \
      decision.",
    ),
    (
        "L0826",
        "`first` or `last` outside an index",
        "`first` and `last` are the first and last positions of what is indexed (R99): \
      `x[first]`, `x[first + i]`, `x[last]`, `x[last - 1__count_i]`, `grid[x: first + \
      i][y: last]` (each dimension its own), and a view's start, `line__text[last - \
      WIDTH__COUNT_I + 1__count_i .. last]`. `last` is the last position: on an array, \
      its length minus one; on text, its last character in use (LN-231), since positions \
      are only inside the used part (`.used()` characters of `.capacity()`). They are \
      written only inside the brackets they belong to: they are positions, so a view to \
      the end ends at `last` (`x[first + i .. last]`), and a collection has no positions \
      (its first and last items are `first()` and `last()`, and a map is indexed by \
      key). A position before `first` or after `last` is an error (L1001), never a \
      wrap-around: there are no negative indices.\n\
      They are written once, as the anchor: the count after it is a count, so it holds \
      neither (`x[first + (first + w)]` counts from `first` twice, and `x[last - (first \
      + 1__count_i)]` mixes two anchors). Write the count alone: `x[first + w]`, `x[last \
      - 1__count_i]`. A position inside another index is that index's own (`x[first + \
      y[first]]`).",
    ),
    (
        "L0827",
        "A position is written from an anchor",
        "Every index and every view's start is written relative to an anchor (R99), so \
      there is no 0-or-1 question and the reader sees where counting starts:\n\
      - `first`, the first position: `x[first]`, `x[first + i]`, `grid[x: first + i][y: \
      first + j]` (each dimension its own, R56);\n\
      - `last`, the last position: `x[last]`, `x[last - 1__count_i]`; in text, the last \
      character in use (`.used()` is no longer an anchor, L0246);\n\
      - a position held in an `index` value: `x[at__index_i + 1__count_i]`.\n\
      A context's pass number is a count, not an anchor (LN-316): `x[first + \
      loop_walk.restarts()]`, `x[first + loop_walk.restarts() + 1__count_i]`, never \
      `x[loop_walk.restarts()]`, so nobody needs to know that it starts at 0.\n\
      After the anchor come optionally counts, each after `+` or `-`: a chain of `+` and `-` \
      reads left to right (R14, LN-1655), so `x[first + y + 1__count_i]`, `x[first + w - \
      1__count_i]` and `x[(first + w) - 1__count_i]` are one position, an index minus a \
      count (LN-1648). A count with another operator is in parentheses: `x[first + (y * \
      WIDTH__COUNT_I)]`. The anchor is written once and first: `x[first + w - 1__count_i]`, \
      never `x[first + (first + w) - 1__count_i]` (L0826). A bare number \
      or name is not a position: `x[0]` is \
      `x[first]`, `x[i]` is `x[first + i]`, and `x[x.capacity() - 1]` is `x[last]`. A view's \
      start is anchored too, `line__text[first + at__count_i .. first + at__count_i + WIDTH__COUNT_I - 1__count_i]`, but its length is a count. \
      An array's size (`variable x[10]`) is a capacity, and a map's key (`m[\"ab\"]`) is \
      a key, so neither has an anchor. Positions that `find` and `index_of` give are \
      `index` values (LN-1013), their own anchor: `line__text[COMMA__INDEX_I + 1__count_i .. last]`, \
      never `line__text[first + COMMA__INDEX_I]`, which adds two positions (L0716).",
    ),
    (
        "L0828",
        "Arrays indexed by a choice",
        "An array's dimension may be a choice instead of a size (R102): \
      `constant RIGHT_OF__HEADING[heading] := { NORTH__HEADING := EAST__HEADING, ... };` \
      or `variable registers__count_i[register] range ? := { all := 0 };`, also a record field's \
      (`registers__count_i[register];` in a recipe). It has one element per member. A list \
      names every member exactly once, one `MEMBER := value,` per line (a missing, \
      repeated, or foreign member is an error that lists them, as with `on`); `{ all := v }` \
      fills it. It is indexed with a value of that choice, `x[kind__gate]`, never with a \
      position (`first`, `last`, ... don't apply, R99), and has no views. Any other array \
      is indexed by position, so a choice can't index it, and its list doesn't name \
      members. A for-each visits the elements in the choice's member order. A collection's \
      capacity is a number, not a choice.",
    ),
    (
        "L0829",
        "Outcome payloads",
        "An outcome (R38) is declared in a recipe: `outcome parsed_line { WIRE__PARSED_LINE \
      gives instruction__instruction, MALFORMED__PARSED_LINE, }`, one member per line with a \
      trailing comma, members named like a choice's (`NAME__OUTCOME`, L0804). A member gives \
      no value, one named like a record field, or several in parentheses. A payload may be a \
      collection, with its capacity in brackets as a declared collection has (LN-1105): \
      `RANGES__PARSED_RANGES gives ranges__ip_range_set[1_000__count_i],` gives a parsing function's \
      result, or `MALFORMED__PARSED_RANGES`; building the member copies the collection in, \
      and `on` reads it in its member's branch like any payload. A payload can't be plain \
      `text` (declare a named text type, `type wire_name is text[2__count_i];`), and each member's \
      payload has its own name, since the payload is read by that name.",
    ),
    (
        "L0830",
        "Building an outcome",
        "A member with a payload is built with that one value: `WIRE__PARSED_LINE(next__instruction)`. \
      A member without one is written alone, without `( )`: `MALFORMED__PARSED_LINE`. The \
      value goes where the payload's name says, like a record field, converting units as a \
      stored value does (R25).",
    ),
    (
        "L0831",
        "Payload outside its branch",
        "A payload is readable only inside its member's own branch of an `on` over the outcome \
      (R38), as a field of the value `on` acts on: \
      `start context_line on line__parsed_line { WIRE__PARSED_LINE { x := \
      line__parsed_line.instruction__instruction; ... } MALFORMED__PARSED_LINE { ... } } end \
      context_line;`. Reading it anywhere else, in a branch shared by several members, or \
      after the outcome may have been assigned again in that branch, is this error. A payload \
      is read-only: build a new outcome instead of changing one.",
    ),
    (
        "L0832",
        "Outcomes are handled with `on`",
        "An outcome says whether something worked, so it is read only with `on`, which handles \
      every member exactly once (R38, R81). It can't be compared with `==` or `!=` (nor can a \
      record holding one), tested with `is null` (it is never null, and no outcome name is \
      nullable), printed, kept in a collection, or discarded: a function's outcome must be \
      used (`null :=` doesn't apply), and a built outcome must be stored, returned, or passed \
      on. Failures are outcomes; ordinary absence (a `find` with no match) is a nullable value \
      (R82).",
    ),
    (
        "L0833",
        "A set's order",
        "A set is sorted (R88). Without an `order` clause its items are ascending: numbers \
      numerically, text by ASCII, records field by field in declaration order. A set may \
      choose its own order instead (R103), after its name and capacity:\n\
      \n\
      variable common__letter_count_set[26] order (count__count_i descending, letter__character ascending) := {};\n\
      variable seen__count_i_set[100] order (descending) := {};\n\
      \n\
      - A set of records names every field of the record exactly once, each with \
      `ascending` or `descending` (neither is assumed), so items that differ in any field \
      are different items. The first field decides, then the next, and so on.\n\
      - A set of single values (numbers, characters, a named text type, a choice) gives \
      one direction and no field: `order (descending)`.\n\
      - An `order` identical to the default (every field ascending, in declaration order, \
      or `order (ascending)`) is an error: leave it out.\n\
      - Only a set takes `order`. A map's keys are always ascending, and a queue keeps the \
      order its items were added in.\n\
      - The order is part of the set's type: a set is assigned, copied, passed, or returned \
      only where a set with the same order is expected. A parameter or a function's result \
      writes it too: `procedure show(tallies__letter_count_set order (count__count_i \
      descending, letter__character ascending))`, `function top__letter_count_set(...) order \
      (...)`.\n\
      It applies everywhere the set is ordered: `first()`, `last()`, `without_first()`, \
      `without_last()`, `contains`, `index_of`, printing, and iteration. A set read with \
      `first()` and `without_first()` is a priority queue in that order.",
    ),
    (
        "L0840",
        "`use` lines",
        "Imports are written `use local common::parsing { line_length__count_i, \
      digit_value__count_i };` (R26): `local` for a module of this project (`lib` for a \
      library), the module's path from the project root, and every imported item in braces, \
      separated by commas with no trailing comma. There are no wildcards. `use` lines come \
      first in a file, before everything else, so there are no conditional imports.",
    ),
    (
        "L0834",
        "A type error certain from the program",
        "The operands of this operator, this condition, or this stored value have types \
      that can never work together, whatever the input: `\"a\" + 1`, a number as a \
      condition (`if 5`), `+` on bit patterns (they use `+%`), a built-in given an \
      argument of a type it never takes (`to_count(c__character)`, or a flag to \
      `write_output`), an argument of another kind than its parameter's name says (a \
      number or a flag passed to `symbol__character`, a character to `n__count_i`, \
      LN-1567; a byte is L0835), a bit-pattern literal too wide for its name, a bit pattern stored \
      in a whole number (`x__count_i := LOW_BYTE__BITS32;`; a whole number written in \
      hex carries its name, `constant MASK__COUNT_I := 0xFF__count_i;`, LN-994), or a \
      single value as an array's starting value (`variable g__count_i[x: 2__count_i][y: \
      2__count_i] range ? := ZERO__COUNT_I;`: write `{ all := ZERO__COUNT_I }` to fill \
      it). `lane run` would stop here with L1010 or L1017 every time it got here, and a \
      native program would contain a stop that can never do anything else, so it is \
      reported when checking (R100: no code that can never run). The types come from the \
      names' units and the literals; an expression whose type isn't certain (a name \
      without a unit, a call, a field) is left to run time.",
    ),
    (
        "L0841",
        "Project root",
        "`use` reads modules from the project root: the nearest folder at or above the program's \
      that holds a `lane.bakery` file (R34, R48). An empty bakery, or one of only comments, \
      means every default (L0883 gives its form). Create one in the project's top folder. \
      Recipes apply to their folder and every folder below it, up to the root.",
    ),
    (
        "L0842",
        "Module not found",
        "`use local common::parsing` reads `common/parsing.lane` (the module's body) and \
      `common/parsing.liner` (its spec, R43) from the project root. Both files must exist. \
      `use lib geodesy::distance` reads `distance.lane` and `distance.liner` from the folder \
      of the dependency `geodesy`, which the root bakery pins (`dependency geodesy {`, \
      `dependencies/geodesy/` unless its `directory` says otherwise); the first word is the \
      dependency and the rest the module.",
    ),
    (
        "L0843",
        "Not public, or imported twice",
        "Only what a module's `.liner` lists is public: its constants, the signatures of its \
      functions and procedures, and the types and units it declares (LN-664). Everything else \
      in the body, and the types of the module's own recipes, are private to the module. Each \
      item is imported once.",
    ),
    (
        "L0844",
        "Import cycle",
        "Modules may not import each other in a circle (`a::b -> c::d -> a::b`), directly or \
      through other modules. Move what both need into a third module that imports neither.",
    ),
    (
        "L0845",
        "Unused import",
        "Every imported item must be used in the file that imports it (R26). An imported type \
      or unit is used when a name in the file, or an item it imports, relies on it: \
      `leg__nautical_miles_q` uses `nautical_miles`. Remove the ones it doesn't use, and a \
      `use` line that lists nothing used.",
    ),
    (
        "L0846",
        "Imported name clashes",
        "An imported name may not be the name of an item declared in the importing file, or of \
      an item imported from another module. Names ignore case (R28), so `LIMIT__COUNT_I` and \
      `limit__count_i` clash. Rename the local item, or leave the clashing item out of the \
      `use` line. A type or unit imported from a `.liner` (LN-664) may not share a name with \
      one a recipe the file reads declares: a type's name is part of every value of it \
      (`leg__nautical_miles_q`), so it can't be told apart by module as Ada's \
      `Geodesy.Distance` is. If the two mean the same, remove the recipe's declaration and \
      use the imported one; if they differ, rename one. An item renamed with `as` (R119, \
      LN-668) is checked by its new name, its only name in the file, so `use local a { \
      LIMIT__COUNT_I as MAX__COUNT_I };` beside the file's own `LIMIT__COUNT_I` is no clash.",
    ),
    (
        "L0847",
        "Two versions of one package",
        "A build holds one version of each package (LN-470). Every dependency of a build is \
      pinned in the root bakery, once, and every dependency a dependency pins must be pinned \
      there at the same version. If two packages need different versions of a third, the \
      build stops and names both, and you resolve it yourself, in this order: find versions \
      of the two whose dependencies agree (often a newer release of the one that asks for the \
      older version); or, in a pinch, open one of them and change the version it asks for, \
      and check that it still builds and passes its tests; or, last, vendor a second copy of \
      the third package under another name, a dependency with `copy_of` (`dependency \
      geodesy_1_9 {` with `copy_of: geodesy,` and `directory: \"vendor/geodesy_1_9\",`), and \
      import that copy by its own name (`use lib geodesy_1_9::distance`), so its types are \
      visibly not the first copy's and can't be mixed with them. A copy may be edited, so \
      its hash is its own. npm installs both versions silently, side by side; Cargo links \
      both and lets their types clash at compile time; Go modules and Maven pick one version \
      for you; Alire refuses, as Lane does. Lane picks none and hides nothing.",
    ),
    (
        "L0883",
        "The bakery's form",
        "The bakery, `lane.bakery`, is blocks of `key: value` pairs (LN-520), read by Lane's \
      own lexer: a block is its kind, its name, and its pairs in braces, one pair per line, \
      each with a comma, the closing `}` on its own line:\n\
      \n    project flight_log {\n        version: \"1.4.0\",\n        lane: \"0.0.1\",\n    }\n\n\
      The kinds are `project` (its name, `version`, and the exact `lane` version), \
      `dependency` (`version`, `sha256`, and `copy_of`, `directory`, `url`), `format` \
      (`base`, `places`, `rounding`, `grouped`, `separator`, `width`, `align`, `sign`, \
      `digits`, `unit`; \
      L0340 gives each one's values and default), `target` (`system`, `memory__mebibytes`, `stack__kibibytes`, \
      `chip`, its chip's target file, L1263, and the timing model: `cycles_per__<unit>`, \
      `cost_<opcode>`, and `budget_<function>`, a function's time on this chip, LN-1315), `program` \
      (named by its file's path with `::`, `program tools::compare_routes`, its `main`, and \
      the `target` it runs on), \
      `limits` (`nesting`, `operators`, `dimensions`), `lints` (`cyclomatic`, \
      `statements`, `parameters`, `context_depth`), and for a program with tasks (whose \
      `program` block names its `clock` instead of a `main`) `task` (`step`, `initial`, \
      `every` and `offset`, or `on` and `separation`, then `deadline` and `budget`), \
      `interrupt` (`step`, `initial`, `vector`, `separation`, `deadline`, `budget`), \
      `shared` (`initial`, `outside`), `channel` (`capacity`, `outside`), and `device` \
      (`register`, L1263); a time is a \
      named number, `every: 10__milliseconds_i,` (LN-1260) \
      (LN-500 to LN-512). The scheduling words name no block (LN-512), and there is no \
      priority to write (LN-506). `limits` and `lints` have no name. A \
      value is text in quotes, a whole number, `true` or `false`, or a name. There are no \
      expressions and no constants: the bakery holds data, never a build script (R34). \
      Every key has a default, so an empty bakery is valid. Each kind and key is written \
      once; a misspelt one names the nearest. There are two profiles only, development and \
      proven (`--checks none`), so there is no `profile` block (LN-524).",
    ),
    (
        "L0884",
        "A bakery value out of its range",
        "Each bakery value is checked against its key: a version is three whole numbers, \
      `2.1.0`, exact (R119: no ranges, no `^` or `~`, no `latest`); a hash is 64 lowercase hex \
      digits, written by `lane fetch`; a `directory` is a relative path inside the project; \
      a `system` is one Lane builds for (`windows-x86-64`, `linux-x86-64`); \
      `memory__mebibytes` is 1 to 1536; `dimensions` 1 to 8, `nesting` 1 to 4096, and \
      `operators` 1 to 100_000; a format's `base` is 2, 8, 10, or 16, its `places` need base \
      10, as does its `unit`; its `rounding` needs `places` or a `unit`; its `align` needs \
      a `width` and is `left` or `right`; its `sign` is `negative` or `always`; its \
      `digits` are 1 to 64; and its `separator` is `\"_\"`, `\",\"`, `\"'\"`, or `\" \"`, \
      never `\".\"` (the decimal point), needs `grouped: true`, and other than `_` needs \
      base 10 (LN-961). A `task`, `interrupt`, `health`, `shared`, or `channel` block's \
      `program` names a `program` block with a `clock`, the program with tasks it belongs \
      to (LN-1261), so one project holds several, each with names of its own.",
    ),
    // Device registers (LN-560 to LN-563, LN-573): the target file, the
    // wiring, and `read_device` and `write_device` (`devices/`).
    (
        "L1260",
        "A target file's form",
        "A target file describes one chip (LN-560): where its registers are, how wide, and \
      the records a read gives and a write takes. It is written in the bakery's form, \
      blocks of `key: value` pairs, one per line, each with a comma, and named by a bakery \
      `target` block's `chip` key. It holds one `chip` block (`core`, `widest_access__bits`), \
      and `region` (`start`, `size__kibibytes`, `writable`, `cached`, `dma`), `peripheral` \
      (`base`, `description`), and `register` blocks. A register gives its `address`, \
      `width__bits`, `access` (`read_write`, `read_only`, `write_only`), `reset` value, and \
      the `encoding` boundary its records are encoded at, then `reads` and `writes`, the \
      records, and may say `read_clears: true`, `set_and_clear: true`, or `owner: runtime`. \
      Every key a register needs is written: nothing has a default, since a reviewer \
      compares each line with the datasheet. Addresses, bases, and reset values are bit \
      patterns in hex, `0x4000_0000`; widths and sizes are whole numbers. `lane import \
      svd` writes a target file from the vendor's SVD file. A key that is not a key of its \
      block, a key written twice, a required key left out, or a value of the wrong kind is \
      this error; the bakery's grammar errors (a missing `:` or `,`) are L0883.",
    ),
    (
        "L1261",
        "A target file's value out of its range",
        "Each value in a target file is checked against what a register can be: a width of \
      8, 16, 32, or 64 bits, and no wider than the chip's `widest_access__bits` (a wider \
      register would be read in two accesses and could tear: describe it as two registers, \
      read high, low, and high again, section 5.2 of the hardware proposal); an address \
      that is a multiple of the width in bytes, so one aligned access reaches it; a reset \
      value that fits the width; `reads` for a register that can be read and `writes` for \
      one that can be written, and no other (LN-562); `set_and_clear` only on a write-only \
      register; `owner: runtime` and no other owner; and a `peripheral` the file declares, \
      below the register's address.",
    ),
    (
        "L1262",
        "Registers that overlap",
        "No two registers share a byte, so each access reaches exactly one register, and no \
      two regions, peripherals, or registers share a name. A register at `0x4000_0002`, 16 \
      bits wide, overlaps a 32-bit register at `0x4000_0000`. Check the addresses against \
      the datasheet, or the SVD file the target file came from.",
    ),
    (
        "L1263",
        "A device's wiring",
        "A step reaches a register through a connection parameter whose name ends `_device` \
      (LN-561, LN-573), wired by name in the bakery as shared values and channels are: a \
      `device` block names the program and the register, `device control__timer1_control_device {` \
      with `program: brake,` and `register: timer1_control,`. The program's block names \
      its target, `target: brake_ecu,`, and that `target` block names the target file, \
      `chip: \"devices/demo_mcu.target\",`. This error is a link of that chain missing or \
      wrong: a program with `device` blocks and no `target`, a target with no `chip`, a \
      target file that can't be read, a register the target file doesn't have, a register \
      the runtime owns (`owner: runtime`, LN-563), a device whose name says another record \
      than its register reads (or writes, for a write-only register), or a register whose \
      records have no encoding at its boundary, or one of another width.",
    ),
    (
        "L1264",
        "`read_device` and `write_device`",
        "A register is used only through two built-in procedures (LN-561): \
      `read_device(x_device)` gives the register's read record, and `write_device(x_device, \
      value)` writes a whole write record, every field named (LN-562): nothing is masked \
      or kept from a read behind the program's back. Each is one access of exactly the \
      register's width, in source order, never merged, split, or removed (section 4.3 of \
      the hardware proposal). A read gives a record, so it is the whole value of a \
      declaration, an assignment, or a `return`, whose name says the read record, or it is \
      discarded with `null :=`. This error is a read of a write-only register, a write of \
      a read-only one, a value of another record than the register takes, or a read \
      standing inside a larger expression. In a test program's scenario the two are the \
      device's side: `write_device` sets what the program will read, as a read record, and \
      `read_device` gives what the program last wrote, as a write record.",
    ),
    (
        "L1265",
        "Two tasks use one register",
        "One task uses each register (LN-563): a read-modify-write is safe only when nothing \
      else writes the register between the read and the write, and with one task per \
      register nothing can, with no lock and no blocking, as with one writer per shared \
      value. Other tasks that need a change send the owner a message on a channel. The \
      one exception is a write-only register the target file marks `set_and_clear: true` \
      (a GPIO set and reset register, where writing 1 changes one bit and 0 changes \
      nothing): no write depends on a read, so several tasks may write it, one pin each.",
    ),
    (
        "L1266",
        "An SVD file `lane import svd` can't read",
        "`lane import svd chip.svd` reads a CMSIS-SVD file and writes the chip's target file \
      and a recipe of its registers' records and encodings (LN-560). It reads the device, \
      its peripherals (and one `derivedFrom` another), their registers (and `dim` arrays \
      of registers), sizes, access, reset values, and fields (`bitOffset` and `bitWidth`, \
      `lsb` and `msb`, or `bitRange`), with their `modifiedWriteValues`, `readAction`, and \
      enumerated values. It refuses what it can't turn into a target file without guessing, \
      naming the line: XML it can't read, a `cluster` of registers, an array of fields, \
      enumerated values with bits that don't matter (`#1x0`), a field outside its register \
      or overlapping another, a chip not addressed by bytes, and a number it can't read.",
    ),
    (
        "L0885",
        "A dependency that doesn't match its pin",
        "Each dependency is a copy of another project, kept in this one (LN-521): in \
      `dependencies/<name>/` unless its `directory` says otherwise, under version control. \
      Its folder holds its own bakery, whose `project` block names the package (the \
      dependency's name, or the package its `copy_of` names) and the version pinned here. \
      Every dependency a dependency pins is pinned in the root bakery too, by the same name: \
      a build is flat, one copy of each package, as with Go and Alire. A build never uses \
      the network: `lane fetch` fills the folders.\n\
      Fix: run `lane fetch` to copy the pinned version from its `url`, or change the pin to \
      the version the copy is.",
    ),
    (
        "L0886",
        "A dependency's content hash",
        "The bakery pins each dependency by its version and its content hash, `sha256`, \
      beside it (LN-522; no lock file). Every build hashes the dependency's folder and \
      compares: SHA-256 over its files in the order of their paths, each file's path, a zero \
      byte, its length in 8 bytes, and its contents, leaving out names that start with `.`, \
      with line ends hashed as line feeds. A mismatch means a file changed since `lane \
      fetch` wrote the hash. Cargo, Go, Alire, and npm keep hashes in a second file; Zig \
      keeps them in the manifest, as Lane does.\n\
      Fix: restore the dependency (`lane fetch` copies it again from its `url`); or, if the \
      change is meant, make it a second copy under another name (`copy_of`) and run `lane \
      fetch` to write its own hash.",
    ),
    (
        "L0887",
        "Another Lane version",
        "The bakery's `project` block names the exact Lane version the project is built with \
      (`lane: \"0.0.1\",`, LN-523), for bit-for-bit builds and the configuration index. With \
      another compiler, a development build warns and goes on; a proven build (`--checks none`) \
      refuses. Go's `go` line, Cargo's `rust-version`, and Zig's `minimum_zig_version` are \
      minimums; Lane's is exact.\n\
      Fix: build with the version the bakery names, or change `lane` once the project builds \
      and passes its tests with this one.",
    ),
    (
        "L0888",
        "The target's stack",
        "A target's `stack__kibibytes` (LN-525) is the stack it gives a program. The native \
      back end computes the most stack the program can use: each routine's frame and the \
      deepest chain of calls, with a recursive cycle counted at its stated depth, `N + 1` \
      frames of its largest (R5, LN-065); and `lane build` refuses a program that needs \
      more than its target has. The main procedure's locals are static memory, not stack: \
      nothing calls it (L0640, LN-1125).\n\
      Fix: give the target more stack, keep less in each procedure's locals (a large array \
      belongs in the main procedure, passed down to the routines that use it), or lower a \
      recursion's depth.",
    ),
    (
        "L0889",
        "A program's file",
        "A `program` block is named by its file's path from the project root, with `::` \
      between folders (LN-527): `program tools::compare_routes` is \
      `tools/compare_routes.lane`. Its `main` names the procedure it starts at (R45, K10), \
      so `lane run tools/compare_routes.lane` needs no `--main` (and `--main` still \
      chooses another). A file holds one program (LN-665): a second program that shares its code \
      goes in its own file and imports what it shares, as coreutils' `bracket.lane` (the \
      program `bracket`, built as `[`) imports `evaluated__test_status` from `test`.\n\
      Fix: name the program by its file, or create the file.",
    ),
    (
        "L0640",
        "Nothing calls the main procedure",
        "The main procedure is where a program starts (R45): it runs once, and nothing may \
      call it, not itself, not another routine, not through a recursion cycle (LN-1330). \
      So it is in no cycle, its body never runs twice at once, and its locals live in \
      static memory rather than on the stack (LN-1125): a program's large tables are its \
      main procedure's locals, passed down to the routines that fill and read them, and \
      the stack holds only the routines it calls. Every start the bakery names \
      (`main`, `main_<name>`, `test_<name>`, L0895) is checked, and `--main` checks the \
      one it names.\n\n\
      procedure solve(void) {\n\
      \x20   ...\n\
      \x20   solve();        // L0640\n\
      } end solve;\n\n\
      Compared: C++ forbids using `main` at all (\"shall not be used within a program\"); \
      C and Rust let a program call it, and Ada's main subprogram is an ordinary one.\n\
      Fix: move what both need into a procedure the main procedure calls, and call that \
      instead.",
    ),
    (
        "L0895",
        "A program's starts",
        "A program's bakery block may name its starts beside `main`, each by a short name \
      (LN-1107): `main_example: example,` is run with `--main example`, and \
      `test_check: check__verdict,` is a test, run with `--main check` and by `lane test`. \
      An Advent of Code day has three:\n\n\
      program 2026::day07 {\n\
      \x20   main: solve,\n\
      \x20   main_example: example,\n\
      \x20   test_check: check__verdict,\n\
      }\n\n\
      `lane run day07.lane` runs `solve`, and `lane run day07.lane --main check` runs \
      `check__verdict`, whose name must end in its status's unit (L0507). `--main` with \
      no start of that name names a procedure. Each start names a procedure of the \
      program's file where a program may start, with no parameters (L0623), or for a test \
      program a scenario (LN-1265); and a start's short name is no other routine's, so \
      `--main check` means one thing. A test passes when it ends normally with exit code \
      0.\n\
      Fix: name the procedure as the file declares it, or rename the start or the \
      routine.",
    ),
    (
        "L0854",
        "A connection is not a value",
        "A step's connections are its parameters, named as the bakery names them, with what \
      they carry before `_shared` or `_channel`, last (LN-512): `pedal__pedal_reading_shared`, \
      `faults__fault_event_channel`. A connection is used by `latest`, `publish`, `send`, and \
      `received`, by a channel's `.dropped()`, and passed on to a procedure whose parameter \
      is the same kind of connection carrying the same thing. It is never stored in a \
      variable, constant, or field, returned, compared, written, or given to a function \
      (a function is pure, and the built-ins act on the world, LN-015). So the compiler \
      always knows which step uses which connection, and every value crosses between \
      tasks by copy: what Rust's `Send` and `Sync` give, with no traits. Ada passes a \
      protected object by reference, and SPARK checks its uses; Lane has nothing to pass.\n\
      Fix: read the value with `latest(x_shared)` and pass the value; take the connection \
      as a procedure's parameter.",
    ),
    (
        "L0855",
        "A connection used by the wrong built-in",
        "A shared value holds the latest value: its one writer publishes it, `publish(x_shared, \
      v);`, and readers read it as it was at their job's release, `latest(x_shared)` (LN-503). \
      A channel is a queue: `send(c_channel, item);` adds an item at once (a full channel drops \
      its oldest and counts it, LN-504), `received(c_channel)` takes the oldest or gives \
      `null`, and `c_channel.dropped()` counts the drops. A step doesn't both publish and \
      read one shared value, nor send on and receive from one channel: it keeps its own \
      value in its state. `release_time()` and `clock_time()` need the clock the bakery's \
      program names (`clock: release_microseconds,`, LN-509).\n\
      Fix: use the built-in of the connection's kind, or keep the value in the step's state.",
    ),
    (
        "L0856",
        "A connection with two writers or two receivers",
        "A shared value has exactly one writer, and a channel exactly one receiver (LN-502), \
      found through every procedure a step passes the connection to. Several writers of one \
      value would need a lock held for a whole update, the source of most protected-object \
      code in Ada; in Lane the others send the writer what they want changed on a channel, \
      and every lock lasts one copy. A connection the bakery marks `outside: true` is written \
      by the world outside the program, so no step writes it.\n\
      Fix: give the value one writer, and the others a channel to it; give each receiver a \
      channel of its own.",
    ),
    (
        "L0857",
        "A connection nobody writes or nobody reads",
        "Every shared value and channel in the bakery is written (by a step, or from outside \
      the program, `outside: true,`) and read by a step: a task released `on` a channel reads \
      it, as does a step that calls `latest` or `received` (section 6 of the concurrency \
      proposal, R100). A task's `on` names a channel of the bakery.\n\
      Fix: wire the missing writer or reader, mark the connection `outside: true`, or remove \
      it.",
    ),
    (
        "L0858",
        "A connection or state that doesn't agree",
        "What a connection carries is the same everywhere: its type and unit are in its name, \
      and every step that takes it declares a whole number's range the same, since the writer \
      proves each value is in it and readers rely on it (section 5.1). A shared value's \
      `initial` and a task's `initial` state are a constant of the program with the same \
      type and unit, or a whole number or flag that fits. An event task's step takes the \
      channel's item, of the type the channel carries, after its state.\n\
      Fix: declare the same range on every step's parameter; name a constant of the right \
      type as the starting value.",
    ),
    (
        "L0859",
        "A step that doesn't match its task",
        "A task's step is one procedure of the program (LN-500): it takes the task's old state \
      first and gives the new one, when the task has an `initial`; then, for a task released \
      `on` a channel, the channel's item; then its connections, each named as the bakery names \
      a shared value or channel. A step with no state takes none and gives nothing. Nothing \
      else can be a step's parameter: the runtime has nothing else to give it.\n\
      Fix: write the step's signature in that order, or correct the bakery's `step` or \
      `initial`.",
    ),
    (
        "L0863",
        "A task's times",
        "Each program with tasks names its clock, a unit the recipes declare, usually \
      a reading of a unit of time (`unit release_microseconds is reading of microseconds;`, \
      R101, LN-509). Each time in a task names its unit in its key (`every: 5__milliseconds_i,`) \
      and converts exactly to the clock's. A deadline is at most the period or separation, \
      and a budget at most the deadline. Priorities are computed from deadlines, the shorter \
      first, every interrupt above every task (LN-506): there is no priority to write, only \
      the order of two with one deadline (L1270).\n\
      Fix: write each time in a unit that converts exactly, and keep deadlines within periods.",
    ),
    (
        "L1270",
        "Two tasks with one deadline, in no order",
        "Priorities are computed from deadlines, the shorter first, every interrupt above every \
      task (LN-506). Two tasks, two interrupts, or a task and the health step of one program \
      with one deadline would have one priority, and which runs first would be an accident: \
      of the bakery's line order, or, as with ARINC 653, OSEK and Ravenscar, which arrived \
      first. So the bakery says (LN-1512): `above: throttle_actuator,` in `idle_control`'s \
      block puts `idle_control` first. Three or more of one deadline are a line, each above \
      the next. The deadlines are compared in the clock's unit, so `1__milliseconds_i` and \
      `1_000__microseconds_i` are one deadline.\n\
      Fix: write `above` in each one's block but the last, naming the next; or give them \
      different deadlines, if the system means that.",
    ),
    (
        "L1271",
        "An `above` that orders nothing",
        "`above: other_task,` orders two tasks of one program with one deadline (LN-1512). It \
      names another task, interrupt, or health step of the same program, of the same class \
      (every interrupt is above every task already) and the same deadline (a shorter deadline \
      is above already), and the tasks it orders form a line, with no loop: `a` above `b` \
      and `b` above `a` orders neither.\n\
      Fix: name the task of the same deadline that comes next, or remove `above`.",
    ),
    (
        "L1360",
        "A link's end that names no connection",
        "A `link` block joins a shared value or channel of one program with tasks to one of \
      another (LN-1360), a value one ECU sends another over a bus: `link demand {` with \
      `from: ecus::brake::demand__percent_i_shared,`, `to: \
      ecus::engine::demand__percent_i_shared,`, and `latency: 2__milliseconds_i,`, how long \
      after the writer publishes or sends a value it arrives. Each end is a program's path \
      and its connection's name, joined by `::`. The program \
      is a `program` block with a `clock`, and the connection its own `shared` or `channel` \
      block, which its steps use by name; a device is not linked. `to: outside,` says the \
      world outside the project reads it (LN-2163); a value the world outside writes is \
      `outside: true,` in its reader's block, not a link `from: outside`.\n\
      Fix: name a connection the program's bakery blocks declare.",
    ),
    (
        "L1361",
        "A link's two ends that disagree",
        "A link's two ends are one value seen from two programs (LN-1360), so they agree in \
      everything: they have one name, which says what they carry and whether they are a \
      shared value or a channel, and the steps of both programs declare one range, the \
      writer proving each value it sends is in it and the reader relying on it (LN-1263). \
      The range is checked by compiling the program at the other end too, so `lane check` \
      of either program finds it.\n\
      Fix: name both ends alike, and declare one range on every step's parameter in both \
      programs.",
    ),
    (
        "L1362",
        "A link that joins what can't be joined",
        "A link is the one writer of its reading end (LN-502), and the reader of its writing \
      end. So its reading end is not also the end of another link, nor `outside: true`, \
      and no step of the reading program writes it (L0856); its writing end is written by \
      a step (L0857). A link joins two programs: within one, steps share a connection by \
      its name alone.\n\
      Fix: remove the second link, the `outside`, or the step's write.",
    ),
    (
        "L1363",
        "A test program that can't run another program beside the one it tests",
        "A test program's block may name a second program to run beside the one it tests, \
      `with: ecus::brake,` (LN-2164): its scenario then drives both in one logical time, \
      each on a VM of its own, every value crossing its link after the link's latency. The \
      program named is another program with tasks, joined to the tested one by a `link`, \
      that checks on its own, and whose clock counts the same unit. It writes its end of \
      each link, so the scenario writes none of those (without `with`, the scenario plays \
      that program and writes them, as it writes a value from outside).\n\
      Fix: link the two programs, fix the other program's errors, or remove `with`.",
    ),
    (
        "L1400",
        "A test program that Oven, the native kernel, doesn't run yet",
        "`lane build` on a test program (LN-1265) compiles its scenario and the program with \
      tasks it drives into one executable, with Oven, Lane's own kernel, running the tasks \
      in the scenario's logical time, so the executable writes what `lane run` writes \
      (LN-511). Oven runs a subset so far (LN-2243): one program at a time (no `with`, no \
      link), no device registers, connections that carry single values or records, and \
      `watch` of whole numbers, flags, and members of a choice. The message names what it \
      doesn't run.\n\
      Fix: run the test program on the VM, `lane run`, which runs every system.",
    ),
    (
        "L1401",
        "Real time needs a clock counting a known unit of time",
        "`lane build --real-time` runs a test program's tasks by the host's clock (LN-2248), so it \
      must know how long one unit of the program's clock is: the clock counts seconds, \
      milliseconds, microseconds or nanoseconds, by those names.\n\
      Fix: `unit release_microseconds is reading of microseconds;` as the clock, or build \
      without `--real-time`, in logical time.",
    ),
    (
        "L1402",
        "Real time builds only a test program",
        "`lane build --real-time` paces a test program's scenario and the tasks it drives by the \
      host's clock (LN-2248); a program without tasks, or a program with tasks built on its own, \
      has no instants to pace.\n\
      Fix: build the test program whose bakery block names the program in `tests` (LN-1265), \
      or build without `--real-time`.",
    ),
    (
        "L1403",
        "A partition or window with no time table",
        "A `window` block, or a task's `partition`, belongs to a program's time table of partitions (LN-505, LN-2249), which a `schedule` block gives: its major frame.\n      Fix: add `schedule frame { program: sys, major_frame: 20__milliseconds_i, }`, or remove the windows and the tasks' `partition`, and the tasks run by their priorities alone.",
    ),
    (
        "L1404",
        "Two time tables for one program",
        "A program runs by one major frame (LN-2249).\n      Fix: keep one `schedule` block for the program, and give every window to it.",
    ),
    (
        "L1405",
        "Windows that overlap or leave the major frame",
        "One partition runs at a time, in windows inside the major frame, which repeats from time 0 (LN-2249).\n      Fix: make each window's offset plus its duration at most the major frame, and start each window at or after the one before it ends.",
    ),
    (
        "L1406",
        "A task with no partition, or a partition with no window",
        "Under a time table every task (but interrupts and the health step, LN-2251) runs in a partition, which its windows name (LN-2249).\n      Fix: write `partition: control,` in the task's block, naming a partition that has a `window`.",
    ),
    (
        "L1407",
        "A period that doesn't divide the major frame",
        "Each major frame repeats the same releases, so every periodic task's period divides the frame (LN-2249).\n      Fix: make the major frame a multiple of every period of its tasks.",
    ),
    (
        "L1408",
        "A periodic release outside its partition's windows",
        "The time table places each periodic release in a window of its task's partition, with room for its budget before the window closes (LN-2250), so the job runs at its release as under priorities alone.\n      Fix: move or widen the window, or change the task's offset, so every release in the frame falls in it.",
    ),
    (
        "L1409",
        "An event task's budget longer than every window",
        "A job runs inside one window of its partition (LN-2249, LN-2252); an event task's job waits for a window with room for its budget.\n      Fix: make a window of the partition at least as long as the task's budget, or shorten the budget.",
    ),
    (
        "L1420",
        "A library C calls is built from a package that lists routines",
        "`lane build x.lane --library` (and `lane header x.lane`) builds a library a C program \
      calls (R54, design notes 13.4): the routines C may call are the ones the package's \
      `.liner` lists, so the file must be a package's body with its `.liner` beside it, and \
      the `.liner` must list at least one function or procedure.\n\
      Fix: write `x.liner` beside `x.lane` with the signatures C may call, as the body writes \
      them, then build again.",
    ),
    (
        "L1421",
        "A routine whose parameters or result can't cross to C",
        "Every value that crosses to C has a layout both sides agree on and is checked as it \
      comes in (R54): whole numbers (`_i`, with their ranges) as `int64_t`, floats as `double` \
      or `float`, flags as `uint8_t` (0 or 1), characters as `char` (0 to 127), bit patterns \
      and bytes as `uint8_t` to `uint64_t`, members of a choice as `int32_t`, records of those \
      (and of text kept in a record) as a C struct with Lane's layout, and arrays and text of \
      scalars as a pointer and lengths, nullable values as a pointer (null for null), and \
      array and text results as a buffer C gives (and a place for the length, when it is \
      known only when running), and fixed-point numbers (`_q`) as `int64_t`, their steps of \
      the delta. Collections, 128-bit numbers, arrays of records or texts, named text types \
      (LN-2328), and fixed-point numbers whose range isn't written in numbers (LN-2327) \
      don't cross yet. The message names the parameter or result.\n\
      Fix: give C a routine that takes and gives values that cross, and call the rest from \
      it; or leave the routine out of the `.liner`.",
    ),
    (
        "L1422",
        "A library C calls can't use the process built-ins",
        "In a library the process belongs to the C program: its arguments, standard input, \
      files and exit status (13.10), as do tasks, connections and device registers, which \
      belong to a program with tasks. A library's routines may write to standard output and \
      standard error, which it writes after each call.\n\
      Fix: pass what the routine reads as parameters and give back what it finds; the C side \
      reads the files and the arguments.",
    ),
    (
        "L1423",
        "A library C calls for a target not built yet",
        "Libraries C calls are built for x86-64 Windows (a COFF `.obj`) and x86-64 Linux (an ELF \
      `.o`) so far (LN-2330); the Cortex-M4 and WebAssembly back ends build programs only.\n\
      Fix: build with `--target windows-x86-64` or `--target linux-x86-64`.",
    ),
    (
        "L1424",
        "A proven library whose entry point has a precondition",
        "A proven build (`--checks none`, R115) lowers no check of a `requires` line: each is \
      proved at every call instead (LN-150), and the body's other checks are left out on its \
      strength. A call from C is proved nowhere, so in a proven library an entry point's \
      precondition would go unchecked, and so might the checks that rely on it (LN-2337).\n\
      Fix: build the library with `--checks needed`, which checks each precondition when C \
      calls (a failed one is a stop, STOPPED); or give C a routine with no precondition that \
      checks the condition itself and calls this one.",
    ),
    (
        "L1430",
        "A test program the Cortex-M4 kernel doesn't run yet",
        "`lane build --target cortex-m4` on a test program (LN-1265) compiles its scenario and \
      the program with tasks it drives into one image, with Oven running the tasks on SysTick \
      (LN-2005). It runs periodic, event and interrupt tasks, the health step, shared values \
      and channels of any value (characters, nullable values, and records holding arrays and \
      text too), device registers and a time table of partitions; not yet programs joined by \
      links, a channel of nullable items, or a watched value of more than 1,024 elements \
      (LN-2343). The message names what it doesn't run.\n\
      Fix: run the test program on the VM, `lane run`, or build it for x86-64.",
    ),
    (
        "L1431",
        "The Cortex-M4 kernel needs a clock counting a known unit of time",
        "Oven on the Cortex-M4 sets SysTick in the core's cycles (LN-2341), so it must know how \
      long one unit of the program's clock is: the clock counts seconds, milliseconds, \
      microseconds or nanoseconds, by those names, as `--real-time` asks on a host (L1401).\n\
      Fix: `unit release_microseconds is reading of microseconds;` as the clock.",
    ),
    (
        "L1432",
        "A window of the time table may not hold the jobs it has to",
        "Under a time table of partitions (LN-505, LN-2249) the jobs of one window share it \
      (LN-2252). `lane timing` adds up the budgets of every job a window may have to hold: \
      its partition's periodic jobs released in it, in the frame where they are most; its \
      partition's event jobs that may wait for it, arriving since the partition's last window \
      closed (at most what their channel holds plus what arrives in the window); and the \
      interrupts and health step released in it, which belong to no partition and run above \
      every one (LN-2251). More than the window's length is this, a warning, and an error \
      with `--checks none` (R115), as L0873 is for a deadline: a job may then still be \
      running when the window closes.\n\
      Fix: give the partition a longer window, or another one, or give its tasks smaller \
      budgets or longer periods.",
    ),
    (
        "L1436",
        "A function's WCET is longer than its budget in the target block",
        "A target block may hold a function to a time on its chip (LN-510, LN-1315): \
      `budget_filtered__rpm_i: 50__microseconds_i,`. `lane timing` turns the budget into the \
      core's cycles (`cycles_per__microseconds: 100,`, or one cycle per unit of the clock \
      with no speed), rounded down, and checks the function's worst-case execution time, its \
      longest path, against it: a WCET over it, or one with no bound, is this, a warning, and \
      an error with `--checks none` (R115), as L0874 is for a step against its task's budget.\n\
      Fix: give the function a larger budget in the target block, or make it do less on its \
      longest path (`lane timing` lists its loops and their bounds).",
    ),
    (
        "L1437",
        "A function budget names no function",
        "`budget_<function>:` in a target block names a function of the program, as \
      `lane timing`'s table of functions writes it, or its last part after the module's \
      (LN-1315). The name is checked when the program is known, by `lane timing`, which \
      gives the nearest name.\n\
      Fix: correct the name, or remove the budget.",
    ),
    (
        "L1438",
        "A function budget that can't become cycles",
        "A function's budget is a time (LN-1315), `budget_filtered__rpm_i: \
      50__microseconds_i,`, which `lane timing` turns into cycles by the target's \
      `cycles_per__<unit>`, or, with none, by the program's clock at one cycle per unit. \
      Its unit must be a unit of time the recipes declare that converts to that one; and a \
      program without tasks has no clock, so its target needs a speed.\n\
      Fix: write the budget in a unit that converts (`50__microseconds_i`), or give the \
      target `cycles_per__microseconds: 100,`.",
    ),
    (
        "L1455",
        "A decision too large for native coverage",
        "`lane taste --native` (LN-2390) counts each decision's condition vectors in a table \
      of `2 * 3^n` counters for its `n` conditions (each condition true, false, or not \
      evaluated, and the outcome), so it takes decisions of at most 10 conditions, and \
      counters of at most 256 MiB in all. The VM records vectors of any decision.\n\
      Fix: measure the program on the VM, `lane taste` without `--native`, or split the \
      decision into named flags of fewer conditions each.",
    ),
    (
        "L1456",
        "A native coverage run left no counts",
        "`lane taste --native` (LN-2390) runs the program's executable, which writes its \
      coverage counters to a file as it ends: at the end of the main procedure, with an \
      exit status, or when a run-time check stops it. An executable stopped from outside \
      (a debugger, Ctrl+C, a closed pipe that ends it while it writes) writes none, and so \
      does one whose temporary folder can't be written.\n\
      Fix: run it again, or measure it on the VM, `lane taste` without `--native`.",
    ),
    (
        "L1457",
        "Coverage the native build can't count",
        "`lane taste --native` (LN-2390) compiles each of Taster's probes into counting code \
      in the executable. A probe in code the native build compiles some other way would \
      never count, and the report would show a gap the run didn't leave, so the run is \
      refused before it starts. No program is known to do this; it is a check on the \
      compiler, the native build's counterpart of the VM counting every probe.\n\
      Fix: measure the program on the VM, `lane taste` without `--native` (VM and native \
      runs merge), and report the program.",
    ),
    (
        "L1080",
        "More publications wait for their deadlines than Oven keeps (run time)",
        "Under logical execution time (LN-503) what a job publishes is seen at its deadline, so \
      Oven, the native kernel, keeps each publication until then, in a queue of 1,024 \
      (LN-2245). A step that publishes in a loop, or many tasks whose deadlines overlap, can \
      fill it; the program stops here rather than lose one.\n\
      Fix: publish each shared value once per job, its last value, or run the test on the \
      VM, `lane run`.",
    ),
    (
        "L1081",
        "One instant's output is more than Oven keeps (run time)",
        "Oven, the native kernel, writes what became visible, the faults, and what was sent at \
      each instant in the order the VM does, so it keeps each instant's lines until the \
      instant's jobs end, 64 KiB of each kind (LN-2245). Watching a busy channel, or many \
      faults at one instant, can fill it.\n\
      Fix: watch fewer connections, or run the test on the VM, `lane run`.",
    ),
    (
        "L1082",
        "More overruns asked for ahead than Oven keeps (run time)",
        "A scenario's `overrun` makes a task's next job overrun its budget (LN-508); Oven, the \
      native kernel, keeps up to 256 of these waiting for their jobs (LN-2245).\n\
      Fix: ask for each overrun shortly before its job, after a `run_until`.",
    ),
    (
        "L1083",
        "More values crossing links than Oven keeps (run time)",
        "A value a link carries between two programs run together (LN-1360, LN-2164) waits \
      in Oven's outbox until the instant's half ends; Oven, the native kernel, keeps up to 256 \
      of them (LN-2247).\n\
      Fix: send fewer items over the link in one instant, or run the test on the VM \
      (`lane run`).",
    ),
    (
        "L0864",
        "A file-level variable in a program with tasks",
        "Tasks share data only through shared values and channels (R53), so no two jobs touch \
      one variable and no data race can happen: a program with tasks has no file-level \
      variables. State that persists is a task's state, passed to its step and given back.\n\
      Fix: move the variable into a task's state, or make it a constant.",
    ),
    (
        "L0865",
        "A test program's scenario",
        "A program with tasks runs on the VM in logical time when a test program drives it \
      (section 7.2 of the concurrency proposal, LN-1265). The bakery declares the test \
      program with the program it tests and its scenario: `program idle_speed_test {`, \
      then `tests: idle_speed,` and `main: idled,`. Its file is compiled with the tested \
      program's, as one program. The scenario is a procedure whose parameters are the \
      connections it feeds, reads, or watches, named as the bakery names them, with the \
      ranges the steps declare. It is the world outside the program: `publish(x_shared, v);` \
      and `send(c_channel, item);` act at once, only on a connection the bakery marks \
      `outside: true` (a step writes the others, and each has one writer), and it never \
      takes a channel's items with `received`. `run_until(t);` runs every instant before \
      `t`, a reading of the clock, and the scenario then acts at `t` before anything else \
      does; `raise(OVERSPEED_SWITCH__TASK_PART);` raises an interrupt, and \
      `overrun(IDLE_CONTROL__TASK_PART);` makes the task's next job overrun its budget (the \
      VM has no real time, LN-508): it runs, then is stopped before it returns, so its task \
      keeps its old state and its publications are never seen; `watch(c);` writes each \
      value a connection takes from then on; `latest(x_shared)` reads a value now. These \
      four built-ins are written only in the test program's own file: a step never drives \
      the system. Each fault (a stopped job, a channel's first drop, an interrupt raised \
      again while one waits) is written to the run's output, and told to the health step \
      if the program has a `health` block.\n\
      Fix: write the scenario as a procedure of the test program, taking the connections \
      it uses, and name an interrupt or task by its member of `task_part`.",
    ),
    (
        "L0873",
        "A task may miss its deadline",
        "`lane timing` (section 4.3 of the concurrency proposal) computes each task's \
      worst-case response time by fixed-priority analysis: the smallest R with R = C + B + \
      the sum over each higher priority task j of ceiling(R / T_j) * C_j, where C is the \
      task's budget (the kernel stops a job at its budget, LN-508), B the longest a lower \
      priority job holds a lock the task needs (one `send` on a channel with several \
      senders), and T_j a higher task's period or separation. Priorities come from \
      deadlines, every interrupt first (LN-506). This task's response time may be longer \
      than its deadline (R115). Where each is reported (LN-1310): `lane timing` reports L0873 to L0875, as \
      warnings, and as errors with `--checks none`; `lane check` reports L0875 alone, which \
      needs no timing model, a warning, and an error with `lane check --checks none`; a proven \
      build (`lane build --checks none`) refuses all three. Native code doesn't run tasks yet \
      (L0701), so today `lane build --checks none` reports them, then refuses the program for \
      that.\n\
      Fix: give the task a longer deadline (at most its period), or the tasks above it \
      smaller budgets or longer periods or separations.",
    ),
    (
        "L0874",
        "A step's WCET is longer than its budget",
        "`lane timing` computes each step's worst-case execution time on the target's core \
      (section 4.2 of the concurrency proposal, LN-510): the longest path through its IR, \
      each instruction at its opcode's cycles in the target's cost table, each loop at its \
      bound, each call at the callee's WCET, then the cycles in the clock's unit, rounded up \
      (`cycles_per__microseconds: 100,` in a `target` block). The kernel stops a job that \
      runs past its budget (LN-508), so a step whose WCET is longer may be stopped on its \
      longest path. Where each is reported (LN-1310): `lane timing` reports L0873 to L0875, as \
      warnings, and as errors with `--checks none`; `lane check` reports L0875 alone, which \
      needs no timing model, a warning, and an error with `lane check --checks none`; a proven \
      build (`lane build --checks none`) refuses all three. Native code doesn't run tasks yet \
      (L0701), so today `lane build --checks none` reports them, then refuses the program for \
      that.\n\
      Fix: give the task a larger budget in the bakery, or make the step do less on its \
      longest path (`lane timing` lists its loops and their bounds).",
    ),
    (
        "L0875",
        "A step's WCET has no bound",
        "Every loop needs a bound for a WCET (section 4.1 of the concurrency proposal), and \
      it comes from the source: a for-each runs at most its array's size, `.restarts() < N` \
      at most N passes, a counter the ranges follow at most its range, and `-- decreases e;` \
      at most the largest `e` starts at; a loop an array operation becomes walks its \
      array's length, and an array parameter's length comes from each call. Recursion runs \
      at most its stated depth (R5). A loop with none of these, an array whose size isn't \
      known when compiling, or a jump the analysis can't follow leaves the step's WCET with \
      no bound, and the message names it. Where each is reported (LN-1310): `lane timing` reports L0873 to L0875, as \
      warnings, and as errors with `--checks none`; `lane check` reports L0875 alone, which \
      needs no timing model, a warning, and an error with `lane check --checks none`; a proven \
      build (`lane build --checks none`) refuses all three. Native code doesn't run tasks yet \
      (L0701), so today `lane build --checks none` reports them, then refuses the program for \
      that.\n\
      Fix: write the loop's measure first in its block, `-- decreases ...;`, or bound it \
      with `.restarts() < N`, or give the array a fixed size.",
    ),
    (
        "L0876",
        "A target's speed in a unit that isn't time",
        "A `target` block gives its core's speed as cycles in one unit of time, \
      `cycles_per__microseconds: 100,`, where the unit is one the recipes declare, of the \
      same kind as the program's clock, so `lane timing` can turn cycles into the clock's \
      unit (LN-510; Lane ships no units, R96).\n\
      Fix: name a unit of time the recipes declare, such as the clock's own difference unit.",
    ),
    (
        "L0848",
        "Module spec and body",
        "A module's `.liner` (R43) holds its public constants, with their values, the \
      signatures of its public functions and procedures, each with its `requires` and \
      `ensures` lines: `function digit_value__count_i(symbol__character);` (a signature \
      without contracts ends with `;`; with contracts, its last contract ends it), and the \
      records, choices, outcomes, text types, and units they use, written as in a recipe \
      (LN-664), with the encodings of the choices it declares, which come with the choice \
      (LN-1161, L0280). Bodies go in the `.lane` file. The body defines \
      every function and procedure the `.liner` lists, with the same parameters and \
      contracts; its constants and types are declared in the `.liner` only, and the body uses \
      them.",
    ),
    (
        "L0849",
        "Types across a module boundary",
        "A record, choice, outcome, named text type, or unit that an imported item names (a \
      signature's parameters and result, a constant, a record's fields, an outcome's \
      payloads, or the units a unit is defined from) must mean the same type on both sides. \
      Declare it in the module's `.liner`, and list it in the importer's `use` line like any \
      other item (LN-664): `use lib geodesy::distance { great_circle__nautical_miles_q, \
      nautical_miles };`. The help names the module whose `.liner` declares it, even when it \
      reaches you through another module. Or declare it in a recipe the importer reads too: \
      recipes apply to their folder and every folder below it, so a recipe in a folder above \
      both (the project root, say); a dependency's recipes are in its own folder, which an \
      importer never reads. A type a module uses only inside itself may come from the \
      module's own recipes; stage 0 merges every module into one program, so such a type, or \
      a `.liner` type the program doesn't import, may not share a name with one of the \
      program's types.",
    ),
    (
        "L0850",
        "A reading scale is declared with `reading`",
        "A recipe declares a reading scale with the keyword `reading` (R101): `unit celsius is \
      reading of kelvin offset 27_315/100;`, or `unit timestamp_seconds is reading of seconds;`. \
      The earlier spelling `is point of` is no longer accepted; `point` is not a keyword, so \
      a record may be called `point`. `reading`, `of`, and `offset` are keywords, reserved \
      everywhere and in any case (R93), so a record, unit, or value can't be named `reading` \
      or `of`: choose a fuller name (`compound_reading`).",
    ),
    (
        "L0851",
        "A bit pattern in an expression",
        "A bit pattern (`bits8` to `bits64`, a `byte`) has no unit, so it can't carry a name \
      as a number does (LN-1144): its meaning is what its constant's name says (R108). It \
      is written as a constant's value, `constant LOW_BYTE__BITS32 := 0xFF;`, and in an \
      expression only `0x0` and `0x1` (or `0b0` and `0b1`) are written. A number is \
      another matter: it carries its name (`2__count_i`, L0311).\n\
      Fix: declare a constant named for what the pattern selects, at the top of the file \
      or of the block (R97), and use its name: `x__bits32 and LOW_BYTE__BITS32`.",
    ),
    (
        "L0311",
        "A number without its name",
        "Every number but `0` carries its name (LN-317, LN-1144): its unit and \
      representation letter after `__`, as a value's name does. `1__count_i`, \
      `5__metres_i`, `2.5__volts_q`, `0.5__count_f`, and a raw code in binary or hex, \
      `0b1111_1111_1111__kilopascals_i`. So a number can't silently change meaning: \
      `d__metres_i + 1` added one of whatever `d` was, and renaming `d` to feet changed \
      the 1 with it (Kennedy). Named, `d__feet_i + 1__metres_i` is an error, never a \
      different program. A named number stands anywhere a number does, without a \
      constant: an expression (`offset__count_i + 3__count_i`), a constant's or \
      variable's value, a range's bounds (`range 0 .. 120__metres_i`), a size \
      (`[80__count_i]`), an index (`x[first + 2__count_i]`), a contract, a proof line, \
      and a recursion's depth. Written bare: `0` (in any form, `0.0`, `0.0f`), a \
      fixed-point `delta` (`delta 0.01`, part of the type), a recipe's unit declarations \
      and encodings, and bit patterns (L0851). F# writes `1.0<m>` the same way; Ada and \
      C let a bare literal take any type.\n\
      Fix: write the number with the unit and letter of where it stands; the help names it \
      (`5` beside `d__metres_i` is `5__metres_i`; a factor in `*` or `/` is `__count_i`).",
    ),
    (
        "L0312",
        "A named number's form",
        "A named number (LN-1144) is the number, `__`, and a number's unit and letter, and \
      the letter says its form: `_i` a whole number, no fraction or exponent \
      (`5__metres_i`); `_q` fixed point, with or without a fraction and no exponent \
      (`2.5__volts_q`, `5__volts_q`); `_f` a float, its fraction always shown and an \
      exponent allowed (`0.5__count_f`, `6.022e+23__count_f`; the name replaces the `f`). \
      `_r` a fraction, exactly, with or without a fraction and no exponent \
      (`0.125__ratio_r`). A number is never null (no `_n`), and a binary or hex \
      number is a whole number (`0xFFF__kilopascals_i`). A fixed-point `delta` is part \
      of a value's type and is written bare (`delta 0.01`).\n\
      Fix: write the digits in the letter's form, or the letter of the form written.",
    ),
    (
        "L0313",
        "A named number of another unit",
        "A named number's unit is where it stands (LN-1144): a range's bounds are numbers of \
      the value's own unit (`x__metres_i range 0 .. 120__feet_i` is this error), a \
      fixed-point number takes the unit as it takes the delta of what it meets or where it \
      is stored, and in a product it is a `count`, which scales. A whole number or a float \
      named in another unit is the unit checker's L0712 or L0713, as a constant of that \
      unit would be, and converts where a value of its unit would (`2__kilometres_i` \
      stored into metres is 2000). A number never names a record, choice, or text type.\n\
      Fix: rename the number with the value (a value renamed into a new unit leaves its \
      numbers in the old one, which is why this is an error), or convert it by hand.",
    ),
    (
        "L0314",
        "A bakery time is a named number",
        "A time in the bakery is a named number of a unit the recipes declare (LN-1260): \
      `every: 10__milliseconds_i,`, `offset: 5__milliseconds_i,`, `separation: \
      500__microseconds_i,`, `deadline: 10__milliseconds_i,`, `budget: \
      50__microseconds_i,`, converted exactly to the program's clock (L0863). The key \
      names only what the time is; the form before, with the unit in the key \
      (`every__milliseconds: 10,`), and a bare number are this error, and so is a name \
      that isn't a whole number's (`_i`). A core's speed is not a time: it stays \
      `cycles_per__microseconds: 100,`, cycles in one unit of time.\n\
      Fix: move the unit from the key into the number: `every: 10__milliseconds_i,`.",
    ),
    (
        "L0315",
        "A bit pattern written in decimal",
        "A bit pattern (`bits8` to `bits64`) is written in hex or binary, never in decimal \
      (R61, LN-1344): its digits show its bits. `constant LOW_BYTE__BITS32 := 255;` is this \
      error, and so is a decimal number beside a pattern in an operator, `x__bits8 == 0`. A \
      named number is a whole number wherever it stands, in decimal or not: \
      `0xFF__count_i` is 255, a count, so it is no pattern either (LN-1395). C, Rust and Ada \
      take an integer literal in any base for a bit type; Lane keeps decimal for numbers so \
      that the base says which is meant.\n\
      Fix: write the pattern in hex, as the help shows it: `constant LOW_BYTE__BITS32 := \
      0xFF;`, and `x__bits8 == 0x0`. One other than `0x0` and `0x1` is a constant's value \
      (L0851); `to_bits32(n)` makes a pattern of a whole number.",
    ),
    (
        "L0852",
        "A constant's size isn't known when compiling",
        "A constant written without a size takes its size from its value (R109): `constant \
      HASH__TEXT := md5_hex__text(input__text);` is `HASH__TEXT[32]` when every `return` \
      of `md5_hex__text` gives a 32-character array. A value's size is known when \
      compiling for a text literal, a `{ ... }` list, an array declared with a size (or \
      a row of one), a record field, a view whose length is a constant, and a call to a \
      function whose `return`s all give arrays of one size known when compiling. It is \
      known only when the program runs for a parameter written `[]`, `read_file` and \
      other built-ins that give text, a view that runs to `last`, and a function \
      returning one of those; the message says which. Fix: write the size, `constant \
      HASH__TEXT[32__count_i] := ...;` (the most it holds), or return an array declared \
      with a size from the function.",
    ),
    (
        "L0853",
        "Unproven check in a proven build",
        "A proven build (`lane build --checks none`, or `lane check --checks none \
      --main <procedure>`) keeps no run-time check (R115): every check the compiler inserts must \
      be proven never to fail, so it is left out of the code (R100). This one remains, so \
      the build is refused and nothing is written. The message gives the check's kind \
      (range, bounds, overflow, division, length, file, contract, ...), its code (L1020, \
      L1001, L1009, ...), and why it couldn't be proven; for a range check, the stored \
      value's interval against the declared range, as `lane ranges` shows it. A statement \
      that stops every time it runs is listed too. A development build (with \
      `--checks needed`) keeps these checks and runs as before; `lane build --listing` shows \
      every check kept or left out. With `--format json` each is a JSON diagnostic.\n\
      Fix: make the check provable (a range that proves the value fits, an index the \
      compiler can prove inside the array, a divisor whose range excludes zero), or keep \
      developing with `--checks needed`. Overflow checks stay until results are proven to \
      fit from the operands' ranges (R86).",
    ),
    (
        "L0860",
        "No plain form for a hole",
        "A hole with no format shows its value only for the kinds whose plain form can't \
      mislead (LN-253): a whole number (`_i`) in decimal, with `-` only if it is \
      negative and no grouping; a fixed-point value (`_q`) as its exact decimal at its \
      delta (`12.50` at delta 0.01); a character as it is; and text as it is, without \
      its padding (R21). Every other kind has no plain form:\n\
      - a float (`_f`) names a format, in a hole or written whole (LN-960): its exact \
      value can run to hundreds of digits (`0.1__count_f` is \
      `0.1000000000000000055511151231257827021181583404541015625`), and any shorter text \
      is rounded, so the format says how. Declare one in the project's bakery, \
      `lane.bakery`: `format two_places {` on a line, then `places: 2,` and `rounding: \
      nearest_even,` on lines of their own, then `}`. Name it in the hole: \
      `write_output(\"{x__metres_f:two_places}\\n\");` shows `0.10` for `0.1__metres_f`, \
      and `2.67` for `2.675__metres_f`, whose exact value is just below the half. A \
      format with no `places` shows every digit of the exact value, when that is what is \
      wanted;\n\
      - a byte is raw data, neither a number nor a character: `write_output(b)` writes \
      the byte itself, and its value, 0 to 255, is `to_count(b)`, a whole number that a \
      hole shows, in hex with a format of `base: 16` (LN-917);\n\
      - a bit pattern needs its base (hex, binary, or octal);\n\
      - a flag, a choice, and a record have no default form;\n\
      - an array or a collection is written item by item, and an outcome is read only \
      with `on`.\n\
      A nullable number or character in a plain hole, `\"{count__count_i_n}\"`, shows \
      `null` when it is null (LN-1531), for a quick look while debugging; with a format, \
      a nullable value is shown only where it is known present (R82, L0815).\n\
      A bakery format (`{x:money}`, L0340) shows whole numbers, floats, characters, and \
      text so far; the other kinds wait (LN-962). Until then, write what the value means \
      with literals: a branch per member in `start context_shown on heading__heading { \
      ... } end context_shown;`, writing `write_output(\"north\\n\");` in \
      `NORTH__HEADING`'s.",
    ),
    (
        "L0340",
        "No such format",
        "A hole may name a format after a colon, `{total__cents_i:money}` (LN-484). The \
      format is declared in the bakery of the file's own project, `lane.bakery`, as a block \
      of keys, one per line (LN-237, LN-520): `format money {` on a line, then \
      `unit: dollars,`, `places: 2,`, and `grouped: true,` on lines of their own, then \
      `}`. A project's formats apply only to its own files; a dependency's holes use its own \
      bakery's formats, and an importer can't use them (LN-526). The keys are a closed \
      set, each with its default (an unknown key is L0883, a wrong value L0884):\n\
      - `base`: 2, 8, 10, or 16 (default 10; only 10 with `places` or `unit`); hex digits \
      are lower case, and a negative number keeps its `-` (`-ff`).\n\
      - `places`: digits after the point, 0 to 18, base 10 only (default: a float shows \
      every digit of its exact value, and a whole number none).\n\
      - `rounding`: `toward_negative`, `toward_positive`, `toward_zero`, \
      `away_from_zero`, or `nearest_even` (R25; no default): required wherever `places` \
      cuts digits (L0342), and an error where nothing can round.\n\
      - `grouped`: `true` puts `_` between groups (default `false`): a decimal \
      number of five or more digits by threes from the right and five or more places by \
      threes from the point, hex and binary by fours, octal by threes, so the text reads \
      back as a Lane literal but for a number of four digits, which R105 writes `1_234` \
      (LN-1430).\n\
      - `separator`: what goes between the groups, with `grouped: true` (default \
      `\"_\"`, LN-961): `\",\"`, `\"'\"`, or `\" \"` (a space) for a report read by \
      people, so `format report {` with `grouped: true,` and `separator: \",\",` shows \
      1234567 as `1,234,567`. Other than `_`, base 10 only, and the places after the \
      point aren't grouped (`1,234.56789`), as Python, Java and C write them. `.` is \
      refused, since it is the decimal point, and so is anything that could be read as \
      part of the number. No locale is ever read.\n\
      - `width`: the least characters shown, 1 to 1000, padded with spaces (default: as \
      wide as needed; nothing is ever cut).\n\
      - `align`: `left` or `right` in the width (default: right for a number, left for \
      a character or text); it needs a `width`.\n\
      - `sign`: `negative` (only negative numbers show `-`, the default) or `always` \
      (`+` before zero and positive numbers). A value that rounds to zero shows no `-`.\n\
      - `digits`: the least digits before the point, 1 to 64, filled with zeros after \
      the sign (default 1): `digits: 8` with `base: 16` shows 255 as `000000ff`.\n\
      - `unit`: show a whole number converted to this unit, exactly or by the \
      format's `rounding` (default: the value's own unit; L0343).\n\
      Every engine shows the same text: the digits are worked out exactly in decimal \
      and rounded by the named method, with no platform `printf`.\n\
      Fix: declare the format in the project's bakery, or correct the name (the message \
      names the nearest).",
    ),
    (
        "L0341",
        "A format doesn't suit the value",
        "A format applies to the kinds it can show (LN-484), checked at each hole: a whole \
      number (`_i`) takes every key, but `places` and `rounding` only with a `unit` that \
      converts it (a whole number has no digits after the point of its own); a float \
      (`_f`) takes every key but `base` other than 10; a character or text takes only \
      `width` and `align`. Other kinds (a flag, a choice, a bit pattern, a byte, a `_q` or \
      `_r` number, a record, an array) have no format yet (LN-962).\n\
      Fix: name a format that suits the value (a project can declare one per use, \
      `format column { width: 8, }` for text beside `format money { ... }` for numbers), \
      or remove the key from the format.",
    ),
    (
        "L0342",
        "A format cuts digits with no rounding",
        "Rounding is written where it happens (R25, R104): a format whose `places` cut a \
      float's digits, or whose `unit` converts a whole number where the result can need \
      more digits than its `places` (feet from metres, or dollars from cents with \
      `places: 1`), names its rounding: `rounding: nearest_even,` (or `toward_negative`, \
      `toward_positive`, `toward_zero`, `away_from_zero`). -2.5 becomes -3, -2, -2, -3, and \
      -2 by those five; 2.675 shows as 2.67 to nearest even, since the float is \
      2.67499999999999982236431605997495353221893310546875. A conversion that is always \
      exact at its places (dollars from cents with `places: 2`) needs none. C's `%.2f`, \
      Python's `.2f`, and Rust's `{:.2}` round to nearest with ties to even without \
      saying so; Java's `DecimalFormat` names its `RoundingMode`, as Lane does.\n\
      Fix: add a `rounding` key to the format.",
    ),
    (
        "L0343",
        "A format's unit doesn't fit the value",
        "A format with `unit: feet` shows a whole number converted to feet, by the exact \
      factor the recipes give (R25, `lane units`), so the unit is declared in a recipe and \
      is of the value's own dimension: `{distance__metres_i:feet}` converts, \
      `{mass__kilograms_i:feet}` is this error. A reading converts only to a reading, a \
      difference to a difference (R101). A float doesn't convert between units yet (L0882, \
      LN-963), and a conversion whose factor doesn't fit 64-bit arithmetic is refused.\n\
      Fix: declare the unit, name a format of the value's dimension, or show a float in \
      its own unit.",
    ),
    (
        "L0880",
        "The arms of `compare`",
        "`start context_x on compare(a, b) { ... } end context_x;` (R20, LN-008) compares two \
      whole numbers or two floats of one unit, and has exactly three arms: `above` (the \
      first is above the second), `overlap` (they can't be told apart), and `below`. Each \
      appears exactly once; outcomes share an arm only by being listed together (`above, \
      overlap { ... }`), and there is no `else`. Until accuracies are declared (R12), no \
      value carries an error band, so `overlap` means equal.\n\
      Example: an overspeed warning puts `overlap` with `above` (warn early); permission to \
      proceed puts it with `below` (act only when sure).",
    ),
    (
        "L0881",
        "Floats are compared only with `compare`",
        "A float (`_f`, R59) carries the rounding of every operation before it, so `==`, \
      `!=`, `<`, `<=`, `>`, `>=`, `minimum` and `maximum` don't apply to it (R17, \
      LN-025): `0.1__count_f + 0.2__count_f` is not the float nearest 0.3. Write the \
      three outcomes instead, so the case where the two can't be told apart is decided \
      where it is written: `start context_x on compare(a, b) { above { ...; leave \
      context_x; } overlap { ...; leave context_x; } below { ...; leave context_x; } } \
      end context_x;`, one arm per line (L0880). C and Rust allow `==` on floats and \
      leave the trap to linters (`-Wfloat-equal`, Clippy's `float_cmp`); MISRA C:2012 \
      and SPARK reviews flag it; Lane makes it an error.",
    ),
    (
        "L0882",
        "Retired: a float didn't convert between units",
        "A float stored where another scale of its unit is wanted now converts, as a whole \
      number does (R25, LN-900): `c__centimetres_f := d__metres_f;` multiplies by the \
      binary64 value nearest the exact factor (100 here; `381/1_250` for feet is 0.3048 \
      rounded once), and the product is rounded to nearest even, the one way a float \
      rounds, so no method is written. A reading (R101) then adds the binary64 nearest its \
      change of zero, rounded again. `lane units` lists each conversion. Ada converts \
      only through functions the program writes; MATLAB's `unitConversionFactor` gives a \
      double that the program multiplies by, as Lane does implicitly.",
    ),
    (
        "L0898",
        "A binary64 float stored as binary32 names its rounding",
        "A unit's recipe gives its floats a width (LN-620): `unit volts float 32;` makes \
      every `_f` value in volts an IEEE 754 binary32 number; a unit with no width is \
      binary64. Storing a binary64 value where binary32 is wanted rounds it, and every \
      rounding in Lane is written where it happens (R25), so the store says so: \
      `v__volts_f := reading__millivolts_f.round_nearest_even();`, with `unit millivolts \
      equals 1/1_000 * volts;` binary64, rounds to the nearest binary32 value with ties \
      to even, binary32's one rounding (the other four methods are this error). Where \
      the units' scales differ too, the value narrows first, then is multiplied by the \
      binary32 nearest the factor. One beyond binary32's largest stops (L1009). `lane \
      units` lists every such store. Compared: C narrows `double` to `float` silently on \
      assignment (MISRA C:2012 rule 10.3 forbids it without a cast), Rust needs `x as \
      f32`, and Ada a conversion `Float (X)`; SPARK then proves it can't overflow. Lane \
      writes the rounding itself.",
    ),
    (
        "L0899",
        "binary32 and binary64 floats meet",
        "A unit's recipe gives its floats a width (LN-620), and the two widths never meet \
      unseen. In one operation (`+ - * /`, `compare`) both floats have one width: \
      `v__volts_f * gain__count_f` with volts binary32 and count binary64 is this error. \
      A literal and `to_float(n)` take the width they meet, or the width of where they \
      are stored, and round once to it. Where a binary32 value is stored as binary64 it \
      widens exactly, but not straight from arithmetic: with volts and amps binary32 and \
      watts binary64, `p__watts_f := v__volts_f * i__amps_f;` is this error, since the \
      product rounds to binary32 first, which the binary64 name would hide. Store the \
      product in a binary32 name, then store that name (exact); or store the operands in \
      binary64 names first, to compute in binary64. A binary64 value stored as binary32 \
      is L0898. Compared: C widens `float` to `double` silently, and computes `double d \
      = f * g;` in `float` (MISRA C:2012 rule 10.6 forbids a composite expression \
      widened on assignment, as here); Rust refuses `f32` with `f64` and needs `as`; \
      Ada's distinct types need a written conversion; SPARK proves each.",
    ),
    (
        "L0320",
        "A unit with no square root",
        "`square_root(x)` (LN-906) gives a float in the square root of `x`'s unit: each base \
      unit's power is halved and the scale's exact root is taken, so \
      `square_root(area__square_metres_f)` is metres, `square_root(f__hectares_f)` is 100 \
      metres (a hectare is 10_000 square metres), and `count` gives `count`. A unit with \
      an odd power of a base unit has no square root: `square_root(d__metres_f)` would be \
      in \"square root metres\", which no recipe can name. Nor has a unit whose scale has \
      no exact rational root (`unit acres equals 316_160_658/78_125 * square_metres;`): \
      store the value in `square_metres` first (a float converts, LN-900) and take the \
      root of that. To take the root of a plain number, name it in `count`. Compared: \
      F# units of measure give `sqrt` the unit `'u ^ (1/2)` and allow fractional powers; \
      Boost.Units and Rust's `uom` allow only even powers, as Lane does, so a result's \
      unit is always one a recipe can declare.",
    ),
    (
        "L0321",
        "A byte order and a bit numbering that don't match",
        "A bit encoding's frame names two conventions (LN-910). The bit numbering says how \
      positions count: position p is in byte p / 8, at bit p mod 8 counted from that \
      byte's least significant bit (`ZERO_IS_LEAST_SIGNIFICANT__BIT_NUMBERING`) or from \
      its most significant (`ZERO_IS_MOST_SIGNIFICANT__BIT_NUMBERING`). The byte order says \
      which end of a field's run of positions is its most significant bit: the last \
      (`LEAST_SIGNIFICANT_FIRST__BYTE_ORDER`) or the first \
      (`MOST_SIGNIFICANT_FIRST__BYTE_ORDER`).\n\n\
      Two pairings match, and CAN uses both. Intel order, little-endian (a DBC file's \
      `@1`): `LEAST_SIGNIFICANT_FIRST` with `ZERO_IS_LEAST_SIGNIFICANT`; positions count \
      up from bit 0 of byte 0, and a field's first position is its least significant bit, \
      which is a DBC Intel signal's start bit as written. Motorola order, big-endian (a DBC \
      file's `@0`): `MOST_SIGNIFICANT_FIRST` with `ZERO_IS_MOST_SIGNIFICANT`; positions \
      count from bit 7 of byte 0 down and on into byte 1, and a field's first position is \
      its most significant bit. A DBC Motorola start bit `s` is that bit numbered from \
      each byte's least significant, so its position here is \
      `((8 * (s / 8)) + 7) - (s mod 8)`: \
      `speed__count_i := bits[first + 0 .. first + 15],` is the first two bytes, byte 0 the high \
      one.\n\n\
      The other two pairings put a field's bits in the opposite order to its bytes' own, \
      so every byte a field wider than one bit touches reads reversed, and a frame decodes \
      to wrong values with no error: a warning, since a device could mean it. Write the \
      matching numbering and move each field's `first + k`.",
    ),
    (
        "L1110",
        "The square root of a float below zero",
        "`square_root(x)` of a float below zero has no real result, and a float is never \
      NaN (R59), so the program stops (LN-906). `-0.0` is not below zero: its root is \
      itself, as IEEE 754 says. The check is left out where the operand's form shows it is \
      never below zero (a square `x * x`, a sum, product or quotient of such values, a \
      module constant at least zero, or another square root), since floats have no ranges \
      yet (LN-623); a `--checks none` build refuses any other (L0853). Compared: C's `sqrt` \
      returns NaN and may set `errno`, Rust's `f64::sqrt` returns NaN, and Ada raises \
      `Argument_Error`, a stop as here; SPARK must prove the operand at least zero.",
    ),
    (
        "L1200",
        "A type the FPGA target doesn't hold yet",
        "`lane fpga` (LN-890, design notes 13.12) builds hardware from whole numbers \
      (`_i`), fixed point (`_q`), flags, characters, bytes, bit patterns, choices, and \
      arrays of them with sizes known when compiling. Each is held at the exact width \
      its range gives: `range 0 .. 120` is 7 bits. A float (`_f`) is refused: \
      floating-point logic is large and slow in an FPGA, and fixed point does the same \
      work exactly with a shift or a constant multiplier (LN-108), so the FPGA target \
      starts without floats, as the owner decided. Records are a wire per field. Text, \
      collections, outcomes, arrays of records, and nullable values are not built on \
      the FPGA target yet.\n\
      Fix: hold the value in fixed point (`x__volts_q range 0.0 .. 10.0__volts_q delta \
      1/256`), or keep the work that needs the float on a processor and pass the FPGA \
      only numbers it holds. Compared: Vitis HLS and Intel HLS synthesize C floats \
      into large floating-point cores; Clash and Chisel have no built-in float type \
      in hardware and use fixed-point libraries, as Lane does.",
    ),
    (
        "L1201",
        "An operation the FPGA target doesn't build yet",
        "`lane fpga` synthesizes one pure function: arithmetic, comparisons, `if` and \
      `else if`, `on` over a choice, calls of other functions (inlined), loops (a state \
      machine, one clock cycle a pass), local arrays (registers), and records. It \
      refuses what has no hardware form yet: a procedure, or a call of one (a procedure \
      may read and write files), input and output, views of arrays and whole-array \
      operations, a module-level variable, and a shift by an amount not known when \
      compiling. The message names what was found.\n\
      Fix: move the work out of the function to synthesize, or write it with what the \
      FPGA target builds.",
    ),
    (
        "L1202",
        "The function to synthesize isn't one",
        "`lane fpga <file> --top <name>` names the function that becomes the FPGA \
      module: a function, since a function is pure (it reads only its parameters and \
      constants, and changes nothing), which is what a circuit computes. A procedure \
      may read and write files and the console, which a circuit has no part for. This \
      error is a name that is no function of the file, or a procedure.\n\
      Fix: name a function, `--top area__square_metres_i`.",
    ),
    (
        "L1203",
        "Recursion on the FPGA target",
        "A circuit has no stack: each call of a function is its own copy of the logic \
      (it is inlined), so a function that calls itself, directly or through others, \
      would need a copy for every depth. The FPGA target refuses recursion, even with \
      `-- recursion <= N`, which a processor allows (R5).\n\
      Fix: write the recursion as a loop with `-- decreases`, which becomes a state \
      machine, one clock cycle a pass. Compared: Vitis HLS and Intel HLS refuse \
      recursion too; Clash unrolls it only to a depth known when compiling.",
    ),
    (
        "L1204",
        "A value wider than 128 bits on the FPGA target",
        "The FPGA target computes every value exactly, at the width its interval needs: \
      a product of two 64-bit values is 128 bits, and nothing wraps. An intermediate \
      whose interval goes beyond 128 bits (a product of 128-bit values, say) is \
      refused, since the processor engines stop on it too (L1009) and the widths would \
      only grow; so is a whole number the program holds in 256 bits (its range beyond \
      128 bits, LN-1940), which the processor engines compute with.\n\
      Fix: give the operands narrower ranges, or split the computation.",
    ),
    (
        "L1205",
        "A proven FPGA build with a check left",
        "`lane fpga --checks none` builds hardware with no run-time check: every check the \
      ranges can't prove, and every proof line, would be a `fault__flag` output, and a \
      proven build (R115) has none. This error lists the checks the hardware would \
      still carry: a division whose divisor can be 0, a store outside a range, an \
      index outside its array.\n\
      Fix: prove each check, as for a proven processor build (guard the division, \
      narrow the range, add a `requires`), or build with `--checks needed`, which keeps \
      them as `fault__flag`: a sticky output set when one fails, the result then 0.",
    ),
    (
        "L1206",
        "An array at the FPGA ports with no size",
        "An array parameter or result of the function `lane fpga` synthesizes is a \
      memory inside the module, with a port to load it before `start__flag` (an \
      address, the data, and a write flag) or to read the result after `done__flag`. \
      Its size sets the memory and the address width, so it must be known when \
      compiling. A parameter is written `xs__count_i[]`, any length (R75), so the FPGA \
      target takes the size from a `-- requires xs__count_i.capacity() == 8__count_i;` \
      line; with none, or with a size that is only a bound (`<=`), it can't build the \
      port. An array inside a record at the ports is refused too: the memory port \
      belongs to a parameter or the result itself.\n\
      Fix: add the `requires` line with `==`, or pass the array's elements as \
      parameters. Compared: Vitis HLS needs a constant array size at a port as well \
      (an `ap_memory` or BRAM interface has a fixed depth); Clash's `Vec n` carries \
      its length in the type.",
    ),
    (
        "L1207",
        "A block RAM array used in a way it can't be",
        "On the FPGA target an array of 64 elements or more (`--ram-from` sets the \
      number) is a block RAM: one element read and one written a clock cycle, a read \
      giving its value a cycle later. So it starts from a fill, `{ all := 0 }`, which \
      takes one cycle an element, and it can't be copied whole in one step: a list \
      literal, a copy of another array, or two paths that meet with different arrays \
      in one place would each need every element at once.\n\
      Fix: start the array from a fill and copy into it an element at a time in a \
      loop, or keep it in registers with a higher `--ram-from`. Compared: Vitis HLS \
      copies an array into block RAM with a loop it schedules itself; Clash's \
      `blockRam` starts from a list given when compiling (an initial value of the \
      memory, which Lane's fill is when it is a constant).",
    ),
    (
        "L1208",
        "A loop that can't be unrolled",
        "`lane fpga --unroll <loop>` asks for a loop to be unrolled on the FPGA: logic \
      for every pass, in one clock cycle, with no state. That needs a count known \
      when compiling, or a bound on it (a loop to `n__count_i` with `n__count_i range \
      0 .. 20__count_i` unrolls to 20 passes, each chosen by `n__count_i`). A loop \
      whose bound the circuit's widths give only loosely, such as one counting \
      `m__count_i` down by 1 from `range 0 .. 100_000__count_i`, would be 100,000 \
      copies of its logic, so it is refused after 4,096 passes; so is `--unroll` \
      with a name that is no loop of the program.\n\
      Fix: unroll only a counted loop or a for-each, or leave the loop a state \
      machine, one cycle a pass. Compared: Vitis HLS's `#pragma HLS unroll` needs a \
      constant trip count to unroll fully and otherwise unrolls partly; Chisel \
      unrolls every Scala `for` because it runs when the circuit is built.",
    ),
    (
        "L1209",
        "A task system the FPGA target can't build yet",
        "`lane fpga <file>` with no `--top`, on a program whose bakery block has \
      tasks, builds them as one FPGA module: each task's step a module of its own, \
      run as a process started by its release; shared values as registers that \
      follow logical execution time; channels as FIFOs of their declared capacity; \
      and time as `tick__flag`, set for one clock cycle each unit of the program's \
      clock. It builds periodic tasks, event tasks on a channel, interrupts \
      raised by `<task>__raise__flag`, and a health step told of early \
      interrupts, overruns and first drops; each connection with one writer, a step \
      whose state, items and shared values are single values or records of \
      them (a register a field, as the health step's `task_fault` is), which \
      may hold a block RAM, and a deadline no longer than the period. Refused \
      for now: a device register, a channel two tasks send on \
      (`items__count_i_channel` sent on by `producer` and `producer_too`), an \
      array as a step's state, a shared value or an item, a record from \
      outside, and a time table of partitions (a `schedule` block, LN-2253), \
      whose windows the circuit doesn't gate releases by.\n\
      Fix: give each connection one writer task, or build the program for a \
      processor. Compared: Vitis HLS's dataflow regions connect processes by \
      FIFOs with one writer and one reader each, as Kahn process networks do; \
      Bluespec's FIFOs allow several writers by its rules' scheduling, which \
      Lane would have to make explicit.",
    ),
    (
        "L1210",
        "Retired: VHDL for a task system wasn't built",
        "`lane fpga <file> --vhdl` once refused a program's task system, which the FPGA \
      target wrote as Verilog only. It now writes it as VHDL-2008 too (LN-2062), the \
      same circuit, so nothing raises L1210.",
    ),
    (
        "L0861",
        "A literal with holes has no capacity here",
        "Used as a value (stored, passed, or compared), a literal with holes is text whose \
      capacity is its longest length, worked out when compiling (LN-253): its \
      characters, each whole number's longest decimal form from its declared range or its \
      constant value (20 characters, the widest 64-bit number, with no range), 1 for a \
      character, and each text's capacity. `constant LINE__TEXT := \"Flew \
      {distance__kilometres_i} km\";` with `range 0 .. 40_000__kilometres_i` is text of capacity 13, \
      holding as many characters as the value takes. Stored in text of a smaller \
      capacity, it is checked when the program runs (LN-232), so a line is built with \
      `line__text := \"{line__text}{word__text} \";` (LN-234).\n\
      This error is a literal whose longest length isn't known, because a hole is text \
      whose capacity comes from the caller (a parameter written `[]`), or one stored \
      where a single value is held: it is text, never a character, even with one hole. \
      Written straight to `write_output` or `write_error`, a literal with holes needs no \
      length: each part is written as it is.\n\
      Fix: give the text a fixed capacity, or write it out directly.",
    ),
    (
        "L0862",
        "There is no `print`",
        "Output goes through `write_output`, which writes exactly what it is given, and \
      `write_error` for standard error (R120). `print` wrote a value and a line break and \
      trimmed text's padding; holes do that now: `write_output(\"{x}\\n\");` writes `x` and \
      a line break, a whole number in decimal and text without its padding. One way to \
      write to standard output, and the line break is visible where it is written. A \
      value that isn't a name (a call, an expression) is named first with a constant, \
      since a hole holds only a name (L0115).",
    ),
    (
        "L0872",
        "Built-in not allowed in a proven build",
        "A proven build (`--checks none`, R115) allows no built-in that stops the program when \
      the world outside fails it (LN-223): `read_file` and `file_length` stop when a file \
      can't be read, and `argument(position)` when an argument is longer than 65_536 \
      bytes. Such a failure is not a check the compiler could prove never fails; it \
      depends on the outside. A failure that reaches the program as an outcome is \
      different: `open_file`, `read_chunk`, `create_file`, `write_file` give \
      `FAILED__...` members the program handles, which is ordinary code (R100: \
      validation where a value enters is live code), so it counts as nothing. Each call \
      is reported once, however many ways it can stop.\n\
      Fix: read files with `open_file` and `read_chunk` and handle their outcomes. \
      (`argument` has no outcome form yet: LN-360.)",
    ),
    (
        "L0920",
        "Array operation out of place",
        "An operator works on whole arrays and views, one element at a time (LN-590): \
      `c__count_i := a__count_i + b__count_i;`. Its result is an array that is never \
      stored by itself: it is computed element by element into the place that uses it, \
      so no array is built for it (R5). It stands on the right of `:=` to an array or a \
      view, in a local declaration, as an operand of another array operation, or before a \
      reduction: `(hot__flag and on__flag).count_of(true)`. It is not an argument, a \
      result, a condition, or text to write, and not the value of a declaration outside \
      a procedure. Fortran builds a temporary for an array expression passed as an \
      argument; NumPy allocates one per operator; Lane asks for the place.\n\
      Fix: store it first (`variable total__count_i[N__COUNT_I] range ... := a__count_i + \
      b__count_i;`), then pass the name; or reduce it to one value with `.sum()`, \
      `.minimum()`, `.maximum()`, `.count_of(v)`, `.all_of(v)`, or `.any_of(v)`.",
    ),
    (
        "L0921",
        "Elements an operator can't work on",
        "Array operators work on elements that are numbers, flags, or bit patterns, the \
      values the operators work on one at a time (LN-590). Records and choices compare \
      only whole, with `==` and `!=`, so they have no arithmetic or order; an array that \
      may hold `null` must have each element checked first (R82); text is read and \
      compared whole (R21).\n\
      Fix: for records and choices, count or test elements with `.count_of(v)`, \
      `.all_of(v)`, or `.any_of(v)`; for nullable elements, copy the present ones into an \
      array that holds none, checking each with `on`.",
    ),
    (
        "L0922",
        "Arrays of different shapes",
        "The arrays of an array operation have one shape: the same number of dimensions, \
      with the same names in the same order (R56), and the same length in each (LN-590). \
      One single value may stand beside an array, and stands for every element; nothing \
      else is spread (LN-591): a row is not added to every row of a grid. Lengths known \
      when compiling are compared then; lengths known only when the program runs are \
      compared before the pass (L1011). NumPy spreads a smaller array along matching \
      dimensions by position, a frequent source of silent shape bugs; Fortran requires \
      conformable arrays or a scalar, as Lane does.\n\
      Fix: make the views the same length (the message says both), or write one \
      operation per row with views.",
    ),
    (
        "L0923",
        "Array operation overlapping its target",
        "An array operation writes its target element by element. If a source is a view of \
      the same array at another offset, an element would be read after it was written, or \
      before, depending on the order the elements are visited, which a reader can't see \
      (LN-595). A source may be the target itself (`grid__count_i := grid__count_i + \
      1__count_i;`, each element read and written in the same step), or a view the constants keep \
      apart from it, in some dimension. Fortran gives the result as if the sources were \
      copied first, which needs a hidden copy; Lane refuses instead (R5).\n\
      Fix: to shift elements along an array, write the loop, which shows the order; or \
      copy the source into another array first.",
    ),
    (
        "L0924",
        "Single value read from the target",
        "An array operation reads each element as it writes it. A single value in it, or a \
      position in one of its brackets, that reads the array being written could see an \
      element already written (LN-595): `c__count_i := c__count_i - c__count_i[first];` \
      would subtract the new first element from every later one. Its lengths (`.capacity()`, \
      `last`) never change, so they may be read.\n\
      Fix: name the value first, `constant FIRST__COUNT_I := c__count_i[first];`, then use \
      the name.",
    ),
    (
        "L0925",
        "Reduction of something else",
        "A reduction turns an array into one value (LN-592): `.sum()`, `.minimum()`, and \
      `.maximum()` of whole numbers, and `.count_of(v)`, `.all_of(v)`, and `.any_of(v)` of \
      any elements that compare with `==`. It works on an array, a row, a field, a view, \
      or an array operation, never on a single value or a collection; `minimum(a, b)` and \
      `maximum(a, b)` of two numbers are the built-ins. `.minimum()` and `.maximum()` give \
      null for an empty array unless the lengths are known above 0 when compiling \
      (LN-593): `_i_n` then, as `find` gives.\n\
      Fix: reduce an array or a view; to count other elements, use `.count_of(v)`.",
    ),
    (
        "L0926",
        "`each` needs a function",
        "`x.each(f)` applies the function `f` to every element of `x`, giving an array of \
      the same shape (LN-599): `limited__volts_i := readings__volts_i.each(clamped__volts_i, \
      LIMIT__VOLTS_I);`. `f` is named, not called: a function of this program, pure \
      (R37), whose first parameter takes one element; any arguments after its name are \
      passed unchanged to every call, one for each further parameter. There are no \
      lambdas: a function has a name, a contract, and a unit for its result. A procedure \
      may change things, so it is never applied this way, and a built-in is not yet. \
      Rust's `map` and Python's `map` take a closure; Ada and C write the loop.\n\
      Fix: declare the function, `function clamped__volts_i(v__volts_i range ..., \
      limit__volts_i range ...) range ... { ... } end clamped__volts_i;`, and pass its name.",
    ),
    (
        "L0866",
        "A whole number beyond 64 bits where a 64-bit one is needed",
        "A whole number whose declared range goes beyond 64 bits is held in 128, and one \
      beyond 128 bits in 256 (LN-1403, LN-1940), as Ada lets a range choose its type: a \
      literal or a constant beyond 64 bits is one \
      too, and so is an operation with one as an operand. It is computed with, compared, \
      stored, passed, returned, kept in arrays, records and collections, shown in a hole, \
      and parsed (`parse_integer()` stored straight into one). A 64-bit number widens to it \
      exactly wherever they meet. It narrows to 64 bits only where it is stored into a \
      declared range of 64 bits, which is checked (L1020). Anywhere else a 64-bit number is \
      needed, a 128-bit or 256-bit one is this error: an index or a view's bracket, an array's size, \
      the argument of a built-in other than `minimum`, `maximum`, `absolute_value`, \
      `to_count`, `compare` and `to_float` (which rounds it to the nearest float, ties to \
      even, LN-1575), a shift's amount, the value an `on` chooses by, a \
      recursion's measure, a hole with a bakery format, and an array operation on 128-bit \
      elements. A 256-bit one also can't become a binary32 float or a fixed-point one's \
      float (binary64 only, by `to_float`). `variable c__character := character_from_code(100_000_000_000_000_000_000__count_i);` \
      is this error. Rust and Ada convert explicitly; C and `_BitInt(128)` narrow silently; \
      Zig refuses a narrowing at compile time and asks for `@intCast`.\n\
      Fix: store the value first in a variable whose declared range fits 64 bits, which \
      checks that it fits: `variable code__count_i range 0 .. 127__count_i := 100__count_i;`, \
      then use that name.",
    ),
    (
        "L0867",
        "Printing a position",
        "A position, a whole number in the unit `index` (`at__index_i`, `find`'s result), \
      is counted from where the array starts, and where that is stays hidden (R99): a \
      program writes `first + 3`, never 3. Printing one would show the hidden base, so a \
      position in a hole, `{at__index_i}`, is this error (LN-1482). Print how far it is \
      from `first` instead, a count, which means the same on every engine: \
      `constant AT__COUNT_I := at__index_i - first;`, then `{AT__COUNT_I}`; a nullable \
      position once it is known present. The run-time messages name positions the same \
      way (L1001). Compared: Ada prints `I'Image` against bounds the array chose, \
      `A'First` itself; C, Rust and Python print offsets from 0, Fortran and Lua from 1, \
      so a printed position is read against a convention the reader must know; Lane \
      prints the distance from `first`, whose meaning doesn't depend on one.\n\
      Fix: print `at__index_i - first`, named as a count.",
    ),
    (
        "L0868",
        "`[same as ...]` that names no array parameter",
        "`variable copy__count_i[same as xs__count_i] range 0 .. 9__count_i := xs__count_i;` declares, in a \
      routine, a local of its array parameter `xs__count_i`'s shape: its lengths, known \
      only when the program runs, and its dimensions' names (LN-058). It starts as a copy \
      of the parameter, so its value is the parameter itself. `same as` a name that isn't \
      a parameter of the routine, a single value, a declaration outside a routine, or \
      another starting value is this error. Compared: Ada writes `Copy : Vector := Xs;` \
      and takes `Xs`'s bounds; C99's variable-length array `int copy[n];` takes a length \
      and no value; Rust copies a slice into a `Vec`, on the heap.\n\
      Fix: name an array parameter and start from it, or write a constant size.",
    ),
    (
        "L0869",
        "`[same as xs]` whose most isn't stated",
        "A local of a parameter's shape (LN-058) has storage fixed when compiling (R5): the \
      most the parameter holds, from the routine's `-- requires` (`xs__count_i.capacity() \
      <= MAX__COUNT_I`, `< N`, or `== N`, one line per dimension, `grid__count_i.y.capacity()` \
      for a named one; LN-034), or the parameter's own size when it states one. A \
      parameter with neither is this error. Every call shows the requires line, so the copy \
      always fits. C99's variable-length array sizes the stack when it runs, which MISRA C \
      (rule 18.8) forbids; Ada sizes a secondary stack when it runs; Lane keeps the \
      shape from the parameter and the storage from its stated most.\n\
      Fix: add `-- requires xs__count_i.capacity() <= MAX__COUNT_I;` before the body.",
    ),
    (
        "L0877",
        "Copying a parameter into a local whose size may differ",
        "`variable copy__count_i[8__count_i] range 0 .. 9__count_i := xs__count_i;`, for an array parameter \
      whose length is known only when the program runs, stops when it runs unless the \
      lengths are equal (L1011), so it is refused when compiling unless the routine \
      states the length, `-- requires xs__count_i.capacity() == 8__count_i;` (LN-1652). \
      Text is copied by what it holds and isn't this error. Compared: Ada checks the \
      lengths when it runs (Constraint_Error); SPARK must prove them equal from the \
      subprogram's own precondition, as Lane does; Rust makes the conversion fallible, \
      `<[T; N]>::try_from(xs)`. Filling the rest was weighed and left out: nobody wrote \
      the values of the elements past the parameter's.\n\
      Fix: take the parameter's shape, `variable copy__count_i[same as xs__count_i] range 0 .. 9__count_i := \
      xs__count_i;` (LN-058), or state its length in `-- requires`.",
    ),
    (
        "L0878",
        "A map's `add` of a key known present",
        "`m := m.add(k, v);` adds a key that is missing, and `m[k] := v;` updates one that is \
      present (LN-1524, LN-1550), as Ada's `Insert` and `Replace` split them (Python's \
      `d[k] = v` and Rust's `insert` do either, silently). Where the checker knows the key \
      is present (after `m.contains(k)` was true, after `m[k] is not null`, after the key \
      was added, or inside a `for k in m` that never assigns `m` whole), adding it again is \
      this error, since an add that silently replaces a value hides a key counted twice or \
      a duplicate in the input.\n\
      Fix: update the key with a store, `m[k] := ...`. A program that means \"add or \
      update\" asks first: `start context_new if not m.contains(k) { ... } end \
      context_new;` adds the key there, and updates it after. Where the checker can't \
      tell, a run that adds a key already there stops (L1027).",
    ),
    (
        "L0870",
        "Too many array dimensions",
        "An array has at most 8 dimensions, a named text type's characters included \
      (LN-352). The checker, the VM, and native code share the limit (`limits.rs`), so \
      a program the checker accepts runs on the VM and natively. C requires \
      compilers to accept at least 12 declarators on a type, Fortran 2008 allows 15 ranks; \
      no program here uses more than 3. A project may lower the limit in its bakery, \
      `limits {` with `dimensions: 3,` (LN-525), never raise it past 8: the VM indexes \
      through a buffer of 8.\n\
      Fix: combine two dimensions into one of their product, or keep part of the data in \
      a record.",
    ),
    (
        "L0871",
        "Array too large",
        "An array must fit in the target's memory (LN-353, LN-525): its elements in all, the \
      product of its sizes, at 8 bytes each, and a queue, set, or map's items the same. The \
      memory is the bakery's `target` block's `memory__mebibytes` for the target `--target` \
      chose, 1024 MiB by default, so 134_217_728 (2^27) elements; at most 1536 MiB, the \
      native back end's largest object. It is checked when compiling so no engine fails \
      later (the VM by running out of memory, native code with a different message). The \
      message gives the element count and the sizes it came from.\n\
      Fix: make it smaller, for example by keeping only the part of the data the program \
      needs at once, or give the target more memory.",
    ),
    (
        "L0818",
        "Type mismatch",
        "The value's type doesn't match where it goes: a record or choice must go where the \
      same record or choice is expected (the name's unit says which), and a plain value \
      can't go where a record or choice is expected. Records have no conversions and no \
      inheritance (R87).",
    ),
    (
        "L0901",
        "Constant casing",
        "Every constant is written in UPPER_SNAKE_CASE (R31, LN-003), whether its value is \
      known when compiling (`constant LIMIT__COUNT_I := 10__count_i;`) or worked out while running \
      (`constant TOTAL__COUNT_I := f(x__count_i);`); the compiler tells the two apart. Names \
      are case-insensitive, so this is a style rule the formatter enforces.",
    ),
    (
        "L0902",
        "Name casing",
        "Variables, functions, parameters, and units are written in lower snake_case (R31, \
      LN-003). A value holding a record is a variable like any other: \
      `front__wheel_state`, never with capitals (R79).",
    ),
    (
        "L0906",
        "Type name casing",
        "Type names (records, choices, outcomes, and named text types) are written in \
      lower case (R31, R79, LN-1317): `wheel_state`, `gate`, `wire_name`, the language's \
      own `task_fault` and `task_part` included. A type is a unit, and units are lower \
      case, so the name reads the same where it is declared (`record wheel_state {`) and \
      where it is a value's unit (`front__wheel_state`). Capitals are for constants and \
      choice members (`FRONT__WHEEL_STATE`, `AND__GATE`). Names are case-insensitive (R28), \
      so `wheel_state` is the same name: a capital is a style warning, whose help gives \
      the lower-case name, and the formatter will enforce it.",
    ),
    (
        "L1380",
        "Keyword casing",
        "Keywords are written in lower case (R93, LN-1481): `true`, `if`, `end`, `requires`. \
      Keywords ignore case as names do (R28), so `True` is still `true` and the program \
      means the same; a capital is a style warning, as a name's case is (L0901, L0902, \
      L0906), and its help gives the lower-case word. A word that isn't a keyword where it \
      stands (`requires` outside a proof line) is a name, and is not warned of here. \
      Elsewhere: Ada and Pascal ignore a keyword's case and say nothing; C, Rust and Python \
      are case-sensitive, so `True` is another word from `true` (in Python it is the \
      literal, and `true` a name); Lane keeps Ada's reading \
      and warns, so one spelling is seen everywhere.",
    ),
    (
        "L1381",
        "A module path no `use` line imports",
        "A name may be qualified by the module it is imported from, `parsing::f(x)` or \
      `common::parsing::f(x)` (LN-006): the path before the item's name is the end of a \
      module path one of the file's `use` lines imports (`use local common::parsing { f };`, \
      or for a library `use lib geodesy::distance { ... }`, so `distance::`). This path is \
      the end of none, so it names no module the file knows. The qualified name means \
      exactly what the name alone means; it says where the item comes from, and imports \
      nothing.\n\
      Fix: import the item on a `use` line, and qualify it by that line's module, or write \
      the name alone. Elsewhere: Rust's `use common::parsing;` then `parsing::f()` makes \
      every public item reachable through the module; Ada's `with Parsing;` then \
      `Parsing.F (X)` does the same. Lane lists each item it imports (R26), so the path is \
      a reminder at the call, never a way in.",
    ),
    (
        "L1382",
        "A module path two `use` lines end in",
        "A qualified name's path is the end of the module path of more than one of the \
      file's `use` lines (LN-006): `parsing::f(x)` with both `use local a::parsing { ... };` \
      and `use local b::parsing { ... };`. The path must name one module.\n\
      Fix: write more of the path, `a::parsing::f(x)`.",
    ),
    (
        "L1383",
        "A qualified item not on its module's `use` line",
        "The module a qualified name's path names is imported, but its `use` line doesn't \
      list the item (LN-006): every imported item is listed (R26), qualified or not, so \
      `parsing::helper()` needs `helper` in `use local common::parsing { ..., helper };`. \
      An item renamed with `as` (LN-668) is qualified by its new name, its only name in the \
      file: after `{ digit_value__count_i as value_of__count_i }`, write \
      `parsing::value_of__count_i(c)`.\n\
      Fix: add the item to the line's list, or write the name the file knows it by.",
    ),
    (
        "L1384",
        "A type's new name that can't be used",
        "A type imported from a module's `.liner` may be renamed on its `use` line, `use \
      local common::parsing { text_span as span };` (LN-1340), and then every name in the \
      file whose unit is the type is written with the new name: `first__span`, \
      `parsed__span` for a routine giving one, `spans__span_queue`, and a choice's members \
      (`PARK__GEAR` after `gear_state as gear`). Before the file is checked, each is mapped \
      back to the type's own name, so the program has one type with one name. This new \
      name can't be used: it has `__` (a type's name has none), it is the type's own name, \
      it is already the new name of another type, or it is a type the file's recipes \
      declare, which the mapping would hide.\n\
      Fix: choose another new name, or import the type by its own. Elsewhere: Rust renames \
      a type freely (`use a::TextSpan as Span;`) and Ada declares a subtype (`subtype Span \
      is Parsing.Text_Span;`); neither has the type in its values' names, so neither \
      renames anything else.",
    ),
    (
        "L0904",
        "One statement per line",
        "Each statement goes on its own line (R13).",
    ),
    (
        "L1240",
        "A command declaration that doesn't read",
        "A recipe declares the command line a program takes as a `command` (LN-198): \
      `command head_command {`, then its clauses, then `}`. Its clauses are `summary` \
      and a text (a line of `--help`, as often as needed), `usage_status` and the member \
      of the main procedure's status that a usage error ends with, `options` and where \
      options are read (L1247), `notes` and a block of texts (lines written after the \
      options in `--help`), `unsupported` and a block of names (L1248), and its fields: `option` or \
      `positional`, then a field's line as a record writes it (`lines__count_i range 0 \
      .. 999__count_i`), then a block of the field's clauses. A field's clauses are \
      `short` and `long` (its names, `short \"-n\"`, `long \"--lines\"`), `placeholder` \
      (the value's name in `--help`), `default`, `invalid` (GNU's words for a value that \
      doesn't read or fit), `obsolete` (GNU's older `-5`), `missing` (L1250), `bare` \
      (L1252), `hidden` (L1249), and `help`; a choice option \
      lists the members its options choose, each with its own names and help. Each \
      clause ends with a semicolon. The command declares a record of its own name, \
      which no other type may have, and two commands don't share a name. Elsewhere: \
      Rust's `clap` declares a struct with attributes, Python's `argparse` adds each \
      argument in code, GNU's `getopt_long` takes a table; Lane keeps the whole \
      description in the recipe, beside the types it uses.",
    ),
    (
        "L1241",
        "A command field the command line can't fill",
        "Each field of a command holds a kind of value the runtime reads from a word \
      (LN-198, LN-1852): a flag (`quiet__flag`, an option with no value: given is true); \
      a choice, whose members the options choose (the last one given wins); an outcome \
      whose members each give one word, exactly one of whose options is given (L1256); a whole \
      number with a range written in numbers, read in decimal and checked against the \
      range (at most 18 digits); a word, a record of exactly a byte array and a count \
      from 0 to the array's size (`record file_name` with `bytes__byte` and \
      `size__count_i`), as a read's data is; or repeated words, a record of exactly an \
      array of words and a count from 0 to its size; repeated numbers, a record of exactly \
      an array of whole numbers with a range and the same count; a character \
      (`__character`, one ASCII byte); or a named text type (`type label is text[64__count_i];`, \
      ASCII, no longer than its capacity). A flag or a choice is only an option, never a \
      positional field. A number, a word, a character, or a text may be nullable \
      (`width__count_i_n`): null when not given. Fixed point, floats, outcomes, and \
      collections are not read from the command line yet (LN-2146).",
    ),
    (
        "L1242",
        "An option's names",
        "An option has a short name, a long name, or both: `short \"-n\"` is a dash and one \
      letter or digit, and `long \"--lines\"` is two dashes and lower-case letters, digits, \
      and dashes. Several `long` lines are aliases (`--quiet` and `--silent`). No two \
      options of a command share a name, and none is `--help` or `--version`, which every \
      command with options has, written from its declaration (LN-243). A positional field \
      has no names. A choice option's members are chosen by options of their own, each \
      naming it (`ALWAYS__COLOUR_MODE { short \"-a\"; }`), or by the option's own value \
      when its members have `value` words (L1253). An option with only `obsolete` has no \
      name: it is read only as `-5`. Long names may be shortened to any prefix only one \
      option starts with, as GNU's are (LN-241).",
    ),
    (
        "L1243",
        "A command field's default",
        "A field the command line may leave out has a value then: a flag is false; a \
      choice option has `default` and one of its members; a whole number has `default` \
      and a number in its range, or is nullable (null when not given); a word has \
      `default` and a text no longer than its array, or is nullable; repeated words \
      start with none, or with the `default` word when none is given (`default \"-\"`, \
      as `head` reads standard input). A positional number or word with no default and \
      not nullable must be given; an option like it must say GNU's words for leaving it \
      out, `missing \"...\"` (L1250). `obsolete` belongs to one whole-number option of a \
      command: `obsolete \"-NUM\"` reads a word `-5` as that option with 5, as GNU's \
      `head -5` does.",
    ),
    (
        "L1244",
        "Positional fields",
        "Positional fields are filled by position (LN-242): those with no default, then \
      those with one from the left, with the words left over, and one field of repeated \
      words takes all that remain, wherever it stands, so `cp SOURCE... DEST` is a list \
      then a word. Only one positional field is repeated words: two could not say where \
      one ends.",
    ),
    (
        "L1245",
        "A command's usage status",
        "A usage error (an unknown option, a value that doesn't read, a missing or extra \
      word) ends the program before its main procedure runs, with the status the command \
      names: `usage_status FAILED__HEAD_STATUS`, a member of the main procedure's status \
      choice, which its `exit_code` encoding gives a number (R122). Writing it makes the \
      choice visible: GNU's coreutils mostly exit with 1, Python's `argparse`, Rust's \
      `clap` and Go's `flag` with 2. `--help` and `--version` end with the status's member \
      whose exit code is 0, so the status needs one.",
    ),
    (
        "L1246",
        "A main procedure that takes a command",
        "A program's main procedure may take one parameter, a command declared in a \
      recipe: `procedure head__head_status(arguments__head_command)` (LN-240). It is a \
      procedure, and gives the program's status (R122), since a usage error ends the \
      program with the command's `usage_status`. The parameter is the record alone, with \
      no sizes or range. A procedure with a command parameter that nothing calls is a \
      main procedure: the compiler writes the reading of the command line in its place, \
      and calls it, renamed with `_with_arguments`, with the record filled.",
    ),
    (
        "L1247",
        "Where a command reads options",
        "A command reads options anywhere before `--`, as GNU's `getopt_long` does, unless \
      it says otherwise once: `options before operands;` stops at the first positional \
      word, so `tr o -d` reads `-d` as a set, as GNU's `tr` does (LN-2121); `options \
      none;` reads none, so every word, `--help` too, is a positional word, as GNU's \
      `echo` reads them, and the command declares no option (LN-2124). Every other command \
      has `--help` and `--version`, even with no option of its own. Elsewhere: getopt's \
      `+` and Python's `argparse.REMAINDER` stop at the first operand, Go's `flag` always \
      does, and `clap` has `trailing_var_arg`; Lane writes the choice in the command.",
    ),
    (
        "L1248",
        "An `unsupported` block",
        "`unsupported { short \"-z\"; long \"--zero-terminated\"; }` names options GNU's \
      tool has and this one doesn't build yet (LN-2123). The command knows the names, so a \
      shortened long name is ambiguous as it is in GNU (`--qui` with `--quiet` and \
      `--quilt`), and each is refused with \"PROGRAM: option -z is not supported yet\" and \
      the usage status, never read as an unknown option or a file. The block lists names \
      only, at least one, and they are not in `--help`.",
    ),
    (
        "L1249",
        "A hidden field",
        "`hidden;` leaves a positional field out of `--help`'s usage line, for words a tool \
      takes and ignores, as GNU's `pwd` ignores its operands with a warning. Only a \
      positional field is hidden: an option not built yet is named in `unsupported` \
      instead.",
    ),
    (
        "L1250",
        "An option that must be given",
        "`missing \"you must specify a list of bytes, characters, or fields\";` makes an option \
      one that must be given (LN-1854): leaving it out is a usage error with these words, \
      GNU's, then the \"Try\" line, checked once every option is read and before the \
      positional words are counted. Only an option with one value and no default, not \
      nullable, is required: a number, a word, a character, or a text. A flag, a choice, \
      and a list may always be left out, and a positional field with no default is already \
      required (\"missing operand\"). Elsewhere: `clap` has `required = true`, `argparse` \
      `required=True`, and GNU's `getopt` none, so each tool checks by hand.",
    ),
    (
        "L1252",
        "A value that may be left off",
        "`bare VALUE;` lets an option's value be left off, as getopt's optional arguments \
      (`od -w`, `split --numeric-suffixes`): `-w` alone takes VALUE and `-w8` takes 8; \
      `--width` alone takes VALUE and `--width=8` takes 8. A value is then never taken from \
      the next word, so `-w 8` is `-w` and a positional word `8`, as in GNU. `--help` writes \
      it `-w[N]` or `--width[=N]`. Only an option with a value has one, and it fits the \
      field: a number in its range, a text no longer than its word, one character, a \
      member of a choice.",
    ),
    (
        "L1253",
        "A choice option that takes a value",
        "A choice option with names of its own takes a value that names a member, as GNU's \
      `numfmt --to=si` and `ls --format=long`: each member lists the words that choose it, \
      `SI__SCALE { value \"si\"; }`, and may also have options of its own (`-l` for \
      `--format=long`), the last one given winning. The value is read as GNU's `argmatch` \
      reads it: the word itself, else the start of one member's words (`--to=i` starts \
      `iec` and `iec-i`, so it is ambiguous). Anything else is GNU's usage error \"invalid \
      argument 'x' for '--to'\" (or \"ambiguous argument\"), then \"Valid arguments are:\" and \
      the words, a member's words on one line, then the \"Try\" line, as soon as the option \
      is read. Names on a choice option need a member with a `value`, values need the \
      option's names, and a value is a word of ASCII letters, digits, and signs that no \
      other member has (LN-2154).",
    ),
    (
        "L1254",
        "Options that add a word to a list",
        "`adds \"x2\" { short \"-x\"; }` on an option that holds a list of words makes `-x` \
      add the word `x2` to that list, in order with the option's own values, as GNU's \
      `od -x` is `od -t x2`: `od -x -t c` gives the list `x2`, `c`. Only a list of words \
      has `adds`, the word fits its word record, and an option (a `short` or a `long`) adds \
      it. `--help` writes the line as \"same as -t x2\" unless it has a `help` (LN-2155).",
    ),
    (
        "L1255",
        "An option that chooses a member of another field",
        "`chooses BYTES__TAIL_UNIT;` on an option sets the command's choice option that \
      has the member `BYTES__TAIL_UNIT` each time the option is given, so the last of \
      several such options wins, as GNU's tools read them: `tail -n 5 -c 3` counts bytes \
      and `tail -c 3 -n 5` lines; `md5sum -t --tag` works and `md5sum --tag -t` is refused. \
      The member belongs to exactly one choice option of the command, which then needs \
      no options of its own (`option unit__tail_unit { default LINES__TAIL_UNIT; }`). A \
      positional field, or a choice option itself, has no `chooses`, and an option \
      chooses one member (LN-2157).",
    ),
    (
        "L1256",
        "An outcome option",
        "An option whose type is an outcome takes exactly one of its members' options, as \
      GNU's `cut -b | -c | -f`: each member gives one word (`BYTES__CUT_SELECTION gives \
      list__file_name`) and lists the options that give it, with a `placeholder`; the \
      option says `missing \"...\"`, GNU's words when none is given, and may say \
      `conflict \"...\"`, GNU's words when a second is given (else the last one wins). \
      The program reads the word in the member's `on` branch. `conflict` is only for an \
      outcome option, which has no default (LN-2146).",
    ),
    (
        "L1259",
        "Internal error in a command line's code",
        "The compiler writes, in Lane, the code that reads a declared command line \
      (LN-198), and that code didn't parse. This is the compiler's mistake, never the \
      program's: please report it, with the command declaration.",
    ),
    // ----- regular expressions (LN-476, design notes 10.6a) -----
    (
        "L1220",
        "A pattern that isn't valid POSIX syntax",
        "A pattern known when compiling is read by POSIX's rules for its syntax: basic for \
      `find_basic` and `find_backtracking_basic`, extended for `find_extended` and \
      `find_backtracking_extended` (LN-476). The caret points where it stops being valid: \
      a `[`, `\\(` or `(` never closed, an interval whose least count is above its most \
      or over 255, a class POSIX doesn't name (`[[:word:]]`), a range that runs backwards \
      (`[z-a]`), an escape POSIX gives no meaning (`\\w`, and in basic syntax GNU's `\\+`, \
      `\\?` and `\\|`), a repetition with nothing before it, or a form POSIX leaves \
      undefined (`a**`, an empty alternative `a|`), which Lane refuses rather than give it \
      one library's meaning. A pattern holds at most 9 groups. In a Lane literal `\\` is \
      written `\\\\` and a brace `{{`, so the extended pattern `[0-9]{3}` is written \
      `\"[0-9]{{3}}\"`.\n\
      Compared: GNU's `regcomp` accepts its extensions and gives most undefined forms a \
      meaning of its own; Rust's `regex`, RE2 and Go's `regexp` read a Perl-like syntax \
      instead; GNAT's `GNAT.Regpat` reads Perl's too.",
    ),
    (
        "L1221",
        "A back-reference in a pattern that never backtracks",
        "`\\1` to `\\9` match again what a group matched, which no automaton can do: \
      matching them needs a backtracking search, whose time can grow exponentially with \
      the text. `find_basic` and `find_extended` never backtrack (their time is the \
      text's length times the pattern's size), so a back-reference in their pattern is \
      refused. A backtracking search is asked for by name, with a budget of steps known \
      when compiling: `line__text.find_backtracking_basic(PATTERN, 10_000__count_i)` gives \
      a `backtracked_match`, `FOUND__BACKTRACKED_MATCH` with the match, \
      `NOT_FOUND__BACKTRACKED_MATCH`, or `BUDGET_SPENT__BACKTRACKED_MATCH` when the budget \
      ran out first, which the program handles with `on` like any outcome (R38).\n\
      Compared: RE2, Rust's `regex` and Go's `regexp` refuse back-references outright; \
      GNU's regex and PCRE backtrack with no limit, or with a limit set apart from the \
      call (PCRE's match limit).",
    ),
    (
        "L1222",
        "A pattern too large",
        "A pattern is compiled to an automaton whose size is known when compiling, and a \
      pattern that needs more than 4096 instructions is refused, so the memory its search \
      takes stays small and static (R5). An interval writes out its part once per count \
      (`(ab){3}` is `ababab`), so a large count, or an interval inside an interval \
      (`((a{255}){255}){255}` needs over 16 million), is what usually makes one too \
      large. Write `*` or `+` where any count will do.",
    ),
    (
        "L1223",
        "A pattern not known when compiling",
        "The pattern of `find_basic`, `find_extended` and the backtracking searches is \
      written as a text literal, or as the name of a constant whose value is one, in its \
      function or at the module's level: `constant WORD__TEXT := \"[a-z]*\";`. So it is \
      checked when compiling (L1220, L1221) and its automaton is built then, its size \
      known. A pattern that comes from the program's input, as `grep`'s does, isn't \
      supported yet (LN-1836).",
    ),
    (
        "L1224",
        "A backtracking search's budget out of range",
        "A backtracking search is given its budget of steps as a whole number known when \
      compiling, from 1 to 1_048_576: each instruction the search runs is a step, and its \
      stack holds at most one entry per step, so the budget sizes the stack in static \
      memory (16 bytes a step natively, R5). A budget worked out while the program runs, \
      or one out of that range, is refused: write a constant, \
      `find_backtracking_basic(PATTERN, 10_000__count_i)`.",
    ),
    (
        "L1225",
        "A pattern compiler called without one pattern",
        "`compile_basic`, `compile_extended`, `compile_backtracking_basic` and \
      `compile_backtracking_extended` compile a pattern known only when the program runs \
      (LN-1836), and take exactly one: the pattern, as text or bytes. \
      `compile_extended(argument(1__count_i))` gives a `pattern_result`: \
      `COMPILED__PATTERN_RESULT` with the `compiled__compiled_pattern` to search with, or \
      `MALFORMED__PATTERN_RESULT` with why (`error__pattern_error`) and where \
      (`error_at__index_i`).",
    ),
    (
        "L1226",
        "A compiled pattern made other than by compiling",
        "A `compiled_pattern` holds the program the searches run, as it is: `find_compiled` \
      trusts it to stay inside its own instructions and captures. So only the pattern \
      compilers make one (`compile_basic` and the others, LN-1836): a record literal of \
      `compiled_pattern` is refused, and an assignment into one's fields, as \
      `p__compiled_pattern.groups__count_i := 2__count_i;` is this error. A compiled \
      pattern may be read (`p__compiled_pattern.groups__count_i`), copied whole, passed, \
      and stored in a record or an array.",
    ),
    (
        "L1227",
        "A compiled search without a compiled pattern",
        "`t.find_compiled(p)`, `t.find_backtracking_compiled(p, BUDGET__COUNT_I)` and \
      `t.matches_compiled(p)` search with a pattern compiled while the program runs \
      (LN-1836): `p` is a `compiled_pattern`, from `compile_basic(pattern)` or another \
      compiler's `COMPILED__PATTERN_RESULT`. A pattern known when compiling is searched by \
      `find_basic`, `find_extended` and `matches_basic` instead, which check it then.",
    ),
    (
        "L1060",
        "A compiled pattern with no program the searches can run",
        "A stop when a search reads a `compiled_pattern` whose program is not one the \
      pattern compilers make: an instruction count outside 1 to 4096, or an operand that \
      would reach outside the program or its captures. Only the compilers make a compiled \
      pattern (L1226), so this stop means a fault in the compiler or the memory under it: \
      please report it, with the pattern. The VM checks each instruction as it reads the \
      program.",
    ),
    (
        "L1061",
        "A back-reference searched without backtracking",
        "`find_compiled` and `matches_compiled` never backtrack, so they can't match a \
      back-reference (`\\1`), and stop on a compiled pattern that holds one. \
      `compile_basic` and `compile_extended` refuse a back-reference \
      (`BACK_REFERENCE__PATTERN_ERROR`), so their patterns never stop here; a pattern from \
      `compile_backtracking_basic` or `compile_backtracking_extended` may hold one, which \
      `p.back_references__flag` tells: search such a pattern with \
      `find_backtracking_compiled(p, BUDGET__COUNT_I)`, whose budget bounds its time.",
    ),
    (
        "L1062",
        "A pattern search started past the end",
        "`t.find_compiled_from(p, AT__INDEX_I)` and \
      `t.find_backtracking_compiled_from(p, BUDGET__COUNT_I, AT__INDEX_I)` search `t` from \
      position `AT`, which runs from `first` to one past `last`: at one past `last` only an \
      empty match can be found. A start further on, or before `first`, stops the program. A \
      loop that searches on after each match takes its next start from the match's end, \
      and one past it after an empty match, so it ends once the start is past `last`.",
    ),
    (
        "L1063",
        "A pattern search ended outside the text",
        "`t.find_compiled_within(p, AT__INDEX_I, END__INDEX_I)` and \
      `t.find_backtracking_compiled_within(p, BUDGET__COUNT_I, AT__INDEX_I, END__INDEX_I)` \
      search `t` from position `AT` up to position `END`, where the search is cut: a match \
      ends at `END` or before it, and `$` still matches only at the end of `t` itself. \
      `END` runs from `AT` to one past `last`; an end before the start, or further on than \
      one past `last`, stops the program.",
    ),
    (
        "L1300",
        "Not built for the Cortex-M target yet",
        "`lane build --target cortex-m4` compiles a program to Thumb-2 for a bare-metal \
      Cortex-M4 (LN-1879), from the same IR `lane run` runs. It builds a subset that grows: \
      whole numbers, flags, characters, bit patterns and choices; contexts, `on`, calls \
      and the checks the IR keeps; arrays, records, text and text holes; nullable values, \
      views, unit conversions, fixed point, binary32 floats and bounded recursion. The \
      rest, such as collections, 128-bit and 256-bit whole numbers, fractions, the text helpers and \
      tasks, is refused with this error naming what isn't built, never compiled wrongly \
      (LN-2000). `lane run` still runs the program, and `lane build` for an x86-64 target \
      covers more.",
    ),
    (
        "L1301",
        "A program too large for the Cortex-M target's memory",
        "A Cortex-M program has no heap and no operating system: its code and read-only \
      data go in flash, and its static memory and its stack in RAM, sized when it is \
      built. The stack is the deepest chain of calls' frames, which the compiler adds up, \
      since nothing recurses. The flash and RAM are the chip's target file's regions \
      (the first not writable, and the first writable, LN-1887), or 1 MiB at address 0 \
      and 128 KiB at 0x2000_0000 for `--target cortex-m4`. Keep less in each routine's \
      locals, or name a chip with more memory (LN-2001).",
    ),
    (
        "L1302",
        "A target that isn't a Cortex-M4",
        "`lane build --target <name>` builds Thumb-2 for a bakery `target` block whose \
      `chip` names a target file (LN-560) whose `chip` block says `core: \"cortex-m4\"` \
      (or `cortex-m4f`). This error says which part of that chain is missing: no such \
      target block, no `chip` key, a target file that can't be read, or another core. \
      Other Cortex-M cores are not built yet (LN-2002); `--target cortex-m4` builds for \
      the default memory map with no chip named.",
    ),
    (
        "L1304",
        "A binary64 float on the Cortex-M4",
        "The Cortex-M4's floating-point unit (FPv4-SP) computes binary32 floats only. A \
      float's unit is binary64 unless its recipe says `float 32` (LN-620), and binary64 \
      would need a software library, which isn't built (LN-2004). Give the unit `float \
      32` in its recipe to compute its floats in hardware on the Cortex-M4.",
    ),
    (
        "L1320",
        "Not compiled by the WebAssembly back end yet",
        "`lane build --target wasi-wasm32` compiles a subset of what `lane run` runs. The \
      message names what it met first, such as fractions or tasks. A \
      program is refused whole, never built with a part left out, so a module that \
      builds does what `lane run` does: the same output, the same run-time messages, the \
      same exit status. `lane run` and the native targets still run the program. What is \
      compiled is listed in language/stage0/src/wasm/README.md.",
    ),
    (
        "L1321",
        "A jump into a loop, met by the WebAssembly back end",
        "WebAssembly has no jumps, only nested blocks and loops, so the back end rebuilds \
      the program's loops and `if`s from its jumps. That works when every loop is \
      entered at its top, which is how every Lane loop and context is written. A routine \
      whose code jumps into the middle of a loop can't be rebuilt that way, so it is \
      refused rather than compiled wrong. Lane code can't write such a jump, so this is a \
      fault of the compiler: please report it. `lane run` and the native targets still \
      run the program.",
    ),
    (
        "L1460",
        "A WebAssembly module's call stack is larger than its target gives",
        "WebAssembly's call stack belongs to the engine that runs the module, so the \
      module can't reserve it. The compiler bounds the deepest stack the program can use, \
      from its calls and each recursion's stated depth (R5), by a stated model of a \
      frame (language/stage0/src/wasm/stack.rs), and writes it into the module (the \
      `lane.stack` section). The target says how much stack the engine gives: \
      `stack__kibibytes` in a bakery `target` block whose `system` is `wasi-wasm32`, or \
      wasmtime's default, 512 KiB, for `--target wasi-wasm32`. A bound larger than that \
      could run out mid-run, which the engine reports as a trap rather than a Lane \
      error, so the module isn't built. Lower a recursion's depth, keep fewer values in \
      the deepest routines, or give the target a larger `stack__kibibytes` and run the \
      module with that stack (`lane run --target` does; wasmtime takes \
      `-W max-wasm-stack=<bytes>`) (LN-2034).",
    ),
    (
        "L1461",
        "A WebAssembly module's memory is larger than its target gives",
        "A WebAssembly module's memory is laid out when compiling: the runtime's scratch \
      words, the output buffer, and every array, text and record the program holds \
      (R5). The target's `memory__mebibytes` (in a bakery `target` block whose `system` \
      is `wasi-wasm32`) says how much the host gives; a module that needs more isn't \
      built. Hold smaller arrays, or give the target more memory (LN-2031).",
    ),
];

/// A code written another way, `311` or `L311`, as `L0311` (LN-1498).
pub fn normalized(code: &str) -> Option<String> {
    let digits = code
        .strip_prefix(['L', 'l'])
        .unwrap_or(code)
        .trim_start_matches('0');
    if digits.is_empty() || digits.len() > 4 || !digits.bytes().all(|b| b.is_ascii_digit()) {
        return None;
    }
    Some(format!("L{digits:0>4}"))
}

/// The explained codes nearest an unknown one, as `: the nearest are ...`,
/// or nothing.
pub fn near(code: &str) -> String {
    let Some(n) = normalized(code).and_then(|c| c[1..].parse::<i64>().ok()) else {
        return String::new();
    };
    let mut codes: Vec<(i64, &str)> = EXPLANATIONS
        .iter()
        .filter_map(|(c, _, _)| c[1..].parse::<i64>().ok().map(|k| ((k - n).abs(), *c)))
        .collect();
    codes.sort();
    codes.dedup();
    let shown: Vec<String> = codes
        .iter()
        .take(4)
        .map(|(_, c)| format!("`{c}`"))
        .collect();
    format!("; the nearest explained codes are {}", shown.join(", "))
}

/// Every explained code with its title, one per line, in order.
pub fn list() -> String {
    let mut entries: Vec<(&str, &str)> = EXPLANATIONS.iter().map(|(c, t, _)| (*c, *t)).collect();
    entries.sort();
    entries.dedup_by_key(|(c, _)| *c);
    entries.iter().map(|(c, t)| format!("{c}  {t}\n")).collect()
}

pub fn explain(code: &str) -> Option<String> {
    let code_upper = code.to_ascii_uppercase();
    EXPLANATIONS
        .iter()
        .find(|(c, _, _)| *c == code_upper)
        .map(|(c, title, text)| format!("{c}: {title}\n\n{text}\n"))
}
