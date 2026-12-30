//! The process interface (design notes 13.10): the program's arguments,
//! standard input and output as bytes, files opened, created, or appended
//! to by name, and the current folder. The exit status is the main procedure
//! procedure's result, a status the program declares with its exit codes
//! (R37, R122, `start.rs`). The VM uses this, as it uses
//! `collections.rs`; the native back end compiles the same built-ins
//! (`native/codegen/io.rs`).
//!
//! The types these built-ins give are declared once, in Lane, in the
//! language's own recipe ([`RECIPE`]), which every program reads before its
//! own recipes. Raw data is an array of `byte` (LN-246): Lane text is 7-bit
//! ASCII (R21), and a tool such as `cat` passes any byte through. A byte is
//! held as an 8-bit pattern by every engine; the checker keeps the two
//! apart (`units.rs`).

use std::collections::HashMap;
use std::io::{Read, Write};
use std::rc::Rc;

use crate::span::Span;
use crate::value::{rt, RecordInfo, RecordValue, Value, R};

/// What one `read_chunk` reads at most (the size of `data__byte`), and the
/// longest argument.
pub const CHUNK: usize = 65536;

/// The longest path `current_folder` gives (the size of `folder__byte`):
/// Linux's `PATH_MAX`.
pub const FOLDER: usize = 4096;

/// The name diagnostics give the language's recipe.
pub const RECIPE_FILE: &str = "lane.recipe";

/// The types the language provides.
pub const RECIPE: &str = "// The language's own recipe: the types its built-ins give.

// Why a file can't be opened or read (provisional).
choice file_error {
    NOT_FOUND__FILE_ERROR,
    PERMISSION_DENIED__FILE_ERROR,
    IS_A_DIRECTORY__FILE_ERROR,
    NOT_A_DIRECTORY__FILE_ERROR,
    OTHER__FILE_ERROR,
    NO_SPACE__FILE_ERROR,
}

outcome open_result {
    OPENED__OPEN_RESULT gives file__count_i range 0 .. 9_223_372_036_854_775_807__count_i,
    FAILED__OPEN_RESULT gives open_error__file_error,
}

// A read: DATA with the bytes, of which the first `size__count_i` were
// filled, the end, or why it failed.
outcome read_result {
    DATA__READ_RESULT gives (data__byte[65_536__count_i], size__count_i range 1__count_i .. 65_536__count_i),
    ENDED__READ_RESULT,
    FAILED__READ_RESULT gives read_error__file_error,
}

outcome write_result {
    WRITTEN__WRITE_RESULT,
    FAILED__WRITE_RESULT gives write_error__file_error,
}

// The current folder: FOUND with its path, the first
// `folder_size__count_i` bytes of `folder__byte`, or why it can't be found.
outcome folder_result {
    FOUND__FOLDER_RESULT gives (folder__byte[4_096__count_i], folder_size__count_i range 1__count_i .. 4_096__count_i),
    FAILED__FOLDER_RESULT gives folder_error__file_error,
}

// What `on compare(a, b)` acts on (R20): `a` above `b`, the two
// overlapping (equal, while no error band is declared, R12), or `a`
// below `b`. Its arms are written `above`, `overlap` and `below`.
choice compare_outcome {
    ABOVE__COMPARE_OUTCOME,
    OVERLAP__COMPARE_OUTCOME,
    BELOW__COMPARE_OUTCOME,
}

// Where a pattern matched (LN-476, 10.6a): the first position, counted
// from `first` of the text searched, and how many characters.
record pattern_span {
    at__index_i range 0 .. 9_223_372_036_854_775_806__index_i;
    length__count_i range 0 .. 9_223_372_036_854_775_807__count_i;
}

// A match: where the whole match is, and where each group is, in the
// order their opening parentheses come; null for a group that took no
// part, or that the pattern doesn't have.
record pattern_match {
    at__index_i range 0 .. 9_223_372_036_854_775_806__index_i;
    length__count_i range 0 .. 9_223_372_036_854_775_807__count_i;
    groups__pattern_span_n[9__count_i];
}

// A backtracking search: the match, none, or the budget of steps spent
// before the search could tell.
outcome backtracked_match {
    FOUND__BACKTRACKED_MATCH gives found__pattern_match,
    NOT_FOUND__BACKTRACKED_MATCH,
    BUDGET_SPENT__BACKTRACKED_MATCH,
}

