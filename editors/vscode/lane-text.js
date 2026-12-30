// Text helpers for the Lane extension that need no editor, so they can be
// tried with plain Node (`node test/lane-text.test.js`).
'use strict';

// The unit part of a name or a named number: from its `__` to the end of
// the word (`__metres_i` in `distance__metres_i`, `__COUNT_I` in
// `MAX__COUNT_I`, `__count_i` in `5__count_i`), from the moment the `__`
// is typed (`__` in `speed__`, LN-1666). Group 1 is the unit part.
const UNIT_PART = /(?<![A-Za-z0-9_])[A-Za-z0-9][A-Za-z0-9_]*?(__(?:[A-Za-z][A-Za-z0-9_]*)?)(?![A-Za-z0-9_])/g;

/** The [start, end) offsets of every unit part in `text`. */
function unitRanges(text) {
  const out = [];
  UNIT_PART.lastIndex = 0;
  let m;
  while ((m = UNIT_PART.exec(text)) !== null) {
    const end = m.index + m[0].length;
    out.push([end - m[1].length, end]);
  }
  return out;
}

// A context's first line (LN-1012): `start context_x ...` or `start loop_x ...`.
const START = /^(\s*)start\s+((?:context|loop)_[A-Za-z0-9]+(?:_[A-Za-z0-9]+)*)\b/;
const LOOKBACK = 4;

function indentOf(line) {
  return /^\s*/.exec(line)[0].length;
}

function escapeRegExp(s) {
  return s.replace(/[.*+?^${}()|[\]\\]/g, '\\$&');
}

/**
 * The context a `{` just typed at (`line`, `col`) opens, if its end line is
 * missing: { name, indent, jump } or null, `jump` being the statement that
 * ends its body (LN-1658, `contextJump`). `lineAt(i)` gives line i's text and
 * `lineCount` the number of lines. The `{` may be followed by the `}` that
 * VS Code closes it with, and nothing else. The context's `start` is on the
 * `{`'s line or up to four lines above it (a long condition), with no `{`,
 * `}` or `;` between. Its end is missing unless a `} end <name>` follows
 * before the code leaves the block (a line indented less than `start`, or
 * at its indentation and not starting with `}`), or `start <name>` comes again.
 */
function contextToClose(lineAt, lineCount, line, col) {
  const text = lineAt(line);
  if (text[col] !== '{') return null;
  const before = text.slice(0, col);
  let after = text.slice(col + 1);
  if (after.startsWith('}')) after = after.slice(1);
  if (after.trim() !== '') return null;
  // Not in a comment or a string.
  if (before.includes('//') || (before.split('"').length - 1) % 2 === 1) return null;
  let m = START.exec(text);
  let startText = text;
  if (m && /[{};]/.test(before.slice(m[0].length))) return null;
  if (!m) {
    if (/[{};]/.test(before)) return null;
    for (let k = line - 1; k >= 0 && line - k <= LOOKBACK; k--) {
      const t = lineAt(k);
      m = START.exec(t);
      if (m) {
        if (/[{};]/.test(t.slice(m[0].length))) return null;
        startText = t;
        break;
      }
      if (/[{};]/.test(t)) return null;
    }
  }
  if (!m) return null;
  const indent = m[1];
  const name = m[2];
  const endLine = new RegExp('^\\s*\\}\\s*end\\s+' + escapeRegExp(name) + '\\b');
  const startAgain = new RegExp('\\bstart\\s+' + escapeRegExp(name) + '\\b');
  for (let i = line + 1; i < lineCount; i++) {
    const t = lineAt(i);
    if (t.trim() === '') continue;
    if (endLine.test(t)) return null;
    if (startAgain.test(t)) break;
    const n = indentOf(t);
    if (n < indent.length) break;
    if (n === indent.length && !/^\s*\}/.test(t)) break;
  }
  return { name, indent, jump: contextJump(name, startText.slice(m[0].length)) };
}

