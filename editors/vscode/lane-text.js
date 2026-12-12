// Text helpers for the Lane extension that need no editor, so they can be
// tried with plain Node (`node test/lane-text.test.js`).
'use strict';

// The unit part of a name or a named number: from its `__` to the end of
// the word (`__metres_i` in `distance__metres_i`, `__COUNT_I` in
// `MAX__COUNT_I`, `__count_i` in `5__count_i`). Group 1 is the unit part.
const UNIT_PART = /(?<![A-Za-z0-9_])[A-Za-z0-9][A-Za-z0-9_]*?(__[A-Za-z][A-Za-z0-9_]*)/g;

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
 * missing: { name, indent } or null. `lineAt(i)` gives line i's text and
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
  if (m && /[{};]/.test(before.slice(m[0].length))) return null;
  if (!m) {
    if (/[{};]/.test(before)) return null;
    for (let k = line - 1; k >= 0 && line - k <= LOOKBACK; k--) {
      const t = lineAt(k);
      m = START.exec(t);
      if (m) {
        if (/[{};]/.test(t.slice(m[0].length))) return null;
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
  return { name, indent };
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

// Where Step Back Into (LN-1620) sends `stepBackInto`: the focused Lane
// debug session and the thread VS Code has in focus. `item` is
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

module.exports = { unitRanges, contextToClose, contextEnd, severityName, parseCheck, debugConfiguration, stepBackIntoTarget };
