//! Reading a pattern into a tree, by POSIX's rules for basic (BRE) or
//! extended (ERE) syntax, in the C locale over 7-bit ASCII. A form POSIX
//! leaves undefined (`a**`, `\w`, a `*` with nothing before it in extended
//! syntax, an empty alternative) is refused, with a message, rather than
//! given one implementation's meaning. The parser keeps a frame per open
//! group instead of recursing.

use super::{ErrorKind, Flavour, PatternError, Reason, GROUPS, REPEAT_MAX};

#[derive(Debug, Clone, PartialEq, Eq)]
pub(super) enum Node {
    Empty,
    Char(u8),
    Any,
    /// A bracket expression: bit `c` of the 128 for a 7-bit character, and
    /// whether a byte from 128 up matches (a negated one, as `[^a]`).
    Set(u128, bool),
    Start,
    End,
    /// Group `n` (1 to 9) around its contents.
    Group(u8, Box<Node>),
    Concat(Vec<Node>),
    Alt(Vec<Node>),
    /// At least `min` times, at most `max` (`None`: any number).
    Repeat(Box<Node>, u32, Option<u32>),
    /// What group `n` matched.
    Back(u8),
}

pub(super) struct Tree {
    pub node: Node,
    pub groups: usize,
    /// Where the first back-reference is, if any.
    pub backref_at: Option<usize>,
}

fn syntax(at: usize, reason: Reason, message: impl Into<String>) -> PatternError {
    PatternError {
        at,
        kind: ErrorKind::Syntax(reason, message.into()),
    }
}

/// What the last item of the current branch is, for what may follow it.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum Last {
    /// Nothing yet in this branch.
    Nothing,
    /// A leading `^` of basic syntax, after which `*` is a character.
    StartAnchor,
    /// An anchor of extended syntax, which can't be repeated.
    Anchor,
    /// Something that may be repeated.
    Atom,
    /// A repetition, which can't be repeated again.
    Repeated,
}

struct Frame {
    branches: Vec<Node>,
    items: Vec<Node>,
    /// The group this frame is (0 at the top).
    group: u8,
    /// Where it opened.
    open_at: usize,
    /// Where the current branch started (for an empty alternative).
    branch_at: usize,
    last: Last,
}

impl Frame {
    fn new(group: u8, open_at: usize, branch_at: usize) -> Frame {
        Frame {
            branches: Vec::new(),
            items: Vec::new(),
            group,
            open_at,
            branch_at,
            last: Last::Nothing,
        }
    }

    fn branch(&mut self) -> Node {
        let mut items = std::mem::take(&mut self.items);
        match items.len() {
            0 => Node::Empty,
            1 => items.pop().unwrap_or(Node::Empty),
            _ => Node::Concat(items),
        }
    }

    fn finish(mut self) -> Node {
        let last = self.branch();
        if self.branches.is_empty() {
            last
        } else {
            self.branches.push(last);
            Node::Alt(self.branches)
        }
    }
}

