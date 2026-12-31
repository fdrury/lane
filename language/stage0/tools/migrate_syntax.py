#!/usr/bin/env python3
"""Migrate Lane source to a new surface syntax, by script.

Three migrations, each named on the command line:

  routine-ends        every function and procedure ends `} end name;`, as a
                      context ends `} end context_x;` (LN-1653, R39).
  dimension-brackets  one bracket per dimension, names kept:
                      `grid[y: first + i, x: first + j]` becomes
                      `grid[y: first + i][x: first + j]`, a declaration
                      `[y: 3, x: 3]` becomes `[y: 3][x: 3]`, a parameter
                      `[y:, x:]` becomes `[y:][x:]`, a mapping
                      `[x is row, y is column]` becomes
                      `[x is row][y is column]`, and a whole dimension at
                      the end of an index or view is left out:
                      `grid[y: first + i, x: all]` becomes
                      `grid[y: first + i]` (LN-1656, R56, R84).
  whole-dimensions    `all` is no longer written in a named index: every
                      `[name: all]` bracket is left out, wherever it
                      stands, since a dimension an index doesn't name is
                      whole: `grid[y: all][x: first + j]` becomes
                      `grid[x: first + j]` (LN-2600, R84). Brackets that
                      are all `all` (the array itself, an error) are left
                      as written, and so is a bracket on a line that names
                      L0823, or with L0823 in the next three lines: those
                      are the examples of the error itself.

It reads Lane files (`.lane`, `.liner`, `.recipe`, `.bakery`), Markdown
(`.md`), JavaScript (`.js`, the editors' tests; dimension brackets only,
since JavaScript has `function`s of its own) and Rust (`.rs`). In Rust,
only the contents of string literals (and, for dimension brackets,
comments) are migrated: each literal is decoded (escapes, `\\` line
continuations, raw strings), and a literal that is a `format!`-style
macro's format string is read with `{{`, `}}` and `{placeholder}`, so
the Lane program inside it is what is migrated. Running it twice changes
nothing: a routine already followed by `end` is left alone, and a bracket
with no comma is already in the new form. (The repository's few examples
of the old forms, which show what L0220 and L0221 report, would be
rewritten by a second run over it; run it on your own files.)

Usage, from anywhere:
  python3 language/stage0/tools/migrate_syntax.py routine-ends [--check] FILE...
  python3 language/stage0/tools/migrate_syntax.py dimension-brackets [--check] FILE...
  python3 language/stage0/tools/migrate_syntax.py whole-dimensions [--check] FILE...
With no files it migrates every tracked file of those kinds in the
repository (`git ls-files`) but the dated records (the findings register,
the decision sheet, the reviews and the proposals), which keep the code
as it was written then. `--check` changes nothing and lists the
files it would change. Routines it finds no end for (a program split
over several Rust literals, a body the script can't match) are listed on
standard error, for a hand rewrite.
"""

import os
import re
import subprocess
import sys

LANE_EXTS = (".lane", ".liner", ".recipe", ".bakery")
TEXT_EXTS = (".md", ".js")
ALL_EXTS = LANE_EXTS + TEXT_EXTS + (".rs",)

WORD = re.compile(r"[A-Za-z_][A-Za-z0-9_]*")
FORMAT_MACROS = {
    "format", "print", "println", "eprint", "eprintln", "write", "writeln",
    "panic", "format_args", "unreachable", "todo", "unimplemented",
}


# ------------------------------------------------------------------ text views

class View:
    """Logical characters of a piece of source, each with the raw offsets
    it came from: `chars[i]` came from `raw[starts[i]:ends[i]]`. A
    placeholder of a format string becomes `PLACEHOLDER`s."""

    def __init__(self):
        self.chars = []
        self.starts = []
        self.ends = []

    def add(self, ch, start, end):
        self.chars.append(ch)
        self.starts.append(start)
        self.ends.append(end)

    def text(self):
        return "".join(self.chars)


def plain_view(raw, base=0):
    v = View()
    for i, ch in enumerate(raw):
        v.add(ch, base + i, base + i + 1)
    return v


