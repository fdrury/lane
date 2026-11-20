//! The process interface (provisional, design notes 13.10): the program's
//! arguments, standard input and output as bytes, files opened, created,
//! or appended to by name, the current folder, and the exit status. The VM and the tree-walker share this, as they
//! share `collections.rs`; the native back end compiles the same built-ins
//! (`native/codegen/io.rs`).
//!
//! The types these built-ins give are declared once, in Lane, in the
//! language's own recipe ([`RECIPE`]), which every program reads before its
//! own recipes. Raw bytes are `bits8`: Lane text is 7-bit ASCII (R21), and a
//! tool such as `cat` passes any byte through.

use std::collections::HashMap;
use std::io::{Read, Write};
use std::rc::Rc;

use crate::interp::{rt, RecordInfo, RecordValue, Value, R};
use crate::span::Span;

/// The bytes a `Byte_Chunk` holds: what one `read_chunk` reads at most,
/// and the longest argument.
pub const CHUNK: usize = 65536;

/// The name diagnostics give the language's recipe.
pub const RECIPE_FILE: &str = "lane.recipe";

/// The types the language provides (provisional).
pub const RECIPE: &str = "// The language's own recipe: the types its built-ins give (provisional).

// Why a file can't be opened or read.
choice File_Error {
    NOT_FOUND__FILE_ERROR,
    PERMISSION_DENIED__FILE_ERROR,
    IS_A_DIRECTORY__FILE_ERROR,
    NOT_A_DIRECTORY__FILE_ERROR,
    OTHER__FILE_ERROR,
    NO_SPACE__FILE_ERROR,
}

// Up to 65_536 bytes, of which the first `size__count_i` are used.
record Byte_Chunk {
    bytes__bits8[65_536];
    size__count_i range 0 to 65_536;
}

outcome Open_Result {
    OPENED__OPEN_RESULT gives file__count_i range 0 to 9_223_372_036_854_775_807,
    FAILED__OPEN_RESULT gives open_error__file_error,
}

outcome Read_Result {
    DATA__READ_RESULT gives chunk__byte_chunk,
    ENDED__READ_RESULT,
    FAILED__READ_RESULT gives read_error__file_error,
}

outcome Write_Result {
    WRITTEN__WRITE_RESULT,
    FAILED__WRITE_RESULT gives write_error__file_error,
}

outcome Folder_Result {
    FOUND__FOLDER_RESULT gives folder__byte_chunk,
    FAILED__FOLDER_RESULT gives folder_error__file_error,
}
";

/// The members of `File_Error`, in order.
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
    "set_exit_status",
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
const STANDARD_INPUT: i128 = 0;