pub(super) fn parse(p: &[u8], flavour: Flavour) -> Result<Tree, PatternError> {
    let basic = flavour == Flavour::Basic;
    let mut stack: Vec<Frame> = vec![Frame::new(0, 0, 0)];
    let mut groups = 0usize;
    let mut closed = [false; GROUPS + 1];
    let mut backref_at = None;
    let mut i = 0usize;
    while i < p.len() {
        let c = p[i];
        let at = i;
        let top = stack.len() - 1;
        let last = stack[top].last;
        // A repetition: `*` (both), `+`, `?`, `{` (extended), `\{` (basic).
        let repeat: Option<(u32, Option<u32>, usize)> = if c == b'*' {
            if basic && matches!(last, Last::Nothing | Last::StartAnchor) {
                None // a character
            } else {
                Some((0, None, i + 1))
            }
        } else if !basic && (c == b'+' || c == b'?') {
            Some(if c == b'+' {
                (1, None, i + 1)
            } else {
                (0, Some(1), i + 1)
            })
        } else if (!basic && c == b'{') || (basic && c == b'\\' && p.get(i + 1) == Some(&b'{')) {
            let open = if basic { i + 2 } else { i + 1 };
            let (min, max, next) = interval(p, open, basic, at)?;
            Some((min, max, next))
        } else {
            None
        };
        if let Some((min, max, next)) = repeat {
            let shown = if basic && c == b'\\' {
                "\\{".to_string()
            } else {
                (c as char).to_string()
            };
            match last {
                Last::Atom => {}
                Last::Repeated => {
                    return Err(syntax(
                        at, Reason::BadRepetition,
                        format!(
                            "`{shown}` follows another repetition, which POSIX leaves undefined: put the repeated part in a group first"
                        ),
                    ))
                }
                Last::Anchor | Last::StartAnchor => {
                    return Err(syntax(
                        at, Reason::BadRepetition,
                        format!("`{shown}` follows an anchor, which can't be repeated"),
                    ))
                }
                Last::Nothing => {
                    return Err(syntax(
                        at, Reason::BadRepetition,
                        format!(
                            "`{shown}` has nothing before it to repeat{}",
                            if basic {
                                ""
                            } else {
                                ": write `\\` before it for the character"
                            }
                        ),
                    ))
                }
            }
            let f = &mut stack[top];
            let item = f.items.pop().unwrap_or(Node::Empty);
            f.items.push(Node::Repeat(Box::new(item), min, max));
            f.last = Last::Repeated;
            i = next;
            continue;
        }
        match c {
            b'[' => {
                let (set, next) = bracket(p, i)?;
                let negated = p.get(i + 1) == Some(&b'^');
                push_atom(&mut stack[top], Node::Set(set, negated));
                i = next;
            }
            b'.' => {
                push_atom(&mut stack[top], Node::Any);
                i += 1;
            }
            b'^' if !basic || last == Last::Nothing && stack[top].items.is_empty() => {
                let f = &mut stack[top];
                f.items.push(Node::Start);
                f.last = if basic {
                    Last::StartAnchor
                } else {
                    Last::Anchor
                };
                i += 1;
            }
            b'$' if !basic || i + 1 == p.len() || p[i + 1..].starts_with(b"\\)") => {
                let f = &mut stack[top];
                f.items.push(Node::End);
                f.last = Last::Anchor;
                i += 1;
            }
            b'(' if !basic => {
                groups = open_group(&mut stack, groups, at, i + 1)?;
                i += 1;
            }
            b')' if !basic && stack.len() > 1 => {
                close_group(&mut stack, &mut closed, basic, at)?;
                i += 1;
            }
            b'|' if !basic => {
                let f = &mut stack[top];
                if f.items.is_empty() {
                    return Err(syntax(
                        at, Reason::EmptyAlternative,
                        "an alternative is empty, which POSIX leaves undefined: write what it matches",
                    ));
                }
                let b = f.branch();
                f.branches.push(b);
                f.branch_at = i + 1;
                f.last = Last::Nothing;
                i += 1;
            }
            b'\\' => {
                let Some(&e) = p.get(i + 1) else {
                    return Err(syntax(
                        at,
                        Reason::TrailingBackslash,
                        "a pattern can't end with `\\`",
                    ));
                };
                match e {
                    b'(' if basic => {
                        groups = open_group(&mut stack, groups, at, i + 2)?;
                    }
                    b')' if basic => {
                        if stack.len() == 1 {
                            return Err(syntax(
                                at,
                                Reason::UnopenedGroup,
                                "`\\)` closes no group: it has no `\\(` before it",
                            ));
                        }
                        close_group(&mut stack, &mut closed, basic, at)?;
                    }
                    b'}' if basic => {
                        return Err(syntax(
                            at,
                            Reason::UnmatchedBrace,
                            "`\\}` closes no interval: it has no `\\{` before it",
                        ));
                    }
                    b'1'..=b'9' => {
                        let n = e - b'0';
                        if !closed[usize::from(n)] {
                            return Err(syntax(
                                at,
                                Reason::BadBackReference,
                                format!(
                                    "`\\{n}` refers to group {n}, which isn't closed before it"
                                ),
                            ));
                        }
                        backref_at.get_or_insert(at);
                        push_atom(&mut stack[top], Node::Back(n));
                    }
                    _ if escapable(e, basic) => {
                        push_atom(&mut stack[top], Node::Char(e));
                    }
                    _ => {
                        let what = if basic && matches!(e, b'+' | b'?' | b'|') {
                            format!(
                                "`\\{}` is not POSIX basic syntax (it is a GNU extension): in basic syntax `{}` is a character, and extended syntax repeats and alternates",
                                e as char, e as char
                            )
                        } else if e.is_ascii_graphic() {
                            format!(
                                "`\\{}` has no meaning in POSIX {} syntax: `\\` comes only before a special character{}",
                                e as char,
                                flavour.name(),
                                if basic { " or a group's number" } else { "" }
                            )
                        } else {
                            format!(
                                "`\\` before character {} has no meaning in POSIX {} syntax",
                                e,
                                flavour.name()
                            )
                        };
                        return Err(syntax(at, Reason::BadEscape, what));
                    }
                }
                i += 2;
            }
            _ => {
                if c >= 128 {
                    return Err(syntax(at, Reason::NotAscii, "a pattern is 7-bit ASCII"));
                }
                push_atom(&mut stack[top], Node::Char(c));
                i += 1;
            }
        }
    }
    if stack.len() > 1 {
        let f = &stack[stack.len() - 1];
        let open = if basic { "\\(" } else { "(" };
        let close = if basic { "\\)" } else { ")" };
        return Err(syntax(
            f.open_at,
            Reason::UnclosedGroup,
            format!("this `{open}` is never closed: a `{close}` is missing"),
        ));
    }
    let f = stack.pop().unwrap_or_else(|| Frame::new(0, 0, 0));
    if !basic && !f.branches.is_empty() && f.items.is_empty() {
        return Err(syntax(
            f.branch_at,
            Reason::EmptyAlternative,
            "an alternative is empty, which POSIX leaves undefined: write what it matches",
        ));
    }
    Ok(Tree {
        node: f.finish(),
        groups,
        backref_at,
    })
}