def decode_rust(raw, base, is_raw):
    """The characters of a Rust string literal's body `raw` (starting at
    file offset `base`)."""
    v = View()
    if is_raw:
        for i, ch in enumerate(raw):
            v.add(ch, base + i, base + i + 1)
        return v
    i = 0
    n = len(raw)
    simple = {"n": "\n", "t": "\t", "r": "\r", "0": "\0", "\\": "\\", '"': '"', "'": "'"}
    while i < n:
        ch = raw[i]
        if ch != "\\":
            v.add(ch, base + i, base + i + 1)
            i += 1
            continue
        nxt = raw[i + 1] if i + 1 < n else ""
        if nxt in simple:
            v.add(simple[nxt], base + i, base + i + 2)
            i += 2
        elif nxt == "\n" or (nxt == "\r" and raw[i + 2:i + 3] == "\n"):
            # A line continuation: the newline and the next line's leading
            # whitespace are not in the string.
            j = i + 1
            while j < n and raw[j] in " \t\r\n":
                j += 1
            i = j
        elif nxt == "x":
            v.add(chr(int(raw[i + 2:i + 4], 16)), base + i, base + i + 4)
            i += 4
        elif nxt == "u":
            close = raw.index("}", i)
            v.add(chr(int(raw[i + 3:close], 16)), base + i, base + close + 1)
            i = close + 1
        else:
            v.add(nxt, base + i, base + i + 2)
            i += 2
    return v


# What a format string's placeholder reads as: no letter, so `{src}procedure`
# still starts a word, but allowed in a routine's name (`round_trip{d}`).
PLACEHOLDER = "\x01"


def format_view(v):
    """A format string's view: `{{` is `{`, `}}` is `}`, and a placeholder
    `{name}` reads as `PLACEHOLDER`s, which may stand in a name."""
    out = View()
    i = 0
    c = v.chars
    n = len(c)
    while i < n:
        if c[i] == "{" and i + 1 < n and c[i + 1] == "{":
            out.add("{", v.starts[i], v.ends[i + 1])
            i += 2
        elif c[i] == "}" and i + 1 < n and c[i + 1] == "}":
            out.add("}", v.starts[i], v.ends[i + 1])
            i += 2
        elif c[i] == "{":
            j = i
            while j < n and c[j] != "}":
                j += 1
            for k in range(i, min(j + 1, n)):
                out.add(PLACEHOLDER, v.starts[k], v.ends[k])
            i = j + 1
        else:
            out.add(c[i], v.starts[i], v.ends[i])
            i += 1
    return out


# ------------------------------------------------------------------ Rust

def rust_pieces(src):
    """The string literals and comments of a Rust file:
    ("string", body_start, body_end, is_raw, literal_start) and
    ("comment", start, end)."""
    out = []
    i = 0
    n = len(src)
    while i < n:
        ch = src[i]
        if src.startswith("//", i):
            j = src.find("\n", i)
            j = n if j < 0 else j
            out.append(("comment", i, j))
            i = j
            continue
        if src.startswith("/*", i):
            depth = 0
            j = i
            while j < n:
                if src.startswith("/*", j):
                    depth += 1
                    j += 2
                elif src.startswith("*/", j):
                    depth -= 1
                    j += 2
                    if depth == 0:
                        break
                else:
                    j += 1
            out.append(("comment", i, j))
            i = j
            continue
        # Raw strings: r"...", r#"..."#, br"...".
        m = re.compile(r'b?r(#*)"').match(src, i)
        if m and (i == 0 or not (src[i - 1].isalnum() or src[i - 1] == "_")):
            hashes = m.group(1)
            body = m.end()
            close = src.index('"' + hashes, body)
            out.append(("string", body, close, True, i))
            i = close + 1 + len(hashes)
            continue
        if ch == '"' or (ch == "b" and src.startswith('b"', i)
                         and (i == 0 or not (src[i - 1].isalnum() or src[i - 1] == "_"))):
            start = i
            body = i + 1 if ch == '"' else i + 2
            j = body
            while j < n and src[j] != '"':
                j += 2 if src[j] == "\\" else 1
            out.append(("string", body, j, False, start))
            i = j + 1
            continue
        if ch == "'":
            # A char literal ('x', '\n', '\u{..}', '"'), or a lifetime.
            m = re.compile(r"'(\\u\{[0-9a-fA-F]+\}|\\x[0-9a-fA-F]{2}|\\.|[^\\'])'").match(src, i)
            if m:
                i = m.end()
                continue
            i += 1
            continue
        i += 1
    return out