// Why a pattern compiled while running is refused (LN-1836), named after
// POSIX's `REG_` codes where one fits.
choice pattern_error {
    BAD_REPETITION__PATTERN_ERROR,
    BAD_ESCAPE__PATTERN_ERROR,
    TRAILING_BACKSLASH__PATTERN_ERROR,
    BAD_BACK_REFERENCE__PATTERN_ERROR,
    UNCLOSED_BRACKET__PATTERN_ERROR,
    UNCLOSED_GROUP__PATTERN_ERROR,
    UNOPENED_GROUP__PATTERN_ERROR,
    UNMATCHED_BRACE__PATTERN_ERROR,
    BAD_INTERVAL__PATTERN_ERROR,
    BAD_RANGE__PATTERN_ERROR,
    BAD_CLASS__PATTERN_ERROR,
    BAD_COLLATING__PATTERN_ERROR,
    EMPTY_ALTERNATIVE__PATTERN_ERROR,
    NOT_ASCII__PATTERN_ERROR,
    TOO_MANY_GROUPS__PATTERN_ERROR,
    BACK_REFERENCE__PATTERN_ERROR,
    TOO_LARGE__PATTERN_ERROR,
}

// A pattern compiled while running: its groups, whether it holds a
// back-reference, and its program as the searches read it, in the
// capacity the language fixes (4096 instructions of 32 bytes, after a
// header of 32).
record compiled_pattern {
    groups__count_i range 0 .. 9__count_i;
    back_references__flag;
    program__byte[131_104__count_i];
}

// A pattern compiled, or why not and where.
outcome pattern_result {
    COMPILED__PATTERN_RESULT gives compiled__compiled_pattern,
    MALFORMED__PATTERN_RESULT gives (error__pattern_error, error_at__index_i range 0 .. 9_223_372_036_854_775_806__index_i),
}
";

/// The members of `compare_outcome`, in order (`floats::compare`).
pub const COMPARE_OUTCOMES: [&str; 3] = [
    "ABOVE__COMPARE_OUTCOME",
    "OVERLAP__COMPARE_OUTCOME",
    "BELOW__COMPARE_OUTCOME",
];

/// The members of `file_error`, in order.
const FILE_ERRORS: [&str; 6] = [
    "NOT_FOUND__FILE_ERROR",
    "PERMISSION_DENIED__FILE_ERROR",
    "IS_A_DIRECTORY__FILE_ERROR",
    "NOT_A_DIRECTORY__FILE_ERROR",
    "OTHER__FILE_ERROR",
    "NO_SPACE__FILE_ERROR",
];

/// The process built-ins (the others are in the engines).
pub const NAMES: &[&str] = &[
    "argument_count",
    "argument",
    "write_output",
    "write_error",
    "standard_input",
    "open_file",
    "read_chunk",
    "close_file",
    "create_file",
    "append_file",
    "write_file",
    "current_folder",
];

/// The file number of standard input.
const STANDARD_INPUT: i64 = 0;

/// What a running program sees of its process.
pub struct Process<'a> {
    /// The arguments after the program's name.
    pub arguments: Vec<Vec<u8>>,
    input: Box<dyn Read + 'a>,
    error: Box<dyn Write + 'a>,
    /// The status to exit with when the program ends normally: the start
    /// procedure's result, or 0.
    pub exit_status: u8,
    /// The exit code of each member of the main procedure's status, in member
    /// order (R122, `start::exit_codes`); empty for a main procedure that gives
    /// nothing.
    pub exit_codes: Vec<u8>,
    files: HashMap<i64, std::fs::File>,
    next_file: i64,
    /// The folder relative paths start from, if not the current one (for
    /// tests, which share one current folder).
    pub directory: Option<std::path::PathBuf>,
    /// The running system of a program with tasks (`tasks::run`): its
    /// connections and the job that runs now.
    pub tasks: Option<Box<crate::tasks::run::Live>>,
}