fn push_atom(f: &mut Frame, node: Node) {
    f.items.push(node);
    f.last = Last::Atom;
}

/// The characters `\` may come before, for the character itself.
fn escapable(e: u8, basic: bool) -> bool {
    if basic {
        matches!(e, b'.' | b'[' | b'\\' | b'*' | b'^' | b'$')
    } else {
        matches!(
            e,
            b'^' | b'.' | b'[' | b'$' | b'(' | b')' | b'|' | b'*' | b'+' | b'?' | b'{' | b'\\'
        )
    }
}

fn open_group(
    stack: &mut Vec<Frame>,
    groups: usize,
    at: usize,
    after: usize,
) -> Result<usize, PatternError> {
    if groups == GROUPS {
        return Err(syntax(
            at,
            Reason::TooManyGroups,
            format!(
                "a pattern holds at most {GROUPS} groups, and this is group {}",
                groups + 1
            ),
        ));
    }
    let n = groups + 1;
    stack.push(Frame::new(n as u8, at, after));
    Ok(n)
}

fn close_group(
    stack: &mut Vec<Frame>,
    closed: &mut [bool; GROUPS + 1],
    basic: bool,
    at: usize,
) -> Result<(), PatternError> {
    let f = stack.pop().unwrap_or_else(|| Frame::new(0, 0, 0));
    if !basic && !f.branches.is_empty() && f.items.is_empty() {
        return Err(syntax(
            at,
            Reason::EmptyAlternative,
            "an alternative is empty, which POSIX leaves undefined: write what it matches",
        ));
    }
    let n = f.group;
    let inner = f.finish();
    closed[usize::from(n)] = true;
    let top = stack.len() - 1;
    push_atom(&mut stack[top], Node::Group(n, Box::new(inner)));
    Ok(())
}