def is_format_string(src, literal_start):
    """Whether the literal at `literal_start` is the format string of a
    `format!`-style macro: its first string argument."""
    j = literal_start - 1
    while j >= 0 and src[j] in " \t\r\n":
        j -= 1
    if j < 0:
        return False
    if src[j] == ",":
        # `write!(out, "...")`: the macro's second argument.
        depth = 0
        k = j - 1
        while k >= 0:
            if src[k] in ")]}":
                depth += 1
            elif src[k] in "([{":
                if depth == 0:
                    break
                depth -= 1
            elif src[k] in ";" and depth == 0:
                return False
            k -= 1
        if k < 0 or src[k] != "(":
            return False
        m = re.search(r"([A-Za-z_]+)!\s*$", src[:k])
        return bool(m) and m.group(1) in ("write", "writeln")
    if src[j] != "(":
        return False
    m = re.search(r"([A-Za-z_]+)!\s*$", src[:j])
    return bool(m) and m.group(1) in FORMAT_MACROS


# ------------------------------------------------------------------ routine ends

def skip_lane_string(c, i):
    """`c[i]` is `"`: the index after the text literal's closing `"`."""
    n = len(c)
    i += 1
    while i < n and c[i] != '"':
        if c[i] == "\\":
            i += 2
        elif c[i] == "\n":
            return i  # not a string after all (prose)
        else:
            i += 1
    return i + 1


def skip_lane_char(c, i):
    m = re.compile(r"'(\\.|[^\\'\n])'").match("".join(c[i:i + 4]))
    return i + m.end() if m else i + 1


def line_start(c, i):
    while i > 0 and c[i - 1] != "\n":
        i -= 1
    return i


def routine_ends(v):
    """Where ` end name;` goes in the view `v`: a list of (raw offset,
    name as raw text, or None and the routine's position when no end was
    found)."""
    c = v.chars
    text = v.text()
    n = len(c)
    found = []
    for m in re.finditer(r"(?<![A-Za-z0-9_])(function|procedure)[ \t]+([A-Za-z_\x01][A-Za-z0-9_\x01]*)[ \t]*\(", text):
        before = text[line_start(c, m.start()):m.start()]
        if "//" in before and before.split("//")[0].count('"') % 2 == 0:
            continue  # in a comment
        name_at, name_end = m.start(2), m.end(2)
        # The parameters.
        i = m.end() - 1
        depth = 0
        ok = True
        while i < n:
            ch = c[i]
            if ch == "(":
                depth += 1
            elif ch == ")":
                depth -= 1
                if depth == 0:
                    break
            elif ch == '"':
                i = skip_lane_string(c, i) - 1
            elif ch in "`;{}":
                ok = False
                break
            i += 1
        if not ok or i >= n:
            continue
        i += 1
        # The rest of the signature, to the body's `{`.
        open_at = None
        while i < n:
            ch = c[i]
            if text.startswith("//", i):
                while i < n and c[i] != "\n":
                    i += 1
                continue
            if ch == "{":
                open_at = i
                break
            if ch == ";":
                ls = line_start(c, i)
                if text[ls:i].lstrip().startswith("--"):
                    i += 1
                    continue
                break  # a signature alone (a `.liner`)
            if ch in "`}" or text.startswith("\n\n", i):
                break
            if ch == '"':
                i = skip_lane_string(c, i)
                continue
            if re.match(r"(?<![A-Za-z0-9_])(function|procedure)\b", text[i:i + 10]) and i > m.end():
                break
            i += 1
        if open_at is None:
            continue
        # The body, to its matching `}`.
        depth = 0
        i = open_at
        close_at = None
        while i < n:
            ch = c[i]
            if text.startswith("//", i):
                while i < n and c[i] != "\n":
                    i += 1
                continue
            if ch == '"':
                i = skip_lane_string(c, i)
                continue
            if ch == "'":
                i = skip_lane_char(c, i)
                continue
            if ch == "`":
                break
            if ch == "{":
                depth += 1
            elif ch == "}":
                depth -= 1
                if depth == 0:
                    close_at = i
                    break
            i += 1
        name_raw = (v.starts[name_at], v.ends[name_end - 1])
        if close_at is None:
            found.append((None, name_raw, m.start()))
            continue
        after = text[close_at + 1:close_at + 40]
        if re.match(r"[ \t]*end\b", after):
            continue
        found.append((v.ends[close_at], name_raw, m.start()))
    return found


# ------------------------------------------------------------------ dimension brackets

DIM_START = re.compile(r"\[[ \t]*([A-Za-z][A-Za-z0-9]*(?:_[A-Za-z0-9]+)*)[ \t]*(:(?![:=])|[ \t]+is[ \t]+[A-Za-z])")
PART = re.compile(r"^\s*[A-Za-z][A-Za-z0-9]*(?:_[A-Za-z0-9]+)*\s*(:(?![:=])|\s+is\s+[A-Za-z][A-Za-z0-9_]*\s*$)", re.S)
CLOSERS = {"(": ")", "[": "]", "{": "}"}
# Brackets that start like a named one but have a part that isn't named:
# listed for a look by hand.
UNSURE = []