impl<'a> Process<'a> {
    pub fn new(
        arguments: Vec<Vec<u8>>,
        input: Box<dyn Read + 'a>,
        error: Box<dyn Write + 'a>,
    ) -> Process<'a> {
        Process {
            arguments,
            input,
            error,
            exit_status: 0,
            exit_codes: Vec::new(),
            files: HashMap::new(),
            // 0, 1, and 2 are the standard streams, as on Linux.
            next_file: 3,
            directory: None,
            tasks: None,
        }
    }

    /// End with the main procedure's status, the member at `index` of its choice:
    /// the process exits with that member's exit code (R122).
    pub fn set_status(&mut self, index: u32) {
        self.exit_status = self.exit_codes.get(index as usize).copied().unwrap_or(1);
    }

    /// Give `next` the files this process has open, for a debugger that
    /// starts the program again in a new VM and replays it (LN-1585).
    pub fn hand_over_files(&mut self, next: &mut Process<'_>) {
        next.files = std::mem::take(&mut self.files);
        next.next_file = self.next_file;
    }

    /// The process `lane run` runs in: its standard input and error.
    pub fn real(arguments: Vec<Vec<u8>>) -> Process<'static> {
        Process::new(
            arguments,
            Box::new(std::io::stdin()),
            Box::new(std::io::stderr()),
        )
    }

    /// Run the built-in `name` (one of [`NAMES`]) on `args`. `out` is
    /// standard output; `records` finds a record type of the program by
    /// its lowercased name (the language's recipe declares them all).
    pub fn call(
        &mut self,
        name: &str,
        args: Vec<Value>,
        out: &mut dyn Write,
        records: &dyn Fn(&str) -> Option<Rc<RecordInfo>>,
        span: Span,
    ) -> R<Option<Value>> {
        let int = |v: &Value| match v {
            Value::Int(i) => Ok(*i),
            v => Err(rt(
                "L1010",
                span,
                format!("expected a number, found a {}", v.kind()),
            )),
        };
        let record = |name: &str| {
            records(name).unwrap_or_else(|| panic!("the language's recipe declares `{name}`"))
        };
        match name {
            "argument_count" => Ok(Some(Value::Int(self.arguments.len() as i64))),
            "argument" => {
                let k = int(&args[0])?;
                let count = self.arguments.len();
                let Some(bytes) = usize::try_from(k).ok().and_then(|k| self.arguments.get(k))
                else {
                    return Err(no_argument(k, count as i64, span));
                };
                if bytes.len() > CHUNK {
                    return Err(long_argument(k, span));
                }
                Ok(Some(byte_array(bytes, bytes.len())))
            }
            "write_output" => {
                let bytes = bytes_of(&args[0], name, span)?;
                out.write_all(&bytes)
                    .map_err(|e| rt("L1022", span, format!("cannot write standard output: {e}")))?;
                Ok(None)
            }
            "write_error" => {
                let bytes = bytes_of(&args[0], name, span)?;
                // Errors are ignored: there is nowhere left
                // to report them.
                let _ = self.error.write_all(&bytes);
                Ok(None)
            }
            "standard_input" => Ok(Some(Value::Int(STANDARD_INPUT))),
            "open_file" | "create_file" | "append_file" => {
                let path = bytes_of(&args[0], name, span)?;
                let info = record("open_result");
                let path = match &self.directory {
                    Some(d) => d.join(path_from(&path)),
                    None => path_from(&path),
                };
                // A created file gets mode 0666 less the umask on Unix, as
                // GNU's tools create one.
                let mut options = std::fs::OpenOptions::new();
                match name {
                    "open_file" => options.read(true),
                    "create_file" => options.write(true).create(true).truncate(true),
                    _ => options.append(true).create(true),
                };
                Ok(Some(match options.open(path) {
                    Ok(f) => {
                        let file = self.next_file;
                        self.next_file += 1;
                        self.files.insert(file, f);
                        let payload = ("file__count_i", Value::Int(file));
                        member(&info, 0, "OPENED__OPEN_RESULT", &[payload])
                    }
                    Err(e) => {
                        let payload = ("open_error__file_error", file_error(&e));
                        member(&info, 1, "FAILED__OPEN_RESULT", &[payload])
                    }
                }))
            }
            "write_file" => {
                let file = int(&args[0])?;
                let bytes = bytes_of(&args[1], name, span)?;
                let info = record("write_result");
                let written = match self.files.get_mut(&file) {
                    Some(f) => f.write_all(&bytes),
                    None => Err(std::io::Error::other("not an open file")),
                };
                Ok(Some(match written {
                    Ok(()) => member(&info, 0, "WRITTEN__WRITE_RESULT", &[]),
                    Err(e) => {
                        let payload = ("write_error__file_error", file_error(&e));
                        member(&info, 1, "FAILED__WRITE_RESULT", &[payload])
                    }
                }))
            }
            "current_folder" => {
                let info = record("folder_result");
                let folder = match &self.directory {
                    Some(d) => Ok(d.clone()),
                    None => std::env::current_dir(),
                };
                let bytes = folder.map(|f| bytes_from(&f)).and_then(|b| {
                    if b.len() > FOLDER {
                        Err(std::io::Error::other("longer than folder__byte"))
                    } else {
                        Ok(b)
                    }
                });
                Ok(Some(match bytes {
                    Ok(b) => member(
                        &info,
                        0,
                        "FOUND__FOLDER_RESULT",
                        &[
                            ("folder__byte", byte_array(&b, FOLDER)),
                            ("folder_size__count_i", Value::Int(b.len() as i64)),
                        ],
                    ),
                    Err(e) => {
                        let payload = ("folder_error__file_error", file_error(&e));
                        member(&info, 1, "FAILED__FOLDER_RESULT", &[payload])
                    }
                }))
            }
            "read_chunk" => {
                let file = int(&args[0])?;
                let info = record("read_result");
                let mut buffer = vec![0u8; CHUNK];
                let got = loop {
                    let r = if file == STANDARD_INPUT {
                        self.input.read(&mut buffer)
                    } else if let Some(f) = self.files.get_mut(&file) {
                        f.read(&mut buffer)
                    } else {
                        Err(std::io::Error::other("not an open file"))
                    };
                    match r {
                        Err(e) if e.kind() == std::io::ErrorKind::Interrupted => continue,
                        r => break r,
                    }
                };
                Ok(Some(match got {
                    Ok(0) => member(&info, 1, "ENDED__READ_RESULT", &[]),
                    Ok(n) => member(
                        &info,
                        0,
                        "DATA__READ_RESULT",
                        &[
                            ("data__byte", byte_array(&buffer[..n], CHUNK)),
                            ("size__count_i", Value::Int(n as i64)),
                        ],
                    ),
                    Err(e) => {
                        let payload = ("read_error__file_error", file_error(&e));
                        member(&info, 2, "FAILED__READ_RESULT", &[payload])
                    }
                }))
            }
            "close_file" => {
                let file = int(&args[0])?;
                self.files.remove(&file);
                Ok(None)
            }
            _ => unreachable!("not a process built-in: {name}"),
        }
    }
}