/// An interval's bounds, from just after its `{` (or `\{`): `m`, `m,`, or
/// `m,n`, then `}` (or `\}`). Gives the bounds and where it ends.
fn interval(
    p: &[u8],
    mut i: usize,
    basic: bool,
    at: usize,
) -> Result<(u32, Option<u32>, usize), PatternError> {
    let shown = if basic { "\\{" } else { "{" };
    let close = if basic { "\\}" } else { "}" };
    let number = |i: &mut usize| -> Option<u32> {
        let start = *i;
        let mut v: u32 = 0;
        while *i < p.len() && p[*i].is_ascii_digit() {
            v = v.saturating_mul(10).saturating_add(u32::from(p[*i] - b'0'));
            *i += 1;
        }
        (*i > start).then_some(v)
    };
    let Some(min) = number(&mut i) else {
        return Err(syntax(
            at,
            Reason::BadInterval,
            format!(
                "`{shown}` starts an interval, `{shown}m,n{close}`, and a number must follow it{}",
                if basic {
                    ""
                } else {
                    ": write `\\{` for the character"
                }
            ),
        ));
    };
    let max = if p.get(i) == Some(&b',') {
        i += 1;
        number(&mut i)
    } else {
        Some(min)
    };
    let closes = if basic {
        p[i.min(p.len())..].starts_with(b"\\}")
    } else {
        p.get(i) == Some(&b'}')
    };
    if !closes {
        return Err(syntax(
            at,
            Reason::UnmatchedBrace,
            format!("this interval is never closed: `{close}` must follow its numbers"),
        ));
    }
    let next = i + if basic { 2 } else { 1 };
    for v in [Some(min), max].into_iter().flatten() {
        if v > REPEAT_MAX {
            return Err(syntax(
                at,
                Reason::BadInterval,
                format!("an interval repeats at most {REPEAT_MAX} times, and this one says {v}"),
            ));
        }
    }
    if let Some(max) = max {
        if max < min {
            return Err(syntax(
                at,
                Reason::BadInterval,
                format!("this interval's least count, {min}, is above its most, {max}"),
            ));
        }
    }
    Ok((min, max, next))
}

/// A character class's set.
fn class(name: &[u8]) -> Option<u128> {
    let mut set = 0u128;
    for c in 0u8..128 {
        let ch = c as char;
        let yes = match name {
            b"alpha" => ch.is_ascii_alphabetic(),
            b"digit" => ch.is_ascii_digit(),
            b"alnum" => ch.is_ascii_alphanumeric(),
            b"upper" => ch.is_ascii_uppercase(),
            b"lower" => ch.is_ascii_lowercase(),
            b"space" => matches!(c, b' ' | b'\t' | b'\n' | 11 | 12 | b'\r'),
            b"blank" => matches!(c, b' ' | b'\t'),
            b"punct" => ch.is_ascii_punctuation(),
            b"print" => (0x20..0x7f).contains(&c),
            b"graph" => ch.is_ascii_graphic(),
            b"cntrl" => ch.is_ascii_control(),
            b"xdigit" => ch.is_ascii_hexdigit(),
            _ => return None,
        };
        if yes {
            set |= 1u128 << c;
        }
    }
    Some(set)
}

/// One element of a bracket expression.
enum Element {
    Char(u8),
    Set(u128),
}