/// What a running program sees of its process.
pub struct Process<'a> {
    /// The arguments after the program's name.
    pub arguments: Vec<Vec<u8>>,
    input: Box<dyn Read + 'a>,
    error: Box<dyn Write + 'a>,
    /// The status to exit with when the program ends normally.
    pub exit_status: u8,
    files: HashMap<i128, std::fs::File>,
    next_file: i128,
    /// The folder relative paths start from, if not the current one (for
    /// tests, which share one current folder).
    pub directory: Option<std::path::PathBuf>,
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
            files: HashMap::new(),
            // 0, 1, and 2 are the standard streams, as on Linux.
            next_file: 3,
            directory: None,
        }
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
            "argument_count" => Ok(Some(Value::Int(self.arguments.len() as i128))),
            "argument" => {
                let k = int(&args[0])?;
                let count = self.arguments.len();
                let Some(bytes) = usize::try_from(k).ok().and_then(|k| self.arguments.get(k))
                else {
                    return Err(no_argument(k, count as i128, span));
                };
                if bytes.len() > CHUNK {
                    return Err(rt(
                        "L1011",
                        span,
                        format!("argument {k} is longer than a Byte_Chunk ({CHUNK} bytes)"),
                    ));
                }
                Ok(Some(chunk(&record("byte_chunk"), bytes)))
            }
            "write_output" => {
                let bytes = bytes_of(&args[0], name, span)?;
                out.write_all(&bytes)
                    .map_err(|e| rt("L1022", span, format!("cannot write standard output: {e}")))?;
                Ok(None)
            }
            "write_error" => {
                let bytes = bytes_of(&args[0], name, span)?;
                // Errors are ignored, as for `print`: there is nowhere left
                // to report them.
                let _ = self.error.write_all(&bytes);
                Ok(None)
            }
            "set_exit_status" => {
                let status = int(&args[0])?;
                self.exit_status = u8::try_from(status).map_err(|_| bad_status(status, span))?;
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
                        member(&info, 0, "OPENED__OPEN_RESULT", Some(payload))
                    }
                    Err(e) => {
                        let payload = ("open_error__file_error", file_error(&e));
                        member(&info, 1, "FAILED__OPEN_RESULT", Some(payload))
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
                    Ok(()) => member(&info, 0, "WRITTEN__WRITE_RESULT", None),
                    Err(e) => {
                        let payload = ("write_error__file_error", file_error(&e));
                        member(&info, 1, "FAILED__WRITE_RESULT", Some(payload))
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
                    if b.len() > CHUNK {
                        Err(std::io::Error::other("longer than a Byte_Chunk"))
                    } else {
                        Ok(b)
                    }
                });
                Ok(Some(match bytes {
                    Ok(b) => {
                        let data = chunk(&record("byte_chunk"), &b);
                        member(
                            &info,
                            0,
                            "FOUND__FOLDER_RESULT",
                            Some(("folder__byte_chunk", data)),
                        )
                    }
                    Err(e) => {
                        let payload = ("folder_error__file_error", file_error(&e));
                        member(&info, 1, "FAILED__FOLDER_RESULT", Some(payload))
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
                    Ok(0) => member(&info, 1, "ENDED__READ_RESULT", None),
                    Ok(n) => {
                        let data = chunk(&record("byte_chunk"), &buffer[..n]);
                        member(
                            &info,
                            0,
                            "DATA__READ_RESULT",
                            Some(("chunk__byte_chunk", data)),
                        )
                    }
                    Err(e) => {
                        let payload = ("read_error__file_error", file_error(&e));
                        member(&info, 2, "FAILED__READ_RESULT", Some(payload))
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
pub fn no_argument(k: i128, count: i128, span: Span) -> crate::diag::Diagnostic {
    rt(
        "L1001",
        span,
        format!("argument {k} doesn't exist: the program has {count} argument(s)"),
    )
    .with_help("argument positions count from 0; check `argument_count()` first")
}

/// L1021: an exit status outside 0..255.
pub fn bad_status(status: i128, span: Span) -> crate::diag::Diagnostic {
    rt(
        "L1021",
        span,
        format!("exit status {status} is outside 0..255"),
    )
}

/// The bytes a write or a path stands for: a `bits8` array (or view) or
/// value, text, a character, or a whole number in decimal.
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
        v => byte(v).map(|b| vec![b]),
    };
    bytes.ok_or_else(|| {
        rt(
            "L1010",
            span,
            format!(
                "`{name}` takes bytes (`bits8`), text, a character, or a number, not a {}",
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

/// A `File_Error` member for an I/O error.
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

/// A `Byte_Chunk` holding `bytes` (at most [`CHUNK`]), zero after them.
fn chunk(info: &Rc<RecordInfo>, bytes: &[u8]) -> Value {
    let mut items: Vec<Value> = bytes
        .iter()
        .map(|b| Value::Bits {
            value: *b as u64,
            width: 8,
        })
        .collect();
    items.resize(CHUNK, Value::Bits { value: 0, width: 8 });
    Value::Record(Rc::new(RecordValue {
        info: info.clone(),
        fields: vec![Value::array(items), Value::Int(bytes.len() as i128)],
    }))
}

/// An outcome (lowered to its record, `outcomes.rs`): member number `k`,
/// named `member`, with its payload field and value, if it has one. The
/// other payloads stay null, as in an outcome literal.
fn member(info: &Rc<RecordInfo>, k: usize, member: &str, payload: Option<(&str, Value)>) -> Value {
    let mut fields = vec![Value::Null; info.fields.len()];
    fields[0] = Value::Choice {
        index: k as u32,
        member: Rc::from(member),
    };
    if let Some((field, value)) = payload {
        let at = info
            .fields
            .iter()
            .position(|f| f == field)
            .unwrap_or_else(|| panic!("`{}` has a field `{field}`", info.name));
        fields[at] = value;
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
        let in_function = "function first__count_i(void) range 0 to 65_536 {
    variable got__read_result := read_chunk(standard_input());
    start context_got on got__read_result {
        DATA__READ_RESULT {
            return got__read_result.chunk__byte_chunk.size__count_i;
        }
        ENDED__READ_RESULT, FAILED__READ_RESULT {
            return 0;
        }
    } end context_got
}

procedure main(void) {
    print(first__count_i());
    return;
}
";
        assert_eq!(codes(in_function), ["L0622"]);
        // The language's types are there for every program to use.
        let in_procedure = "procedure main(void) {
    constant WORD__BYTE_CHUNK := argument(0);
    write_output(WORD__BYTE_CHUNK.bytes__bits8[first for WORD__BYTE_CHUNK.size__count_i]);
    set_exit_status(argument_count());
    return;
}
";
        assert!(codes(in_procedure).is_empty(), "{:?}", codes(in_procedure));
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