/// L1001: an argument position outside the arguments.
pub fn no_argument(k: i64, count: i64, span: Span) -> crate::diag::Diagnostic {
    rt(
        "L1001",
        span,
        format!("argument {k} doesn't exist: the program has {count} argument(s)"),
    )
    .with_help("argument positions count from 0; check `argument_count()` first")
}

/// L1011: an argument longer than [`CHUNK`] bytes.
pub fn long_argument(k: i64, span: Span) -> crate::diag::Diagnostic {
    rt(
        "L1011",
        span,
        format!("argument {k} is longer than 65_536 bytes"),
    )
}

/// The bytes a write or a path stands for: a `byte` or `bits8` array (or
/// view) or value, text, a character, or a whole number in decimal.
fn bytes_of(v: &Value, name: &str, span: Span) -> R<Vec<u8>> {
    let byte = |v: &Value| match v {
        Value::Char(c) => Some(*c),
        Value::Bits {
            value,
            width: 0 | 8,
        } => u8::try_from(*value).ok(),
        _ => None,
    };
    let bytes = match v {
        Value::Array(items) => items.iter().map(byte).collect::<Option<Vec<u8>>>(),
        Value::Int(n) if matches!(name, "write_output" | "write_error") => {
            Some(n.to_string().into_bytes())
        }
        // A float's exact decimal (`floats::show`), as in a hole.
        Value::Float(x) if matches!(name, "write_output" | "write_error") => {
            Some(crate::floats::show(*x).into_bytes())
        }
        Value::Float32(x) if matches!(name, "write_output" | "write_error") => {
            Some(crate::floats::show(f64::from(*x)).into_bytes())
        }
        v => byte(v).map(|b| vec![b]),
    };
    bytes.ok_or_else(|| {
        rt(
            "L1010",
            span,
            format!(
                "`{name}` takes bytes (`byte` or `bits8`), text, a character, or a number, not a {}",
                v.kind()
            ),
        )
    })
}

