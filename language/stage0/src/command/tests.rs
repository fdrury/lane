//! Tests of declared commands (LN-198): the checker's diagnostics for
//! declarations, GNU's conventions as the written parser reads them,
//! `--help` and `--version`, and the VM, native code, and (on Windows,
//! with WSL) a Linux executable agreeing on every case.

use std::path::{Path, PathBuf};

use crate::native::target::Target;
use crate::Recipe;

/// The program every case runs: it writes each field it is given.
const SHOW: &str = "// Writes each field of the command line it is given.
procedure write_word(label__text[], word__word) {
    write_output(label__text);
    write_output(\" [\");
    write_output(word__word.bytes__byte[first .. first + (word__word.size__count_i - 1__count_i)]);
    write_output(\"]\\n\");
    return;
} end write_word;

procedure main__main_status(arguments__main_command) {
    constant WIDTH__COLUMNS_I_N := arguments__main_command.width__columns_i_n;
    constant OUTPUT__WORD_N := arguments__main_command.output__word_n;
    constant LAST__WORD_N := arguments__main_command.last__word_n;
    write_output(\"lines {arguments__main_command.lines__count_i}\\n\");
    start context_width on WIDTH__COLUMNS_I_N {
        null {
            write_output(\"width none\\n\");
            leave context_width;
        }
        not null {
            write_output(\"width {WIDTH__COLUMNS_I_N}\\n\");
            leave context_width;
        }
    } end context_width;
    start context_quiet if arguments__main_command.quiet__flag {
        write_output(\"quiet\\n\");
        leave context_quiet;
    } end context_quiet;
    start context_all if arguments__main_command.all__flag {
        write_output(\"all\\n\");
        leave context_all;
    } end context_all;
    start context_colour on arguments__main_command.colour__colour_mode {
        NEVER__COLOUR_MODE {
            write_output(\"colour never\\n\");
            leave context_colour;
        }
        ALWAYS__COLOUR_MODE {
            write_output(\"colour always\\n\");
            leave context_colour;
        }
        AUTO__COLOUR_MODE {
            write_output(\"colour auto\\n\");
            leave context_colour;
        }
    } end context_colour;
    start context_output on OUTPUT__WORD_N {
        null {
            leave context_output;
        }
        not null {
            write_word(\"output\", OUTPUT__WORD_N);
            leave context_output;
        }
    } end context_output;
    start loop_patterns for pattern__word in arguments__main_command.patterns__words.items__word[first .. first + (arguments__main_command.patterns__words.count__count_i - 1__count_i)] {
        write_word(\"pattern\", pattern__word);
        restart loop_patterns;
    } end loop_patterns;
    write_word(\"first\", arguments__main_command.first__word);
    start loop_rest for rest__word in arguments__main_command.rest__words.items__word[first .. first + (arguments__main_command.rest__words.count__count_i - 1__count_i)] {
        write_word(\"rest\", rest__word);
        restart loop_rest;
    } end loop_rest;
    start context_last on LAST__WORD_N {
        null {
            leave context_last;
        }
        not null {
            write_word(\"last\", LAST__WORD_N);
            leave context_last;
        }
    } end context_last;
    return SUCCESS__MAIN_STATUS;
} end main__main_status;
";

const TYPES: &str = "unit columns;

record word {
    bytes__byte[16__count_i];
    size__count_i range 0 .. 16__count_i;
}

record words {
    items__word[3__count_i];
    count__count_i range 0 .. 3__count_i;
}

choice colour_mode {
    NEVER__COLOUR_MODE,
    ALWAYS__COLOUR_MODE,
    AUTO__COLOUR_MODE,
}

choice main_status {
    SUCCESS__MAIN_STATUS,
    USAGE__MAIN_STATUS,
}

encoding main_status exit_code {
    SUCCESS__MAIN_STATUS := 0,
    USAGE__MAIN_STATUS := 2,
}
";

const COMMAND: &str = "command main_command {
    summary \"Write what the command line says.\";
    usage_status USAGE__MAIN_STATUS;
    option lines__count_i range 0 .. 1_000__count_i {
        short \"-n\";
        long \"--lines\";
        obsolete \"-NUM\";
        placeholder \"NUM\";
        default 10__count_i;
        invalid \"invalid number of lines\";
        help \"write NUM lines\";
    }
    option width__columns_i_n range 1__columns_i .. 80__columns_i {
        short \"-w\";
        long \"--width\";
        placeholder \"COLS\";
        help \"use COLS columns\";
    }
    option quiet__flag {
        short \"-q\";
        long \"--quiet\";
        long \"--silent\";
        help \"write less\";
    }
    option all__flag {
        short \"-a\";
        long \"--all\";
        help \"write all\";
    }
    option colour__colour_mode {
        default NEVER__COLOUR_MODE;
        ALWAYS__COLOUR_MODE {
            long \"--colour\";
            help \"colour always\";
        }
        AUTO__COLOUR_MODE {
            long \"--colour-auto\";
            help \"colour when it is a terminal\";
        }
    }
    option output__word_n {
        short \"-o\";
        long \"--output\";
        placeholder \"FILE\";
        help \"write to FILE\";
    }
    option patterns__words {
        short \"-e\";
        long \"--expression\";
        placeholder \"PATTERN\";
        help \"match PATTERN\";
    }
    positional first__word {
        placeholder \"FIRST\";
        help \"FIRST is required.\";
    }
    positional rest__words {
        placeholder \"REST\";
    }
    positional last__word_n {
        placeholder \"LAST\";
    }
    notes {
        \"A note after the options.\";
    }
}
";

fn recipes(command: &str) -> Vec<Recipe> {
    vec![Recipe {
        file: "main.recipe".into(),
        source: format!("{TYPES}\n{command}"),
    }]
}

/// The diagnostics' codes for a program with this command.
fn codes(command: &str, src: &str) -> Vec<&'static str> {
    let (_, diags) = crate::front_end_with(src, &recipes(command));
    diags
        .iter()
        .filter(|d| d.severity == crate::diag::Severity::Error)
        .map(|d| d.code)
        .collect()
}

#[derive(Debug, Clone, PartialEq, Eq)]
struct Ran {
    stdout: String,
    stderr: String,
    exit: i32,
}

/// A temporary folder, removed when dropped.
struct Folder(PathBuf);

impl Drop for Folder {
    fn drop(&mut self) {
        let _ = std::fs::remove_dir_all(&self.0);
    }
}

fn wsl() -> bool {
    cfg!(windows)
        && std::process::Command::new("wsl.exe")
            .args(["-e", "true"])
            .output()
            .is_ok_and(|o| o.status.success())
}

fn run_exe(cmd: &mut std::process::Command) -> Ran {
    let o = cmd
        .stdin(std::process::Stdio::null())
        .output()
        .expect("the executable runs");
    Ran {
        stdout: String::from_utf8_lossy(&o.stdout).into_owned(),
        stderr: String::from_utf8_lossy(&o.stderr).into_owned(),
        exit: o.status.code().unwrap_or(-1),
    }
}

/// Runs `src` with each list of arguments: on the VM, natively for this
/// machine, and, on Windows with WSL, as a Linux executable. Every run
/// must agree with the VM's; gives the VM's.
fn agreeing(name: &str, command: &str, src: &str, cases: &[&[&str]]) -> Vec<Ran> {
    let recipes = recipes(command);
    let (program, diags) = crate::front_end_with(src, &recipes);
    let errors: Vec<_> = diags
        .iter()
        .filter(|d| d.severity == crate::diag::Severity::Error)
        .collect();
    assert!(errors.is_empty(), "{errors:#?}");
    let entry = "main__main_status";
    let dir = std::env::temp_dir().join(format!("lane-command-{}-{name}", std::process::id()));
    std::fs::create_dir_all(&dir).unwrap();
    let folder = Folder(dir.clone());
    let files = vec![("main.lane".to_string(), src.to_string())];
    let host = Target::host();
    let exe = crate::native::codegen::build_files_for(&program, entry, files.clone(), host)
        .expect("builds natively")
        .exe;
    let exe_path = match host.extension() {
        Some(ext) => folder.0.join(format!("{name}.{ext}")),
        None => folder.0.join(name),
    };
    std::fs::write(&exe_path, exe).unwrap();
    #[cfg(unix)]
    {
        use std::os::unix::fs::PermissionsExt;
        std::fs::set_permissions(&exe_path, std::fs::Permissions::from_mode(0o755)).unwrap();
    }
    let linux = wsl().then(|| {
        let exe = crate::native::codegen::build_files_for(&program, entry, files, Target::LinuxX64)
            .expect("builds for Linux")
            .exe;
        let path = folder.0.join(format!("{name}_linux"));
        std::fs::write(&path, exe).unwrap();
        format!("./{name}_linux")
    });
    let mut out = Vec::new();
    for args in cases {
        let vm = vm_run(&program, &diags, entry, args, &dir);
        if !cfg!(target_os = "macos") {
            let native = run_exe(std::process::Command::new(&exe_path).args(*args));
            assert_eq!(native, vm, "native and VM disagree on {args:?}");
        }
        if let Some(linux) = &linux {
            let ran = run_exe(
                std::process::Command::new("wsl.exe")
                    .arg("--cd")
                    .arg(&dir)
                    .args(["-e", linux])
                    .args(*args),
            );
            assert_eq!(ran, vm, "Linux and VM disagree on {args:?}");
        }
        out.push(vm);
    }
    out
}

fn vm_run(
    program: &crate::ast::Program,
    diags: &[crate::diag::Diagnostic],
    entry: &str,
    args: &[&str],
    dir: &Path,
) -> Ran {
    let mut stdout = Vec::new();
    let mut stderr = Vec::new();
    let process = crate::process::Process::new(
        args.iter().map(|a| a.as_bytes().to_vec()).collect(),
        Box::new(std::io::empty()),
        Box::new(&mut stderr),
    );
    let r = crate::run_process(
        program.clone(),
        diags.to_vec(),
        entry,
        dir.to_path_buf(),
        &mut stdout,
        process,
    );
    let exit = match &r {
        Ok((_, status)) => i32::from(*status),
        Err(d) => panic!("the VM stopped: {d:#?}"),
    };
    Ran {
        stdout: String::from_utf8_lossy(&stdout).into_owned(),
        stderr: String::from_utf8_lossy(&stderr).into_owned(),
        exit,
    }
}

/// Every GNU convention the parser follows, on every engine.
#[test]
fn gnu_conventions_on_every_engine() {
    let cases: &[&[&str]] = &[
        // Clusters, values attached and apart, long values both ways.
        &["-qan5", "one"],
        &["-n", "5", "-w7", "one"],
        &["--lines=7", "--width", "9", "one"],
        // An unambiguous prefix, aliases of one option, and a whole name
        // that is also a prefix of another (`--colour`).
        &["--lin=3", "--sil", "--colour", "one"],
        &["--colour-a", "one"],
        // Options after positional words, `--`, and `-` as a word.
        &["one", "two", "-q", "--", "-n", "-"],
        // The older `-5`, and the last choice winning.
        &["-12", "--colour", "--colour-auto", "one"],
        // Repeated options, and an optional word filled after the list.
        &[
            "-e",
            "x",
            "--expression=y",
            "-o",
            "out",
            "one",
            "two",
            "three",
            "four",
        ],
        &["-ex", "-e", "", "one", "2"],
        // Usage errors, each ending with status 2.
        &[],
        &["-x", "one"],
        &["-n"],
        &["--lines"],
        &["--frobnicate"],
        &["--co", "one"],
        &["--quiet=yes", "one"],
        &["-n", "x", "one"],
        &["-n", "1001", "one"],
        &["-w", "0", "one"],
        &["one", "seventeen_bytes_x"],
        &["-e", "a", "-e", "b", "-e", "c", "-e", "d", "one"],
        &["one", "2", "3", "4", "5", "6"],
        // Help and version end at once, whatever follows.
        &["--help", "-x"],
        &["--vers"],
    ];
    let ran = agreeing("conventions", COMMAND, SHOW, cases);
    let shown: Vec<String> = ran
        .iter()
        .map(|r| format!("{}{}exit {}\n", r.stdout, r.stderr, r.exit))
        .collect();
    let want = [
        "lines 5\nwidth none\nquiet\nall\ncolour never\nfirst [one]\nexit 0\n",
        "lines 5\nwidth 7\ncolour never\nfirst [one]\nexit 0\n",
        "lines 7\nwidth 9\ncolour never\nfirst [one]\nexit 0\n",
        "lines 3\nwidth none\nquiet\ncolour always\nfirst [one]\nexit 0\n",
        "lines 10\nwidth none\ncolour auto\nfirst [one]\nexit 0\n",
        "lines 10\nwidth none\nquiet\ncolour never\nfirst [one]\nrest [two]\nrest [-n]\nlast [-]\nexit 0\n",
        "lines 12\nwidth none\ncolour auto\nfirst [one]\nexit 0\n",
        "lines 10\nwidth none\ncolour never\noutput [out]\npattern [x]\npattern [y]\nfirst [one]\nrest [two]\nrest [three]\nlast [four]\nexit 0\n",
        "lines 10\nwidth none\ncolour never\npattern [x]\npattern []\nfirst [one]\nlast [2]\nexit 0\n",
        "main: missing operand\nTry 'main --help' for more information.\nexit 2\n",
        "main: invalid option -- 'x'\nTry 'main --help' for more information.\nexit 2\n",
        "main: option requires an argument -- 'n'\nTry 'main --help' for more information.\nexit 2\n",
        "main: option '--lines' requires an argument\nTry 'main --help' for more information.\nexit 2\n",
        "main: unrecognized option '--frobnicate'\nTry 'main --help' for more information.\nexit 2\n",
        "main: option '--co' is ambiguous; possibilities: '--colour' '--colour-auto'\nTry 'main --help' for more information.\nexit 2\n",
        "main: option '--quiet' doesn't allow an argument\nTry 'main --help' for more information.\nexit 2\n",
        "main: invalid number of lines: 'x'\nexit 2\n",
        "main: invalid number of lines: '1001'\nexit 2\n",
        "main: invalid argument: '0'\nexit 2\n",
        "main: argument longer than 16 bytes for LAST\nTry 'main --help' for more information.\nexit 2\n",
        "main: --expression given more than 3 times\nTry 'main --help' for more information.\nexit 2\n",
        "main: more than 3 REST arguments\nTry 'main --help' for more information.\nexit 2\n",
    ];
    for (k, w) in want.iter().enumerate() {
        assert_eq!(&shown[k], w, "case {:?}", cases[k]);
    }
    let help = &ran[want.len()];
    assert_eq!(help.exit, 0);
    assert_eq!(
        help.stdout,
        "Usage: main [OPTION]... FIRST [REST]... [LAST]
Write what the command line says.

FIRST is required.

Mandatory arguments to long options are mandatory for short options too.
  -n, --lines=NUM          write NUM lines
  -w, --width=COLS         use COLS columns
  -q, --quiet, --silent    write less
  -a, --all                write all
      --colour             colour always
      --colour-auto        colour when it is a terminal
  -o, --output=FILE        write to FILE
  -e, --expression=PATTERN  match PATTERN
      --help               display this help and exit
      --version            output version information and exit

A note after the options.
"
    );
    let version = &ran[want.len() + 1];
    assert_eq!((version.stdout.as_str(), version.exit), ("main\n", 0));
}

/// A command with no option that looks like a number reads `-5` as a
/// positional word (Python argparse's rule); a command that declares no
/// options reads every word as a positional one, `--` and `--help` too.
#[test]
fn negative_numbers_and_commands_without_options() {
    let command = "record numbers {
    items__word[3__count_i];
    count__count_i range 0 .. 3__count_i;
}

command main_command {
    usage_status USAGE__MAIN_STATUS;
    option verbose__flag {
        short \"-v\";
        help \"say more\";
    }
    positional low__count_i range -50__count_i .. 50__count_i {
        placeholder \"LOW\";
        default 1__count_i;
        invalid \"invalid number\";
    }
    positional high__count_i range -50__count_i .. 50__count_i {
        placeholder \"HIGH\";
        invalid \"invalid number\";
    }
}
";
    let src = "procedure main__main_status(arguments__main_command) {
    write_output(\"{arguments__main_command.low__count_i} {arguments__main_command.high__count_i}\\n\");
    start context_verbose if arguments__main_command.verbose__flag {
        write_output(\"verbose\\n\");
        leave context_verbose;
    } end context_verbose;
    return SUCCESS__MAIN_STATUS;
} end main__main_status;
";
    let ran = agreeing(
        "numbers",
        command,
        src,
        &[
            &["-5"],
            &["-5", "-v", "7"],
            &["x"],
            &["1", "2", "3"],
            &["-v5"],
        ],
    );
    let shown: Vec<String> = ran
        .iter()
        .map(|r| format!("{}{}{}", r.stdout, r.stderr, r.exit))
        .collect();
    assert_eq!(shown[0], "1 -5\n0");
    assert_eq!(shown[1], "-5 7\nverbose\n0");
    assert_eq!(shown[2], "main: invalid number: 'x'\n2");
    assert_eq!(
        shown[3],
        "main: extra operand '3'\nTry 'main --help' for more information.\n2"
    );
    assert_eq!(
        shown[4],
        "main: invalid option -- '5'\nTry 'main --help' for more information.\n2"
    );
    let raw = "command main_command {
    usage_status USAGE__MAIN_STATUS;
    options none;
    positional all__words {
        placeholder \"WORD\";
    }
}
";
    let src = "procedure main__main_status(arguments__main_command) {
    start loop_words for word__word in arguments__main_command.all__words.items__word[first .. first + (arguments__main_command.all__words.count__count_i - 1__count_i)] {
        write_output(word__word.bytes__byte[first .. first + (word__word.size__count_i - 1__count_i)]);
        write_output(\"|\");
        restart loop_words;
    } end loop_words;
    return SUCCESS__MAIN_STATUS;
} end main__main_status;
";
    let ran = agreeing("raw", raw, src, &[&["-n", "--", "--help"], &[]]);
    assert_eq!(ran[0].stdout, "-n|--|--help|");
    assert_eq!((ran[1].stdout.as_str(), ran[1].exit), ("", 0));
}

/// A command with no options still reads `--help` and `--version`
/// (LN-2124), a hidden positional field is left out of the usage line, and
/// `write_usage_error` writes the program's own usage errors; with
/// `options none;` a usage error has no "Try" line, since there is no
/// `--help`.
#[test]
fn help_without_options_hidden_fields_and_usage_errors() {
    let command = "command main_command {
    summary \"Write the words.\";
    usage_status USAGE__MAIN_STATUS;
    positional all__words {
        placeholder \"WORD\";
        hidden;
    }
}
";
    let src = "procedure main__main_status(arguments__main_command) {
    start context_none if arguments__main_command.all__words.count__count_i == 0 {
        write_usage_error(\"no words\");
        return USAGE__MAIN_STATUS;
    } end context_none;
    start loop_words for word__word in arguments__main_command.all__words.items__word[first .. first + (arguments__main_command.all__words.count__count_i - 1__count_i)] {
        write_output(word__word.bytes__byte[first .. first + (word__word.size__count_i - 1__count_i)]);
        write_output(\"|\");
        restart loop_words;
    } end loop_words;
    return SUCCESS__MAIN_STATUS;
} end main__main_status;
";
    let ran = agreeing(
        "plain",
        command,
        src,
        &[
            &["a", "-", "-5"],
            &[],
            &["--help"],
            &["--vers"],
            &["-x"],
            &["--help=x"],
            &["--", "--help"],
        ],
    );
    let shown: Vec<String> = ran
        .iter()
        .map(|r| format!("{}{}{}", r.stdout, r.stderr, r.exit))
        .collect();
    assert_eq!(shown[0], "a|-|-5|0");
    assert_eq!(
        shown[1],
        "main: no words\nTry 'main --help' for more information.\n2"
    );
    assert_eq!(
        shown[2],
        "Usage: main [OPTION]...\nWrite the words.\n\n      --help               display this help and exit\n      --version            output version information and exit\n0"
    );
    assert_eq!(shown[3], "main\n0");
    assert_eq!(
        shown[4],
        "main: invalid option -- 'x'\nTry 'main --help' for more information.\n2"
    );
    assert_eq!(
        shown[5],
        "main: option '--help' doesn't allow an argument\nTry 'main --help' for more information.\n2"
    );
    assert_eq!(shown[6], "--help|0");
    // With `options none;`, no line points to a `--help` there isn't.
    let raw = "command main_command {
    usage_status USAGE__MAIN_STATUS;
    options none;
    positional first__word {
        placeholder \"FIRST\";
    }
}
";
    let src = "procedure main__main_status(arguments__main_command) {
    start context_dash if arguments__main_command.first__word.size__count_i == 0 {
        write_usage_error(\"an empty word\");
        return USAGE__MAIN_STATUS;
    } end context_dash;
    write_output(arguments__main_command.first__word.bytes__byte[first .. first + (arguments__main_command.first__word.size__count_i - 1__count_i)]);
    return SUCCESS__MAIN_STATUS;
} end main__main_status;
";
    let ran = agreeing("bare", raw, src, &[&["--help"], &[], &["a", "b"], &[""]]);
    let shown: Vec<String> = ran
        .iter()
        .map(|r| format!("{}{}{}", r.stdout, r.stderr, r.exit))
        .collect();
    assert_eq!(shown[0], "--help0");
    assert_eq!(shown[1], "main: missing operand\n2");
    assert_eq!(shown[2], "main: extra operand 'b'\n2");
    assert_eq!(shown[3], "main: an empty word\n2");
}

/// `options before operands;` stops reading options at the first
/// positional word (LN-2121); `unsupported` names are known, refused, and
/// make a prefix ambiguous (LN-2123); and a digit in a cluster starts the
/// older number (LN-2125).
#[test]
fn options_first_unsupported_names_and_digits_in_clusters() {
    let command = "command main_command {
    usage_status USAGE__MAIN_STATUS;
    options before operands;
    option lines__count_i range 0 .. 1_000__count_i {
        short \"-n\";
        obsolete \"-NUM\";
        default 10__count_i;
        invalid \"invalid number of lines\";
    }
    option quiet__flag {
        short \"-q\";
        long \"--quiet\";
    }
    unsupported {
        short \"-z\";
        long \"--zero-terminated\";
    }
    unsupported {
        long \"--quilt\";
    }
    positional all__words {
        placeholder \"WORD\";
    }
}
";
    let src = "procedure main__main_status(arguments__main_command) {
    write_output(\"lines {arguments__main_command.lines__count_i}\\n\");
    start context_quiet if arguments__main_command.quiet__flag {
        write_output(\"quiet\\n\");
        leave context_quiet;
    } end context_quiet;
    start loop_words for word__word in arguments__main_command.all__words.items__word[first .. first + (arguments__main_command.all__words.count__count_i - 1__count_i)] {
        write_output(word__word.bytes__byte[first .. first + (word__word.size__count_i - 1__count_i)]);
        write_output(\"|\");
        restart loop_words;
    } end loop_words;
    return SUCCESS__MAIN_STATUS;
} end main__main_status;
";
    let ran = agreeing(
        "first",
        command,
        src,
        &[
            &["-q12", "a"],
            &["-12", "-q"],
            &["a", "-q", "--"],
            &["--", "-q"],
            &["-qz"],
            &["--zero"],
            &["--qui"],
            &["-q3x"],
            &["-z5"],
        ],
    );
    let shown: Vec<String> = ran
        .iter()
        .map(|r| format!("{}{}{}", r.stdout, r.stderr, r.exit))
        .collect();
    assert_eq!(shown[0], "lines 12\nquiet\na|0");
    assert_eq!(shown[1], "lines 12\nquiet\n0");
    assert_eq!(shown[2], "lines 10\na|-q|--|0");
    assert_eq!(shown[3], "lines 10\n-q|0");
    assert_eq!(shown[4], "main: option -z is not supported yet\n2");
    assert_eq!(
        shown[5],
        "main: option '--zero-terminated' is not supported yet\n2"
    );
    assert_eq!(
        shown[6],
        "main: option '--qui' is ambiguous; possibilities: '--quiet' '--quilt'\nTry 'main --help' for more information.\n2"
    );
    assert_eq!(shown[7], "main: invalid number of lines: '3x'\n2");
    assert_eq!(shown[8], "main: option -z is not supported yet\n2");
}

/// A choice option that takes a value naming a member, read as GNU's
/// `argmatch` reads it (LN-2154); options that add a word of their own to a
/// list, in order (LN-2155); and an option with only `obsolete` (LN-2156),
/// on every engine.
#[test]
fn values_that_name_members_words_options_add_and_bare_obsolete() {
    let command = "choice scale {
    NONE__SCALE,
    SI__SCALE,
    IEC__SCALE,
    IEC_I__SCALE,
}

command main_command {
    usage_status USAGE__MAIN_STATUS;
    option to__scale {
        long \"--to\";
        short \"-t\";
        placeholder \"UNIT\";
        help \"scale to UNIT\";
        default NONE__SCALE;
        bare SI__SCALE;
        NONE__SCALE {
            value \"none\";
        }
        SI__SCALE {
            value \"si\";
            value \"thousands\";
            short \"-k\";
        }
        IEC__SCALE {
            value \"iec\";
        }
        IEC_I__SCALE {
            value \"iec-i\";
        }
    }
    option formats__words {
        short \"-f\";
        placeholder \"TYPE\";
        adds \"x2\" {
            short \"-x\";
        }
        adds \"c\" {
            short \"-c\";
            long \"--characters\";
            help \"characters\";
        }
    }
    option width__count_i range 0 .. 99__count_i {
        obsolete \"-NUM\";
        placeholder \"WIDTH\";
        default 0;
        help \"an older form of the width\";
    }
}
";
    let src = "procedure main__main_status(arguments__main_command) {
    start context_to on arguments__main_command.to__scale {
        NONE__SCALE {
            write_output(\"none\\n\");
            leave context_to;
        }
        SI__SCALE {
            write_output(\"si\\n\");
            leave context_to;
        }
        IEC__SCALE {
            write_output(\"iec\\n\");
            leave context_to;
        }
        IEC_I__SCALE {
            write_output(\"iec-i\\n\");
            leave context_to;
        }
    } end context_to;
    start loop_formats for format__word in arguments__main_command.formats__words.items__word[first .. first + (arguments__main_command.formats__words.count__count_i - 1__count_i)] {
        write_output(format__word.bytes__byte[first .. first + (format__word.size__count_i - 1__count_i)]);
        write_output(\"|\");
        restart loop_formats;
    } end loop_formats;
    write_output(\"width {arguments__main_command.width__count_i}\\n\");
    return SUCCESS__MAIN_STATUS;
} end main__main_status;
";
    let ran = agreeing(
        "members",
        command,
        src,
        &[
            &[],
            &["--to=iec"],
            &["--to=iec-", "-tn"],
            &["--to=th"],
            &["--to=i"],
            &["--to=x", "--bogus"],
            &["-k", "--to=none", "-k"],
            &["--to"],
            &["-x", "-f", "a", "--char"],
            &["-12", "-x"],
            &["--to="],
            &["--help"],
            &["--to=it's"],
        ],
    );
    let shown: Vec<String> = ran
        .iter()
        .map(|r| format!("{}{}{}", r.stdout, r.stderr, r.exit))
        .collect();
    let valid = "Valid arguments are:\n  - 'none'\n  - 'si', 'thousands'\n  - 'iec'\n  - 'iec-i'\nTry 'main --help' for more information.\n2";
    assert_eq!(shown[0], "none\nwidth 0\n0");
    assert_eq!(shown[1], "iec\nwidth 0\n0");
    assert_eq!(shown[2], "none\nwidth 0\n0");
    assert_eq!(shown[3], "si\nwidth 0\n0");
    assert_eq!(
        shown[4],
        format!("main: ambiguous argument 'i' for '--to'\n{valid}")
    );
    assert_eq!(
        shown[5],
        format!("main: invalid argument 'x' for '--to'\n{valid}")
    );
    assert_eq!(shown[6], "si\nwidth 0\n0");
    assert_eq!(shown[7], "si\nwidth 0\n0");
    assert_eq!(shown[8], "none\nx2|a|c|width 0\n0");
    assert_eq!(shown[9], "none\nx2|width 12\n0");
    assert_eq!(
        shown[10],
        format!("main: ambiguous argument '' for '--to'\n{valid}")
    );
    assert_eq!(
        shown[12],
        format!("main: invalid argument 'it\\'s' for '--to'\n{valid}")
    );
    let help = &shown[11];
    assert!(
        help.contains("  -t, --to[=UNIT]          scale to UNIT\n"),
        "{help}"
    );
    assert!(help.contains("  -k\n"), "{help}");
    assert!(
        help.contains("  -x                       same as -f x2\n"),
        "{help}"
    );
    assert!(
        help.contains("  -c, --characters         characters\n"),
        "{help}"
    );
    assert!(
        help.contains("  -WIDTH                   an older form of the width\n"),
        "{help}"
    );
}

/// Options that choose a member of another field, so the last one given
/// says which value counts, as GNU's `tail -n`/`-c` (LN-2157).
#[test]
fn options_that_choose_a_member_of_another_field() {
    let command = "choice measure {
    LINES__MEASURE,
    BYTES__MEASURE,
}

command main_command {
    usage_status USAGE__MAIN_STATUS;
    option measure__measure {
        default LINES__MEASURE;
    }
    option lines__count_i range 0 .. 99__count_i {
        short \"-n\";
        obsolete \"-NUM\";
        default 10__count_i;
        chooses LINES__MEASURE;
    }
    option bytes__count_i range 0 .. 99__count_i {
        short \"-c\";
        default 0;
        chooses BYTES__MEASURE;
    }
    option tag__flag {
        long \"--tag\";
        chooses BYTES__MEASURE;
    }
}
";
    let src = "procedure main__main_status(arguments__main_command) {
    start context_measure on arguments__main_command.measure__measure {
        LINES__MEASURE {
            write_output(\"lines {arguments__main_command.lines__count_i}\\n\");
            leave context_measure;
        }
        BYTES__MEASURE {
            write_output(\"bytes {arguments__main_command.bytes__count_i}\\n\");
            leave context_measure;
        }
    } end context_measure;
    return SUCCESS__MAIN_STATUS;
} end main__main_status;
";
    let ran = agreeing(
        "chooses",
        command,
        src,
        &[
            &[],
            &["-c", "3", "-n", "5"],
            &["-n", "5", "-c", "3"],
            &["-4", "-c2"],
            &["-c2", "-4"],
            &["--tag"],
        ],
    );
    let shown: Vec<String> = ran
        .iter()
        .map(|r| format!("{}{}{}", r.stdout, r.stderr, r.exit))
        .collect();
    assert_eq!(
        shown,
        vec![
            "lines 10\n0",
            "lines 5\n0",
            "bytes 3\n0",
            "bytes 2\n0",
            "lines 4\n0",
            "bytes 0\n0"
        ]
    );
}

/// An outcome option: one of its members' options must be given, once,
/// as GNU's `cut -b | -c | -f` (LN-2146).
#[test]
fn outcome_options_take_exactly_one_member() {
    let command = "outcome selection {
    BYTES__SELECTION gives bytes__word,
    FIELDS__SELECTION gives fields__word,
}

command main_command {
    usage_status USAGE__MAIN_STATUS;
    option selection__selection {
        conflict \"only one type of list may be specified\";
        missing \"you must specify a list of bytes or fields\";
        BYTES__SELECTION {
            short \"-b\";
            long \"--bytes\";
            placeholder \"LIST\";
            help \"select only these bytes\";
        }
        FIELDS__SELECTION {
            short \"-f\";
            long \"--fields\";
            placeholder \"LIST\";
        }
    }
}
";
    let src = "procedure main__main_status(arguments__main_command) {
    start context_selection on arguments__main_command.selection__selection {
        BYTES__SELECTION {
            write_output(\"bytes \");
            write_output(arguments__main_command.selection__selection.bytes__word.bytes__byte[first .. first + (arguments__main_command.selection__selection.bytes__word.size__count_i - 1__count_i)]);
            write_output(\"\\n\");
            leave context_selection;
        }
        FIELDS__SELECTION {
            write_output(\"fields \");
            write_output(arguments__main_command.selection__selection.fields__word.bytes__byte[first .. first + (arguments__main_command.selection__selection.fields__word.size__count_i - 1__count_i)]);
            write_output(\"\\n\");
            leave context_selection;
        }
    } end context_selection;
    return SUCCESS__MAIN_STATUS;
} end main__main_status;
";
    let ran = agreeing(
        "outcome",
        command,
        src,
        &[
            &["-b", "1-3"],
            &["--fields=2"],
            &[],
            &["-b1", "-f2"],
            &["-b1", "-b2"],
            &["-b", "12345678901234567"],
            &["--help"],
        ],
    );
    let shown: Vec<String> = ran
        .iter()
        .map(|r| format!("{}{}{}", r.stdout, r.stderr, r.exit))
        .collect();
    let try_line = "Try 'main --help' for more information.\n2";
    assert_eq!(shown[0], "bytes 1-3\n0");
    assert_eq!(shown[1], "fields 2\n0");
    assert_eq!(
        shown[2],
        format!("main: you must specify a list of bytes or fields\n{try_line}")
    );
    assert_eq!(
        shown[3],
        format!("main: only one type of list may be specified\n{try_line}")
    );
    assert_eq!(
        shown[4],
        format!("main: only one type of list may be specified\n{try_line}")
    );
    assert_eq!(
        shown[5],
        format!("main: argument longer than 16 bytes for --bytes\n{try_line}")
    );
    assert!(
        shown[6].contains("  -b, --bytes=LIST         select only these bytes\n"),
        "{}",
        shown[6]
    );
    assert!(shown[6].contains("  -f, --fields=LIST\n"), "{}", shown[6]);
}

/// The values LN-1854 lists: a character, a named text type, repeated
/// numbers, an option that must be given (`missing`), and values that may
/// be left off (`bare`), on every engine.
#[test]
fn characters_texts_numbers_required_and_bare_values() {
    let command = "type label is text[8__count_i];

record stops {
    items__count_i[3__count_i] range 1__count_i .. 99__count_i;
    count__count_i range 0 .. 3__count_i;
}

command main_command {
    usage_status USAGE__MAIN_STATUS;
    option tab__character {
        short \"-t\";
        long \"--tab\";
        default \",\";
        invalid \"the delimiter must be a single character\";
    }
    option mark__character_n {
        short \"-m\";
    }
    option name__label {
        short \"-l\";
        long \"--label\";
        missing \"you must give a label\";
    }
    option stops__stops {
        short \"-s\";
        obsolete \"-NUM\";
        invalid \"invalid stop\";
    }
    option width__count_i_n range 1__count_i .. 99__count_i {
        short \"-w\";
        long \"--width\";
        bare 32__count_i;
        placeholder \"N\";
    }
    option suffix__word {
        long \"--suffix\";
        bare \"-\";
        default \"x\";
    }
    positional first__label {
        placeholder \"FIRST\";
    }
}
";
    let src = "procedure main__main_status(arguments__main_command) {
    constant MARK__CHARACTER_N := arguments__main_command.mark__character_n;
    constant WIDTH__COUNT_I_N := arguments__main_command.width__count_i_n;
    write_output(\"tab {arguments__main_command.tab__character}\\n\");
    start context_mark on MARK__CHARACTER_N {
        null {
            leave context_mark;
        }
        not null {
            write_output(\"mark {MARK__CHARACTER_N}\\n\");
            leave context_mark;
        }
    } end context_mark;
    write_output(\"label {arguments__main_command.name__label}\\n\");
    start loop_stops for stop__count_i in arguments__main_command.stops__stops.items__count_i[first .. first + (arguments__main_command.stops__stops.count__count_i - 1__count_i)] {
        write_output(\"stop {stop__count_i}\\n\");
        restart loop_stops;
    } end loop_stops;
    start context_width on WIDTH__COUNT_I_N {
        null {
            leave context_width;
        }
        not null {
            write_output(\"width {WIDTH__COUNT_I_N}\\n\");
            leave context_width;
        }
    } end context_width;
    write_output(\"suffix \");
    write_output(arguments__main_command.suffix__word.bytes__byte[first .. first + (arguments__main_command.suffix__word.size__count_i - 1__count_i)]);
    write_output(\"\\nfirst {arguments__main_command.first__label}\\n\");
    return SUCCESS__MAIN_STATUS;
} end main__main_status;
";
    let cases: &[&[&str]] = &[
        &["-l", "abc", "one"],
        &["-t:", "-m", "x", "-labc", "-s", "4", "-s5", "-w", "two"],
        &["-l", "a", "-w8", "--width", "--suffix", "f"],
        &["-l", "a", "--width=9", "--suffix=yz", "f"],
        &["f"],
        &["-t", "ab", "-l", "a", "f"],
        &["-l", "abcdefghi", "f"],
        &["-s", "0", "-l", "a", "f"],
        &["-s1", "-s2", "-s3", "-s4"],
        &["-l", "a", "--width=100", "f"],
        &["-l", "a"],
        &["--help"],
        &["-l", "a", "-4", "-s5", "f"],
    ];
    let ran = agreeing("values", command, src, cases);
    let shown: Vec<String> = ran
        .iter()
        .map(|r| format!("{}{}{}", r.stdout, r.stderr, r.exit))
        .collect();
    let want = [
        "tab ,\nlabel abc\nsuffix x\nfirst one\n0",
        "tab :\nmark x\nlabel abc\nstop 4\nstop 5\nwidth 32\nsuffix x\nfirst two\n0",
        "tab ,\nlabel a\nwidth 32\nsuffix -\nfirst f\n0",
        "tab ,\nlabel a\nwidth 9\nsuffix yz\nfirst f\n0",
        "main: you must give a label\nTry 'main --help' for more information.\n2",
        "main: the delimiter must be a single character: 'ab'\n2",
        "main: argument longer than 8 characters for --label\nTry 'main --help' for more information.\n2",
        "main: invalid stop: '0'\n2",
        "main: -s given more than 3 times\nTry 'main --help' for more information.\n2",
        "main: invalid argument: '100'\n2",
        "main: missing operand\nTry 'main --help' for more information.\n2",
        "Usage: main [OPTION]... FIRST

Mandatory arguments to long options are mandatory for short options too.
  -t, --tab=TAB
  -m MARK
  -l, --label=NAME
  -s STOPS
  -w, --width[=N]
      --suffix[=SUFFIX]
      --help               display this help and exit
      --version            output version information and exit
0",
        "tab ,\nlabel a\nstop 4\nstop 5\nsuffix x\nfirst f\n0",
    ];
    for (k, w) in want.iter().enumerate() {
        assert_eq!(&shown[k], w, "case {:?}", cases[k]);
    }
}

/// Each problem in a declaration has its code.
#[test]
fn bad_declarations_are_refused() {
    let main = "procedure main__main_status(arguments__main_command) {\n    return SUCCESS__MAIN_STATUS;\n} end main__main_status;\n";
    let with = |body: &str| {
        format!("command main_command {{\n    usage_status USAGE__MAIN_STATUS;\n{body}}}\n")
    };
    // Clauses that don't read.
    assert_eq!(codes(&with("    frobnicate \"x\";\n"), main), vec!["L1240"]);
    assert_eq!(
        codes(
            &with("    option quiet__flag {\n        colour \"x\";\n    }\n"),
            main
        ),
        vec!["L1240"]
    );
    // A field the command line can't fill.
    assert_eq!(
        codes(
            &with("    option ratio__count_f {\n        short \"-r\";\n    }\n"),
            main
        ),
        vec!["L1241"]
    );
    // A whole number with no range: the record's own rule says so, once.
    assert_eq!(codes(&with("    option n__count_i {\n        short \"-n\";\n        default 1__count_i;\n    }\n"), main), vec!["L0720"]);
    assert_eq!(
        codes(
            &with("    positional quiet__flag {\n        placeholder \"Q\";\n    }\n"),
            main
        ),
        vec!["L1241"]
    );
    // Names.
    assert_eq!(
        codes(
            &with("    option quiet__flag {\n        short \"q\";\n    }\n"),
            main
        ),
        vec!["L1242"]
    );
    assert_eq!(
        codes(
            &with("    option quiet__flag {\n        long \"--Quiet\";\n    }\n"),
            main
        ),
        vec!["L1242"]
    );
    assert_eq!(
        codes(
            &with("    option quiet__flag {\n        long \"--help\";\n    }\n"),
            main
        ),
        vec!["L1242"]
    );
    assert_eq!(codes(&with("    option quiet__flag {\n        short \"-q\";\n    }\n    option all__flag {\n        short \"-q\";\n    }\n"), main), vec!["L1242"]);
    assert_eq!(
        codes(
            &with("    option quiet__flag {\n        help \"no name\";\n    }\n"),
            main
        ),
        vec!["L1242"]
    );
    // Defaults.
    assert_eq!(
        codes(
            &with("    option n__count_i range 0 .. 9__count_i {\n        short \"-n\";\n    }\n"),
            main
        ),
        vec!["L1243"]
    );
    assert_eq!(codes(&with("    option n__count_i range 0 .. 9__count_i {\n        short \"-n\";\n        default 10__count_i;\n    }\n"), main), vec!["L1243"]);
    assert_eq!(codes(&with("    option quiet__flag {\n        short \"-q\";\n        obsolete \"-NUM\";\n    }\n"), main), vec!["L1243"]);
    // Two lists of positional words.
    assert_eq!(codes(&with("    positional a__words {\n        placeholder \"A\";\n    }\n    positional b__words {\n        placeholder \"B\";\n    }\n"), main), vec!["L1244"]);
    // The usage status.
    let quiet = "    option quiet__flag {\n        short \"-q\";\n    }\n";
    assert_eq!(
        codes(&format!("command main_command {{\n{quiet}}}\n"), main),
        vec!["L1245"]
    );
    assert_eq!(
        codes(
            &format!("command main_command {{\n    usage_status NOT_A__MAIN_STATUS;\n{quiet}}}\n"),
            main
        ),
        vec!["L1245"]
    );
    // No fields.
    assert_eq!(codes(&with(""), main), vec!["L1240"]);
    // The `options` clause: a mode it doesn't know, two of them, and
    // `options none;` with an option.
    let word = "    positional w__word {\n        placeholder \"W\";\n    }\n";
    assert_eq!(
        codes(&with(&format!("    options sometimes;\n{word}")), main),
        vec!["L1247"]
    );
    assert_eq!(
        codes(
            &with(&format!("    options none;\n    options none;\n{word}")),
            main
        ),
        vec!["L1247"]
    );
    assert_eq!(
        codes(&with(&format!("    options none;\n{quiet}")), main),
        vec!["L1247"]
    );
    assert_eq!(
        codes(
            &with(&format!(
                "    options none;\n    unsupported {{\n        short \"-z\";\n    }}\n{word}"
            )),
            main
        ),
        vec!["L1247"]
    );
    // `unsupported`: no names, a clause it doesn't have, a name taken.
    assert_eq!(
        codes(&with(&format!("    unsupported {{\n    }}\n{word}")), main),
        vec!["L1248"]
    );
    assert_eq!(
        codes(
            &with(&format!(
                "    unsupported {{\n        short \"-z\";\n        help \"x\";\n    }}\n{word}"
            )),
            main
        ),
        vec!["L1248"]
    );
    assert_eq!(
        codes(
            &with(&format!(
                "    unsupported {{\n        short \"-q\";\n    }}\n{quiet}"
            )),
            main
        ),
        vec!["L1242"]
    );
    // `missing` where the field may be left out anyway, or isn't one value.
    assert_eq!(
        codes(
            &with("    option n__count_i range 0 .. 9__count_i {\n        short \"-n\";\n        default 1__count_i;\n        missing \"x\";\n    }\n"),
            main
        ),
        vec!["L1250"]
    );
    assert_eq!(
        codes(
            &with(
                "    option quiet__flag {\n        short \"-q\";\n        missing \"x\";\n    }\n"
            ),
            main
        ),
        vec!["L1250"]
    );
    assert_eq!(
        codes(
            &with("    positional w__word {\n        missing \"x\";\n    }\n"),
            main
        ),
        vec!["L1250"]
    );
    // `bare` on an option with no value, or a value that doesn't fit.
    assert_eq!(
        codes(
            &with("    option quiet__flag {\n        short \"-q\";\n        bare 1__count_i;\n    }\n"),
            main
        ),
        vec!["L1252"]
    );
    assert_eq!(
        codes(
            &with("    option n__count_i_n range 0 .. 9__count_i {\n        short \"-n\";\n        bare 10__count_i;\n    }\n"),
            main
        ),
        vec!["L1252"]
    );
    // A character's default is one character.
    assert_eq!(
        codes(
            &with("    option c__character {\n        short \"-c\";\n        default \"ab\";\n    }\n"),
            main
        ),
        vec!["L1243"]
    );
    assert_eq!(
        codes(
            &with("    option c__character {\n        short \"-c\";\n    }\n"),
            main
        ),
        vec!["L1243"]
    );
    // `hidden` on an option.
    assert_eq!(
        codes(
            &with("    option quiet__flag {\n        short \"-q\";\n        hidden;\n    }\n"),
            main
        ),
        vec!["L1249"]
    );
    // The main procedure.
    let nothing = "procedure main(arguments__main_command) {\n    return;\n} end main;\n";
    assert_eq!(codes(&with(quiet), nothing), vec!["L1246"]);
    // A clean one has none.
    assert!(codes(&with(quiet), main).is_empty());
    // A choice option with a value (LN-2154): names need a member's
    // `value`, values need names, and no two members share a word.
    let scale = "    option colour__colour_mode {\n        long \"--colour\";\n        default NEVER__COLOUR_MODE;\n        NEVER__COLOUR_MODE {\n            short \"-n\";\n        }\n    }\n";
    assert_eq!(codes(&with(scale), main), vec!["L1253"]);
    let unnamed = "    option colour__colour_mode {\n        default NEVER__COLOUR_MODE;\n        NEVER__COLOUR_MODE {\n            value \"never\";\n        }\n    }\n";
    assert_eq!(codes(&with(unnamed), main), vec!["L1253"]);
    let twice = "    option colour__colour_mode {\n        long \"--colour\";\n        default NEVER__COLOUR_MODE;\n        NEVER__COLOUR_MODE {\n            value \"no\";\n        }\n        AUTO__COLOUR_MODE {\n            value \"no\";\n        }\n    }\n";
    assert_eq!(codes(&with(twice), main), vec!["L1253"]);
    // A text the lexer refuses in a command is reported (LN-2151).
    let nul = "    option all__words {\n        short \"-e\";\n        adds \"a\\0b\" {\n            short \"-x\";\n        }\n    }\n";
    assert_eq!(codes(&with(nul), main), vec!["L0103"]);
    // `chooses` (LN-2157): a member of one choice option, not on a choice.
    let nowhere = "    option quiet__flag {\n        short \"-q\";\n        chooses ALWAYS__COLOUR_MODE;\n    }\n";
    assert_eq!(codes(&with(nowhere), main), vec!["L1255"]);
    let on_choice = "    option colour__colour_mode {\n        default NEVER__COLOUR_MODE;\n        chooses AUTO__COLOUR_MODE;\n        AUTO__COLOUR_MODE {\n            short \"-a\";\n        }\n    }\n";
    assert_eq!(codes(&with(on_choice), main), vec!["L1255"]);
    let twice = "    option quiet__flag {\n        short \"-q\";\n        chooses ALWAYS__COLOUR_MODE;\n        chooses AUTO__COLOUR_MODE;\n    }\n    option colour__colour_mode {\n        default NEVER__COLOUR_MODE;\n        AUTO__COLOUR_MODE {\n            short \"-a\";\n        }\n    }\n";
    assert_eq!(codes(&with(twice), main), vec!["L1255"]);
    // `adds` (LN-2155): only on a list of words, with a word it holds.
    let on_flag = "    option quiet__flag {\n        short \"-q\";\n        adds \"x\" {\n            short \"-x\";\n        }\n    }\n";
    assert_eq!(codes(&with(on_flag), main), vec!["L1254"]);
    let too_long = "    option all__words {\n        short \"-e\";\n        adds \"abcdefghijklmnopq\" {\n            short \"-x\";\n        }\n    }\n";
    assert_eq!(codes(&with(too_long), main), vec!["L1254"]);
    // An outcome option needs `missing`; `conflict` is only for one.
    let outcome_types = "outcome pick {\n    ONE__PICK gives one__word,\n}\n";
    let no_missing = format!("{outcome_types}command main_command {{\n    usage_status USAGE__MAIN_STATUS;\n    option pick__pick {{\n        ONE__PICK {{\n            short \"-o\";\n        }}\n    }}\n}}\n");
    assert_eq!(codes(&no_missing, main), vec!["L1256"]);
    let stray = "    option quiet__flag {\n        short \"-q\";\n        conflict \"x\";\n    }\n";
    assert_eq!(codes(&with(stray), main), vec!["L1256"]);
    // A command with an error of its own: the program's call of
    // `write_usage_error` adds no second error (LN-2150).
    let calling = "procedure main__main_status(arguments__main_command) {\n    write_usage_error(\"x\");\n    return SUCCESS__MAIN_STATUS;\n} end main__main_status;\n";
    assert_eq!(
        codes(
            &with("    option quiet__flag {\n        short \"q\";\n    }\n"),
            calling
        ),
        vec!["L1242"]
    );
    // A control character in a default or a bare value is written back as
    // its escape (LN-2151).
    let escaped = "    option colour__word {\n        long \"--colour\";\n        default \"\\e[1m\";\n        bare \"\\a\\r\\f\\v\\b\";\n    }\n";
    assert_eq!(codes(&with(escaped), main), Vec::<&str>::new());
    // The written parser's names don't clash with the program's own
    // (LN-2149): `split` has a constant `LETTERS__TEXT`.
    let clashing = "constant LETTERS__TEXT := \"abc\";\nconstant WORD__BYTE := to_byte(\"a\");\nconstant PROGRAM__TEXT := \"x\";\nconstant MESSAGE__TEXT := \"m\";\nconstant AT__COUNT_I := 0__count_i;\n";
    let words = "    option quiet__flag {\n        short \"-q\";\n    }\n    option name__word_n {\n        short \"-n\";\n    }\n    positional rest__words {\n        placeholder \"FILE\";\n    }\n";
    assert_eq!(
        codes(&with(words), &format!("{clashing}{main}")),
        Vec::<&str>::new()
    );
}

/// A command's diagnostic names its recipe, and each new code has an
/// explanation.
#[test]
fn command_diagnostics_name_the_recipe_and_are_explained() {
    let main = "procedure main__main_status(arguments__main_command) {\n    return SUCCESS__MAIN_STATUS;\n} end main__main_status;\n";
    let (_, diags) = crate::front_end_with(
        main,
        &recipes("command main_command {\n    frobnicate \"x\";\n}\n"),
    );
    let d = diags.iter().find(|d| d.code == "L1240").expect("L1240");
    assert_eq!(d.file.as_deref(), Some("main.recipe"));
    let lines = TYPES.lines().count() as u32;
    assert_eq!(d.span.line, lines + 3);
    for code in [
        "L1240", "L1241", "L1242", "L1243", "L1244", "L1245", "L1246", "L1247", "L1248", "L1249",
        "L1250", "L1252", "L1253", "L1254", "L1255", "L1256", "L1259",
    ] {
        assert!(crate::diag::explain(code).is_some(), "{code}");
    }
}

/// The help text's layout, and the blanking that keeps a recipe's lines.
#[test]
fn blanked_recipes_keep_their_lines() {
    let text = "record a {\n    x__flag;\n}\ncommand c {\n    summary \"s\";\n}\nchoice b {\n    X__B,\n}\n";
    let blanked = super::blank(text);
    assert_eq!(blanked.lines().count(), text.lines().count());
    assert!(!blanked.contains("command"));
    assert!(blanked.contains("choice b {"));
    // A record named `command` is a record, and a field may be named so.
    let record = "record command {\n    command__flag;\n}\n";
    assert_eq!(super::blank(record), record);
    assert_eq!(super::generate::grouped(1_000), "1_000");
    assert_eq!(super::generate::grouped(-999), "-999");
    assert_eq!(super::generate::literal("a{b}\"\\"), "\"a{{b}}\\\"\\\\\"");
}