// A routine's first line (LN-1653): `function name(` or `procedure name(`.
const ROUTINE_START = /^(\s*)(?:function|procedure)\s+([A-Za-z][A-Za-z0-9_]*)\s*\(/;
// How far above its `{` a routine's first line may be: a long parameter
// list and its proof lines.
const ROUTINE_LOOKBACK = 20;

/**
 * The routine a `{` just typed at (`line`, `col`) opens, if its end line is
 * missing (LN-1653): { name, indent, jump: null } or null, as
 * `contextToClose` gives for a context. The `{` may be followed by the `}`
 * VS Code closes it with, and nothing else. The routine's `function` or
 * `procedure` line is the `{`'s or up to twenty lines above it, with no
 * `{` or `}` between, and no `;` but a proof line's (`-- requires ...;`).
 * Its end is missing unless a `} end <name>` follows before the code leaves
 * the routine (a line indented less than its first line, or at its
 * indentation and not starting with `}`), or another routine starts.
 */
function routineToClose(lineAt, lineCount, line, col) {
  const text = lineAt(line);
  if (text[col] !== '{') return null;
  const before = text.slice(0, col);
  let after = text.slice(col + 1);
  if (after.startsWith('}')) after = after.slice(1);
  if (after.trim() !== '') return null;
  if (before.includes('//') || (before.split('"').length - 1) % 2 === 1) return null;
  const proof = (t) => /^\s*--\s/.test(t);
  let m = null;
  for (let k = line; k >= 0 && line - k <= ROUTINE_LOOKBACK; k--) {
    const t = k === line ? before : lineAt(k);
    if (/[{}]/.test(t)) return null;
    if (t.includes(';') && !proof(t)) return null;
    m = ROUTINE_START.exec(t);
    if (m) break;
  }
  if (!m) return null;
  const indent = m[1];
  const name = m[2];
  const endLine = new RegExp('^\\s*\\}\\s*end\\s+' + escapeRegExp(name) + '\\b');
  for (let i = line + 1; i < lineCount; i++) {
    const t = lineAt(i);
    if (t.trim() === '') continue;
    if (endLine.test(t)) return null;
    if (ROUTINE_START.test(t)) break;
    const n = indentOf(t);
    if (n < indent.length) break;
    if (n === indent.length && !/^\s*\}/.test(t)) break;
  }
  return { name, indent, jump: null };
}

/**
 * The jump that ends a new context's body (LN-1658), from its name and what
 * follows the name on its `start` line: `restart loop_x;` for a loop that
 * runs again only when told (`start loop_x if ...`, `start loop_x`),
 * `leave context_x;` for a context, and none for a for-each, which goes on
 * to the next item by itself, or an `on`, whose body is its arms.
 */
function contextJump(name, rest) {
  const word = (/^\s*([A-Za-z]+)\b/.exec(rest) || [])[1];
  if (word === 'for' || word === 'on') return null;
  return name.startsWith('loop_') ? `restart ${name};` : `leave ${name};`;
}

/** VS Code's severities by name, for `lane check --format json`'s `severity`. */
function severityName(severity) {
  switch (severity) {
    case 'error':
      return 'Error';
    case 'warning':
      return 'Warning';
    case 'hint':
    case 'help':
      return 'Hint';
    default:
      return 'Information';
  }
}

/**
 * The diagnostics of `lane check --format json`'s output: a list of
 * { file, severity, code, message, startLine, startCol, endLine, endCol },
 * lines and columns from 0 with the end exclusive, as VS Code counts them.
 * A diagnostic about a whole file (line 0) covers its first line.
 * Returns null if `stdout` isn't that output.
 */
function parseCheck(stdout) {
  let doc;
  try {
    doc = JSON.parse(stdout);
  } catch (e) {
    return null;
  }
  if (!doc || !Array.isArray(doc.diagnostics)) return null;
  return doc.diagnostics.map((d) => {
    const whole = !d.line;
    const startLine = whole ? 0 : d.line - 1;
    const startCol = whole ? 0 : Math.max(0, d.column - 1);
    let endLine = whole ? 0 : Math.max(startLine, (d.end_line || d.line) - 1);
    let endCol = whole ? 1000 : Math.max(0, (d.end_column || d.column) - 1);
    if (endLine === startLine && endCol <= startCol) endCol = startCol + 1;
    let message = String(d.message || '');
    if (d.help) message += '\nhelp: ' + d.help;
    return {
      file: String(d.file || ''),
      severity: severityName(d.severity),
      code: d.code ? String(d.code) : undefined,
      message,
      startLine,
      startCol,
      endLine,
      endCol,
    };
  });
}

/** The end line's text after its `}`: `end loop_x;`, with the `;` a context's end takes (LN-1515). */
function contextEnd(name) {
  return `end ${name};`;
}