#[cfg(unix)]
fn path_from(bytes: &[u8]) -> std::path::PathBuf {
    use std::os::unix::ffi::OsStrExt;
    std::path::PathBuf::from(std::ffi::OsStr::from_bytes(bytes))
}

#[cfg(not(unix))]
fn path_from(bytes: &[u8]) -> std::path::PathBuf {
    std::path::PathBuf::from(String::from_utf8_lossy(bytes).into_owned())
}

/// A path's bytes: as they are on Unix; in UTF-8 on Windows, as the
/// arguments are (a name that isn't valid UTF-16 gets replacement
/// characters).
#[cfg(unix)]
fn bytes_from(path: &std::path::Path) -> Vec<u8> {
    use std::os::unix::ffi::OsStrExt;
    path.as_os_str().as_bytes().to_vec()
}

#[cfg(not(unix))]
fn bytes_from(path: &std::path::Path) -> Vec<u8> {
    path.to_string_lossy().into_owned().into_bytes()
}

/// A `file_error` member for an I/O error.
fn file_error(e: &std::io::Error) -> Value {
    use std::io::ErrorKind;
    let k = match e.kind() {
        ErrorKind::NotFound => 0,
        ErrorKind::PermissionDenied => 1,
        ErrorKind::IsADirectory => 2,
        ErrorKind::NotADirectory => 3,
        ErrorKind::StorageFull => 5,
        _ => 4,
    };
    Value::Choice {
        index: k as u32,
        member: Rc::from(FILE_ERRORS[k]),
    }
}

/// An array of `size` bytes holding `bytes` (at most `size`), zero after
/// them. A byte is held as an 8-bit pattern.
fn byte_array(bytes: &[u8], size: usize) -> Value {
    let mut items: Vec<Value> = bytes
        .iter()
        .map(|b| Value::Bits {
            value: *b as u64,
            width: 8,
        })
        .collect();
    items.resize(size, Value::Bits { value: 0, width: 8 });
    Value::array(items)
}

/// An outcome (lowered to its record, `outcomes.rs`): member number `k`,
/// named `member`, with its payload fields and values. The other payloads
/// stay null, as in an outcome literal.
fn member(info: &Rc<RecordInfo>, k: usize, member: &str, payloads: &[(&str, Value)]) -> Value {
    let mut fields = vec![Value::Null; info.fields.len()];
    fields[0] = Value::Choice {
        index: k as u32,
        member: Rc::from(member),
    };
    for (field, value) in payloads {
        let at = info
            .fields
            .iter()
            .position(|f| f == field)
            .unwrap_or_else(|| panic!("`{}` has a field `{field}`", info.name));
        fields[at] = value.clone();
    }
    Value::Record(Rc::new(RecordValue {
        info: info.clone(),
        fields,
    }))
}

#[cfg(test)]
mod tests {
    use super::*;

    fn codes(src: &str) -> Vec<&'static str> {
        crate::check_source(src).iter().map(|d| d.code).collect()
    }

    #[test]
    fn only_procedures_open_and_read_files() {
        let in_function = "function first__count_i(void) range 0 .. 65_536__count_i {
    variable got__read_result := read_chunk(standard_input());
    start context_got on got__read_result {
        DATA__READ_RESULT {
            return got__read_result.size__count_i;
        }
        ENDED__READ_RESULT, FAILED__READ_RESULT {
            return 0;
        }
    } end context_got;
} end first__count_i;