def bracket_end(t, i):
    """`t[i]` is `[`: the index of its matching `]`, or -1."""
    stack = []
    n = len(t)
    while i < n:
        ch = t[i]
        if ch in "([{":
            stack.append(CLOSERS[ch])
        elif ch in ")]}":
            if not stack or stack[-1] != ch:
                return -1
            stack.pop()
            if not stack:
                return i
        elif ch == "\n" and t.startswith("\n\n", i):
            return -1
        i += 1
    return -1


def split_top(t):
    """`t` split at its top-level commas: (part, separator) pairs, the
    separator being the comma and the whitespace after it."""
    parts = []
    depth = 0
    last = 0
    i = 0
    n = len(t)
    while i < n:
        ch = t[i]
        if ch in "([{":
            depth += 1
        elif ch in ")]}":
            depth -= 1
        elif ch == "," and depth == 0:
            j = i + 1
            while j < n and t[j] in " \t\r\n":
                j += 1
            parts.append((t[last:i], t[i:j]))
            last = j
            i = j
            continue
        i += 1
    parts.append((t[last:], ""))
    return parts


def dimension_brackets(t):
    """`t` with every named bracket of more than one dimension written one
    bracket per dimension."""
    out = []
    i = 0
    n = len(t)
    while i < n:
        m = DIM_START.match(t, i) if t[i] == "[" else None
        if not m:
            out.append(t[i])
            i += 1
            continue
        end = bracket_end(t, i)
        if end < 0:
            out.append(t[i])
            i += 1
            continue
        inner = dimension_brackets(t[i + 1:end])
        parts = split_top(inner)
        if len(parts) < 2 or not all(PART.match(p) for p, _ in parts):
            if len(parts) >= 2 and PART.match(parts[0][0]):
                UNSURE.append(t[i:end + 1])
            out.append("[" + inner + "]")
            i = end + 1
            continue
        # A whole dimension at the end is left out (LN-254), unless every
        # dimension is whole (an error, left as written).
        values = [p.split(":", 1)[1].strip() if ":" in p and " is " not in p else None for p, _ in parts]
        keep = len(parts)
        if not all(val == "all" for val in values):
            while keep > 1 and values[keep - 1] == "all":
                keep -= 1
        pieces = []
        for k in range(keep):
            part, sep = parts[k]
            pieces.append("[" + part.strip() + "]")
            if k + 1 < keep and "\n" in sep:
                # A line break between parts stays one.
                pieces.append(sep[1:])
        out.append("".join(pieces))
        i = end + 1
    return "".join(out)


WHOLE = re.compile(r"^\s*[A-Za-z][A-Za-z0-9]*(?:_[A-Za-z0-9]+)*\s*:\s*all\s*$")
NAMES_L0823 = re.compile(r"L0823")


def shows_the_error(src, at):
    """Whether the bracket at `src[at]` is an example of L0823 itself: its
    line, or one of the three after it, names the code."""
    start = src.rfind("\n", 0, at) + 1
    end = start
    for _ in range(4):
        nl = src.find("\n", end)
        if nl < 0:
            end = len(src)
            break
        end = nl + 1
    return bool(NAMES_L0823.search(src[start:end]))


def whole_dimensions(t, base, src):
    """`t` (at `base` in `src`) with every `[name: all]` bracket of a named
    index left out, unless every bracket of the index is one, or it shows
    the error (`shows_the_error`)."""
    out = []
    i = 0
    n = len(t)
    while i < n:
        attached = i > 0 and (t[i - 1].isalnum() or t[i - 1] in "_])")
        m = DIM_START.match(t, i) if t[i] == "[" and attached else None
        if not m:
            out.append(t[i])
            i += 1
            continue
        # The run of named brackets, with the space between them.
        run = []  # (start, end) of each bracket, `end` past its `]`
        j = i
        while j < n and t[j] == "[" and DIM_START.match(t, j):
            end = bracket_end(t, j)
            if end < 0:
                break
            run.append((j, end + 1))
            k = end + 1
            while k < n and t[k] in " \t\r\n":
                k += 1
            if k < n and t[k] == "[" and DIM_START.match(t, k):
                j = k
            else:
                break
        if not run:
            out.append(t[i])
            i += 1
            continue
        whole = [bool(WHOLE.match(t[a + 1:b - 1])) for a, b in run]
        last = run[-1][1]
        if all(whole) or not any(whole) or shows_the_error(src, base + i):
            out.append(t[i:last])
            i = last
            continue
        kept = [k for k in range(len(run)) if not whole[k]]
        pieces = []
        for idx, k in enumerate(kept):
            a, b = run[k]
            if idx > 0:
                # The space before this bracket, as written (a line break
                # between brackets stays one).
                pieces.append(t[run[k - 1][1]:a])
            pieces.append(t[a:b])
        out.append("".join(pieces))
        i = last
    return "".join(out)