// The launch `lane debug --dap` gets (LN-1584) when F5 is pressed with no
// launch.json, or a launch.json entry with no program: the .lane file
// open in the editor. `config` is the launch configuration VS Code gives
// (empty with no launch.json), `file` the open file's path or undefined.
// Returns the configuration to run, or undefined when there is nothing to
// debug (no Lane file open).
function debugConfiguration(config, file) {
  const c = Object.assign({}, config || {});
  const isLane = typeof file === 'string' && file.toLowerCase().endsWith('.lane');
  if (!c.type && !c.request && !c.name) {
    if (!isLane) return undefined;
    c.type = 'lane';
    c.request = 'launch';
    c.name = 'Debug this Lane file';
  }
  if (!c.program) {
    if (!isLane) return undefined;
    c.program = file;
  }
  return c;
}

// Where Step Back Into (LN-1620) and Step Back Out (LN-1642) send
// `stepBackInto` and `stepBackOut`: the focused Lane debug session and
// the thread VS Code has in focus. `item` is
// `vscode.debug.activeStackItem` (a thread or a stack frame, both with
// `session` and `threadId`; VS Code 1.90 and later, undefined before or
// when nothing is focused), `session` is `vscode.debug.activeDebugSession`.
// The VM has one thread, 1, which is used when nothing better is known.
// Returns { session, threadId }, or undefined when no Lane session is
// focused.
function stepBackIntoTarget(item, session) {
  if (!session || session.type !== 'lane') return undefined;
  const sameSession = item && item.session && item.session.id === session.id;
  const threadId = sameSession && Number.isInteger(item.threadId) ? item.threadId : 1;
  return { session, threadId };
}

// ---------------------------------------------------------------- lines

/**
 * Where `text`'s comment starts (its `//` outside a text literal), or -1.
 * A literal runs from `"` to the next unescaped `"` or the line's end.
 */
function commentStart(text) {
  let inString = false;
  for (let i = 0; i < text.length; i++) {
    const c = text[i];
    if (inString) {
      if (c === '\\') i++;
      else if (c === '"') inString = false;
    } else if (c === '"') {
      inString = true;
    } else if (c === '/' && text[i + 1] === '/') {
      return i;
    }
  }
  return -1;
}

/** `text` without its comment, each character inside a text literal a space (its quotes kept). */
function codeOf(text) {
  let out = '';
  let inString = false;
  for (let i = 0; i < text.length; i++) {
    const c = text[i];
    if (inString) {
      if (c === '\\' && i + 1 < text.length) {
        out += '  ';
        i++;
      } else if (c === '"') {
        inString = false;
        out += c;
      } else {
        out += ' ';
      }
    } else if (c === '/' && text[i + 1] === '/') {
      break;
    } else {
      if (c === '"') inString = true;
      out += c;
    }
  }
  return out;
}

// ---------------------------------------------------------------- TODO

const TODO = /\b(?:TODO|FIXME|XXX)\b/g;

/** The [start, end) offsets of each TODO, FIXME and XXX in `text`'s comment (LN-1669). */
function todoRanges(text) {
  const at = commentStart(text);
  if (at < 0) return [];
  const out = [];
  TODO.lastIndex = at;
  let m;
  while ((m = TODO.exec(text)) !== null) out.push([m.index, m.index + m[0].length]);
  return out;
}

// ---------------------------------------------------------------- Enter

const STATEMENT_LOOKBACK = 60;
const OPENERS = '([{';
const CLOSERS = ')]}';

/**
 * Where the statement that holds line `last` starts, reading back from
 * column `upTo` of its code (as codeOf gives it). Returns { start, opener }:
 * `start` is the statement's first line; `opener` is true when the reading
 * stopped at an unmatched `{` the statement sits right inside (a block, or
 * a list in braces), false when it stopped at a `;`, a `}` that ends a
 * line, a blank line, or the lookback's limit. Brackets on the way are
 * passed over, and so are comment lines.
 */
function statementStart(lineAt, last, upTo) {
  let depth = 0;
  let firstCode = last;
  for (let k = last; k >= 0 && last - k <= STATEMENT_LOOKBACK; k--) {
    const raw = lineAt(k);
    if (raw.trim() === '') return { start: firstCode, opener: false };
    const code = codeOf(raw).replace(/\s+$/, '');
    if (code.trim() === '') continue; // a comment line
    const end = k === last ? upTo : code.length;
    for (let i = end - 1; i >= 0; i--) {
      const c = code[i];
      const endsLine = k !== last && i === code.length - 1;
      if (c === ';' && depth === 0) return { start: i === code.length - 1 ? firstCode : k, opener: false };
      if (CLOSERS.includes(c)) {
        if (c === '}' && endsLine && depth === 0) return { start: firstCode, opener: false };
        depth++;
      } else if (OPENERS.includes(c)) {
        if (depth > 0) depth--;
        else if (c === '{') return { start: endsLine ? firstCode : k, opener: true };
      }
    }
    firstCode = k;
  }
  return { start: firstCode, opener: false };
}