/// A bracket expression from its `[`: its set and where it ends.
fn bracket(p: &[u8], open: usize) -> Result<(u128, usize), PatternError> {
    let unclosed = || {
        syntax(
            open,
            Reason::UnclosedBracket,
            "this `[` is never closed: a `]` is missing",
        )
    };
    let mut i = open + 1;
    let negate = p.get(i) == Some(&b'^');
    if negate {
        i += 1;
    }
    let mut set = 0u128;
    let mut first = true;
    let mut after_range = false;
    loop {
        let Some(&c) = p.get(i) else {
            return Err(unclosed());
        };
        if c == b']' && !first {
            i += 1;
            break;
        }
        if c == b'-' && after_range && p.get(i + 1) != Some(&b']') {
            return Err(syntax(
                i, Reason::BadRange,
                "`-` follows a range, which POSIX leaves undefined: put `-` first or last for the character",
            ));
        }
        first = false;
        after_range = false;
        let at = i;
        let (start, next) = element(p, i, open)?;
        i = next;
        let Element::Char(lo) = start else {
            if let Element::Set(s) = start {
                set |= s;
            }
            if p.get(i) == Some(&b'-') && p.get(i + 1).is_some_and(|&n| n != b']') {
                return Err(syntax(at, Reason::BadRange, "a class can't start a range"));
            }
            continue;
        };
        if p.get(i) == Some(&b'-') && p.get(i + 1).is_some_and(|&n| n != b']') {
            let (end, next) = element(p, i + 1, open)?;
            let Element::Char(hi) = end else {
                return Err(syntax(i + 1, Reason::BadRange, "a class can't end a range"));
            };
            if hi < lo {
                return Err(syntax(
                    at,
                    Reason::BadRange,
                    format!(
                        "the range `{}-{}` runs backwards: its end comes before its start",
                        lo as char, hi as char
                    ),
                ));
            }
            for c in lo..=hi {
                set |= 1u128 << c;
            }
            i = next;
            after_range = true;
        } else {
            set |= 1u128 << lo;
        }
    }
    if negate {
        set = !set;
    }
    Ok((set, i))
}

/// A bracket element at `i`: a character, `[:class:]`, `[=c=]`, or `[.c.]`.
fn element(p: &[u8], i: usize, open: usize) -> Result<(Element, usize), PatternError> {
    let c = p[i];
    if c >= 128 {
        return Err(syntax(i, Reason::NotAscii, "a pattern is 7-bit ASCII"));
    }
    if c == b'[' {
        if let Some(&kind @ (b':' | b'=' | b'.')) = p.get(i + 1) {
            let body = i + 2;
            let end = (body..p.len().saturating_sub(1))
                .find(|&k| p[k] == kind && p[k + 1] == b']')
                .ok_or_else(|| {
                    syntax(
                        i,
                        Reason::UnclosedBracket,
                        format!(
                            "this `[{}` is never closed: `{}]` is missing",
                            kind as char, kind as char
                        ),
                    )
                })?;
            let name = &p[body..end];
            let next = end + 2;
            return match kind {
                b':' => class(name).map(|s| (Element::Set(s), next)).ok_or_else(|| {
                    syntax(
                        i, Reason::BadClass,
                        format!(
                            "`[:{}:]` is not a class: the classes are alpha, digit, alnum, upper, lower, space, blank, punct, print, graph, cntrl, and xdigit",
                            String::from_utf8_lossy(name)
                        ),
                    )
                }),
                _ if name.len() == 1 && name[0] >= 128 => {
                    Err(syntax(body, Reason::NotAscii, "a pattern is 7-bit ASCII"))
                }
                _ if name.len() == 1 => Ok((Element::Char(name[0]), next)),
                _ => Err(syntax(
                    i, Reason::BadCollating,
                    format!(
                        "`[{k}{}{k}]` names {} characters: in the C locale it holds exactly one",
                        String::from_utf8_lossy(name),
                        name.len(),
                        k = kind as char
                    ),
                )),
            };
        }
    }
    let _ = open;
    Ok((Element::Char(c), i + 1))
}