procedure main(void) {
    write_output(\"{first__count_i()}\");
    write_output(\"\\n\");
    return;
} end main;
";
        // `read_chunk` acts on the outside world and `standard_input` reads
        // it (LN-015): each is for procedures only.
        assert_eq!(codes(in_function), ["L0622", "L0622"]);
        // The language's types are there for every program to use.
        let in_procedure = "procedure got__count_i(void) range 0 .. 1__count_i {
    variable got__read_result := read_chunk(standard_input());
    write_output(argument(0));
    start context_got on got__read_result {
        DATA__READ_RESULT {
            write_output(got__read_result.data__byte[first .. first + (got__read_result.size__count_i - 1__count_i)]);
            return 0;
        }
        ENDED__READ_RESULT, FAILED__READ_RESULT {
            return 1__count_i;
        }
    } end context_got;
} end got__count_i;
";
        assert!(codes(in_procedure).is_empty(), "{:?}", codes(in_procedure));
        // A built-in procedure's result is the whole value of a statement
        // (R37), and the old status built-in names its replacement.
        let misused = "procedure main(void) {
    write_output(read_chunk(standard_input()) == read_chunk(standard_input()));
    set_exit_status(1__count_i);
    return;
} end main;
";
        assert_eq!(codes(misused), ["L0630", "L0832", "L0630", "L0632"]);
    }

    #[test]
    fn only_procedures_read_the_outside_world() {
        // LN-015, LN-201: a function's result depends on its parameters
        // alone, so no function reads a file, its length, or the
        // arguments, and no proof line does.
        let reads = "function size__count_i(void) range 0 .. 1_000_000__count_i {
    return file_length(\"input.txt\");
} end size__count_i;

function text_size__count_i(void) range 0 .. 1_000_000__count_i {
    return read_file(\"input.txt\").capacity();
} end text_size__count_i;

function given__count_i(void) range 0 .. 1_000_000__count_i {
    return argument_count();
} end given__count_i;

function first__count_i(void) range 0 .. 65_536__count_i {
    return argument(0).capacity();
} end first__count_i;

function input__count_i(void) range 0 .. 9_223_372_036_854_775_807__count_i {
    return standard_input();
} end input__count_i;

procedure guarded(k__count_i range 0 .. 9__count_i)
-- requires k__count_i < argument_count();
{
    return;
} end guarded;
";
        let found: Vec<(&str, u32)> = crate::check_source(reads)
            .iter()
            .map(|d| (d.code, d.span.line))
            .collect();
        assert_eq!(
            found,
            [
                ("L0622", 2),
                ("L0622", 6),
                ("L0622", 10),
                ("L0622", 14),
                ("L0622", 18),
                ("L0908", 22),
            ]
        );
        let help = crate::check_source(reads)[0]
            .help
            .clone()
            .unwrap_or_default();
        assert!(help.starts_with("make it a procedure"), "{help}");
        // A procedure reads them anywhere in an expression, as a view.
        let in_procedure = "procedure first__count_i(void) range 0 .. 65_536__count_i {
    return 0 if argument_count() == 0;
    return argument(0).capacity() + (file_length(\"input.txt\") * 0);
} end first__count_i;
";
        assert!(codes(in_procedure).is_empty(), "{:?}", codes(in_procedure));
    }

    #[test]
    fn bytes_are_data() {
        let src = "procedure main(void) {
    variable b__byte := to_byte(\"a\");
    variable c__bits8 := 0x1;
    variable n__count_i range 0 .. 255__count_i := to_count(b__byte);
    write_output(b__byte == to_byte(n__count_i));
    write_output(b__byte + b__byte);
    write_output(b__byte == c__bits8);
    write_output(b__byte == \"a\");
    c__bits8 := b__byte;
    b__byte := 1__count_i;
    return;
} end main;
";
        let found: Vec<(&str, u32)> = crate::check_source(src)
            .iter()
            .map(|d| (d.code, d.span.line))
            .collect();
        assert_eq!(
            found,
            [
                // A flag has nothing to write (LN-940).
                ("L0834", 5),
                ("L0835", 6),
                ("L0834", 7),
                ("L0835", 7),
                ("L0834", 8),
                ("L0835", 8),
                ("L0835", 9),
                ("L0835", 10)
            ]
        );
    }

    #[test]
    fn writes_take_bytes_text_characters_and_numbers() {
        let span = Span::default();
        let text = Value::array(vec![Value::Char(b'h'), Value::Char(b'i')]);
        assert_eq!(bytes_of(&text, "write_output", span).unwrap(), b"hi");
        let bytes = Value::array(vec![Value::Bits {
            value: 0xC3,
            width: 8,
        }]);
        assert_eq!(bytes_of(&bytes, "write_output", span).unwrap(), [0xC3]);
        assert_eq!(
            bytes_of(&Value::Int(-12), "write_output", span).unwrap(),
            b"-12"
        );
        assert!(bytes_of(&Value::Int(1), "open_file", span).is_err());
        assert!(bytes_of(&Value::Bool(true), "write_output", span).is_err());
    }
}