/**
 * The indentation Enter gives line `line` (LN-1667, R117), `unit` being one
 * level (four spaces, or a tab), as { indent, closeIndent } or null to keep
 * VS Code's. Inside an unfinished statement (the line above ends with
 * neither `;` nor a brace), the new line is a continuation, two levels in
 * from the statement's first line, and so is every later one; after a
 * statement that took several lines ends (`;`), the next line goes back to
 * its first line's level; after its `{`, one level in from its first line,
 * and `closeIndent` puts a `}` on the line below at the first line's level.
 * An item of a list in braces (a line ending in `,`) keeps its indentation,
 * and so does a comment or a proof line.
 */
function enterIndent(lineAt, lineCount, line, unit) {
  if (line < 1) return null;
  const above = lineAt(line - 1);
  if (/^\s*--(\s|$)/.test(above)) return null;
  if (/^\s*\/\//.test(lineAt(line))) return null;
  const code = codeOf(above).replace(/\s+$/, '');
  if (code.trim() === '') return null;
  const last = code[code.length - 1];
  const lead = (k) => /^\s*/.exec(lineAt(k))[0];
  if (last === '}') return null;
  if (last === ';' || last === '{') {
    const { start } = statementStart(lineAt, line - 1, code.length - 1);
    if (last === ';') return { indent: lead(start), closeIndent: null };
    const below = line + 1 < lineCount ? lineAt(line + 1) : '';
    return { indent: lead(start) + unit, closeIndent: /^\s*\}/.test(below) ? lead(start) : null };
  }
  const { start, opener } = statementStart(lineAt, line - 1, code.length);
  if (last === ',' && opener) return null; // an item of a list in braces
  return { indent: lead(start) + unit + unit, closeIndent: null };
}

// ---------------------------------------------------------------- holes and names

/**
 * The column of the `{` that opens the hole column `col` of `text` is in
 * (after the `{`, up to its `}`), or -1. A hole is in a text literal; `{{`
 * is a brace written out; a hole holds no `"` and no other brace.
 */
function holeAt(text, col) {
  let inString = false;
  let hole = -1;
  for (let i = 0; i < col && i < text.length; i++) {
    const c = text[i];
    if (!inString) {
      if (c === '/' && text[i + 1] === '/') return -1;
      if (c === '"') inString = true;
    } else if (hole >= 0) {
      if (c === '}') hole = -1;
      else if (c === '"') {
        hole = -1;
        inString = false;
      } else if (c === '{') hole = i;
    } else if (c === '\\') {
      i++;
    } else if (c === '"') {
      inString = false;
    } else if (c === '{' || c === '}') {
      if (text[i + 1] === c) i++;
      else if (c === '{') hole = i;
    }
  }
  return inString ? hole : -1;
}

// ---------------------------------------------------------------- hover

const isWordChar = (c) => c !== undefined && /[A-Za-z0-9_]/.test(c);

/** The column of the `[` that the `]` at column `close` of `code` closes, or -1. */
function openBracket(code, close) {
  let depth = 0;
  for (let i = close; i >= 0; i--) {
    if (code[i] === ']') depth++;
    else if (code[i] === '[') {
      depth--;
      if (depth === 0) return i;
    } else if (code[i] === ';' || code[i] === '{' || code[i] === '}') {
      return -1;
    }
  }
  return -1;
}

/**
 * The [start, end) columns of the expression a hover at column `col` of
 * `text` asks the debugger for (LN-1727), or null to leave it to VS Code's
 * word: the whole path the word under the mouse ends, so hovering `c` in
 * `a.b.c` gives `a.b.c` and hovering `b` gives `a.b`; on a `]`, the path
 * that element ends (`x[first + 2]`); a built-in method with nothing
 * between its brackets is taken with them (`line__text.used()`), as the
 * debugger shows it without running the program's routines. In a hole of
 * a text literal the hole's text is read; anywhere else in a literal, or
 * in a comment, nothing is.
 */