def whole_dimensions_file(path, src):
    if not path.endswith(".rs"):
        return whole_dimensions(src, 0, src)
    out = []
    last = 0
    for piece in rust_pieces(src):
        start, end = (piece[1], piece[2])
        out.append(src[last:start])
        out.append(whole_dimensions(src[start:end], start, src))
        last = end
    out.append(src[last:])
    return "".join(out)


# ------------------------------------------------------------------ files

def apply_insertions(src, inserts):
    for at, text in sorted(inserts, key=lambda x: -x[0]):
        src = src[:at] + text + src[at:]
    return src


def routine_ends_file(path, src, missing):
    inserts = []
    if path.endswith(".rs"):
        for piece in rust_pieces(src):
            if piece[0] != "string":
                continue
            _, body, close, is_raw, lit = piece
            raw = src[body:close]
            if "function" not in raw and "procedure" not in raw:
                continue
            v = decode_rust(raw, body, is_raw)
            if is_format_string(src, lit):
                v = format_view(v)
            for at, (ns, ne), pos in routine_ends(v):
                if at is None:
                    missing.append((path, src.count("\n", 0, v.starts[pos]) + 1, src[ns:ne]))
                else:
                    inserts.append((at, " end " + src[ns:ne] + ";"))
    else:
        for at, (ns, ne), pos in routine_ends(plain_view(src)):
            if at is None:
                missing.append((path, src.count("\n", 0, pos) + 1, src[ns:ne]))
            else:
                inserts.append((at, " end " + src[ns:ne] + ";"))
    return apply_insertions(src, inserts)


def dimension_brackets_file(path, src):
    if not path.endswith(".rs"):
        return dimension_brackets(src)
    out = []
    last = 0
    for piece in rust_pieces(src):
        start, end = (piece[1], piece[2])
        out.append(src[last:start])
        out.append(dimension_brackets(src[start:end]))
        last = end
    out.append(src[last:])
    return "".join(out)


# Dated records, which keep the code as it was written then: the
# findings register, the decision sheet, the reviews and the proposals.
RECORDS = re.compile(r"^language/docs/(findings\.md|decision-sheet\.md|keyword-review\.md|review-|proposals/)")


def tracked_files(root):
    files = subprocess.run(["git", "ls-files"], cwd=root, capture_output=True, text=True,
                           check=True).stdout.split("\n")
    return [os.path.join(root, f) for f in files if f.endswith(ALL_EXTS) and not RECORDS.match(f)]


def main(argv):
    if len(argv) < 2 or argv[1] not in ("routine-ends", "dimension-brackets", "whole-dimensions"):
        sys.stderr.write(__doc__)
        return 2
    what = argv[1]
    args = argv[2:]
    check = "--check" in args
    args = [a for a in args if a != "--check"]
    if not args:
        here = os.path.dirname(os.path.abspath(__file__))
        args = tracked_files(os.path.normpath(os.path.join(here, "..", "..", "..")))
    missing = []
    changed = 0
    for path in args:
        with open(path, encoding="utf-8", newline="") as f:
            src = f.read()
        if what == "routine-ends":
            if path.endswith(".js"):
                # JavaScript's own `function`s: its Lane snippets are few,
                # and rewritten by hand.
                continue
            new = routine_ends_file(path, src, missing)
        elif what == "whole-dimensions":
            new = whole_dimensions_file(path, src)
        else:
            new = dimension_brackets_file(path, src)
        if new != src:
            changed += 1
            print(("would change " if check else "migrated ") + path)
            if not check:
                with open(path, "w", encoding="utf-8", newline="") as f:
                    f.write(new)
    for text in UNSURE:
        sys.stderr.write(f"left as written (a part isn't named): {text}\n")
    for path, line, name in missing:
        sys.stderr.write(f"{path}:{line}: no end found for `{name}`; rewrite it by hand\n")
    print(f"{changed} file(s) {'to change' if check else 'changed'}")
    return 0


if __name__ == "__main__":
    sys.exit(main(sys.argv))