function expressionAt(text, col) {
  const hole = holeAt(text, col);
  let code;
  if (hole >= 0) {
    let end = hole + 1;
    while (end < text.length && text[end] !== '}' && text[end] !== '"') end++;
    code = ' '.repeat(hole + 1) + text.slice(hole + 1, end);
  } else {
    code = codeOf(text);
  }
  let start;
  let end;
  if (isWordChar(code[col])) {
    start = col;
    while (isWordChar(code[start - 1])) start--;
    end = col;
    while (isWordChar(code[end])) end++;
    // A number, which VS Code's word covers as well.
    if (/[0-9]/.test(code[start])) return null;
    if (code[start - 1] === '.' && code[end] === '(' && code[end + 1] === ')') end += 2;
  } else if (code[col] === ']') {
    end = col + 1;
    start = openBracket(code, col);
    if (start < 0) return null;
  } else {
    return null;
  }
  // Take in what the path starts from: `a.` before a field, `x` before
  // `[`, each part a name or an index.
  for (;;) {
    const before = code[start - 1];
    let last;
    if (before === '.') last = start - 2;
    else if (code[start] === '[' && (isWordChar(before) || before === ']')) last = start - 1;
    else break;
    if (isWordChar(code[last])) {
      let s = last;
      while (isWordChar(code[s - 1])) s--;
      if (/[0-9]/.test(code[s])) break;
      start = s;
    } else if (code[last] === ']') {
      const s = openBracket(code, last);
      if (s < 0) break;
      start = s;
    } else {
      break;
    }
  }
  if (code[start] === '[') return null;
  return [start, end];
}

const NAME = /\b[A-Za-z][A-Za-z0-9_]*__[A-Za-z0-9_]*[A-Za-z0-9]\b/g;
const ROUTINE = /^(?:function|procedure)\s+([A-Za-z][A-Za-z0-9_]*)/;

/**
 * The names a hole on line `line` can use (LN-1673): the parameters of the
 * routine it is in, the constants and variables declared in it above the
 * line, and the items its for-eaches name, nearest first, then the
 * file's own constants and functions. Each is { name, kind }, kind being
 * 'variable', 'parameter', 'constant' or 'function'. Declarations are read
 * line by line, without scopes: a name of a block that has ended is
 * offered too, and `lane check` says so if it is used.
 */
function namesInScope(lineAt, lineCount, line) {
  const out = [];
  const seen = new Set();
  const add = (name, kind) => {
    if (seen.has(name)) return;
    seen.add(name);
    out.push({ name, kind });
  };
  // The routine `line` is in: the last routine line at the margin above
  // it, unless a `}` at the margin (the end of a routine) comes first.
  let routine = -1;
  for (let k = line; k >= 0; k--) {
    const t = lineAt(k);
    if (ROUTINE.test(t)) {
      routine = k;
      break;
    }
    if (k < line && /^\}/.test(t)) break;
  }
  if (routine >= 0) {
    for (let k = line - 1; k > routine; k--) {
      const code = codeOf(lineAt(k));
      const local = /\b(constant|variable)\s+([A-Za-z][A-Za-z0-9_]*)/g;
      let m;
      const found = [];
      while ((m = local.exec(code)) !== null) found.push([m[2], m[1] === 'constant' ? 'constant' : 'variable']);
      const each = /\bstart\s+loop_[A-Za-z0-9_]+\s+for\s+(.*?)\s+in\b/.exec(code);
      if (each) for (const n of each[1].match(NAME) || []) found.push([n, 'variable']);
      for (const [n, kind] of found.reverse()) add(n, kind);
    }
    // The parameters, from the `(` after the routine's name to its `)`.
    let depth = 0;
    let opened = false;
    let params = '';
    for (let k = routine; k < lineCount && k <= routine + 20; k++) {
      const code = codeOf(lineAt(k));
      let i = 0;
      if (k === routine) i = code.indexOf('(');
      if (i < 0) break;
      for (; i < code.length; i++) {
        const c = code[i];
        if (c === '(') {
          depth++;
          opened = true;
        } else if (c === ')') depth--;
        if (opened && depth === 0) break;
        params += c;
      }
      if (opened && depth === 0) break;
      params += ' ';
    }
    for (const n of params.match(NAME) || []) add(n, 'parameter');
  }
  for (let k = 0; k < lineCount; k++) {
    const t = lineAt(k);
    let m = /^constant\s+([A-Za-z][A-Za-z0-9_]*)/.exec(t);
    if (m) add(m[1], 'constant');
    m = /^function\s+([A-Za-z][A-Za-z0-9_]*)/.exec(t);
    if (m) add(m[1], 'function');
  }
  return out;
}

module.exports = {
  unitRanges,
  contextToClose,
  routineToClose,
  contextJump,
  contextEnd,
  severityName,
  parseCheck,
  debugConfiguration,
  stepBackIntoTarget,
  commentStart,
  codeOf,
  todoRanges,
  enterIndent,
  holeAt,
  namesInScope,
  expressionAt,
};
