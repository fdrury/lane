// Tries the extension's editing features against a stand-in for VS Code's
// API, with plain Node, no VS Code needed:
//   node editors/vscode/test/extension.test.js
// It activates extension.js, then types a context's `{` (LN-1529, LN-1658),
// presses Enter in a continued statement (LN-1667), and asks for names in
// a hole (LN-1673), checking the text and cursor each leaves; asks what a
// hover sends the debugger (LN-1727); and runs the Step Back Into and Step
// Back Out commands (LN-1620, LN-1642), checking the request each sends.
'use strict';

const assert = require('assert');
const Module = require('module');
const path = require('path');

// ---------------------------------------------------------------- the stand-in

class Position {
  constructor(line, character) {
    this.line = line;
    this.character = character;
  }
  translate(dl, dc) {
    return new Position(this.line + dl, this.character + dc);
  }
}

class Range {
  constructor(a, b, c, d) {
    if (a instanceof Position) {
      this.start = a;
      this.end = b;
    } else {
      this.start = new Position(a, b);
      this.end = new Position(c, d);
    }
  }
}

class Selection extends Range {
  constructor(anchor, active) {
    super(anchor, active);
    this.active = active;
  }
}

const listeners = {};
const providers = {};
const settings = {};
const commands = {};
const on = (name) => (f) => {
  (listeners[name] = listeners[name] || []).push(f);
  return { dispose() {} };
};
const disposable = () => ({ dispose() {}, set() {}, delete() {} });

const vscode = {
  Position,
  Range,
  Selection,
  TextEdit: { replace: (range, newText) => ({ range, newText }) },
  ThemeColor: class {
    constructor(id) {
      this.id = id;
    }
  },
  CompletionItem: class {
    constructor(label, kind) {
      this.label = label;
      this.kind = kind;
    }
  },
  CompletionItemKind: { Variable: 5, Constant: 20, Function: 2 },
  EvaluatableExpression: class {
    constructor(range, expression) {
      this.range = range;
      this.expression = expression;
    }
  },
  OverviewRulerLane: { Right: 4 },
  DiagnosticSeverity: { Error: 0, Warning: 1, Information: 2, Hint: 3 },
  DebugConfigurationProviderTriggerKind: { Dynamic: 2 },
  window: {
    activeTextEditor: undefined,
    visibleTextEditors: [],
    createOutputChannel: () => ({ appendLine() {}, dispose() {} }),
    createTextEditorDecorationType: (options) => ({ options, dispose() {} }),
    onDidChangeVisibleTextEditors: on('visibleEditors'),
    onDidChangeTextEditorVisibleRanges: on('visibleRanges'),
    showInformationMessage: () => Promise.resolve(undefined),
  },
  workspace: {
    textDocuments: [],
    getConfiguration: () => ({ get: (key, fallback) => (key in settings ? settings[key] : fallback) }),
    onDidChangeTextDocument: on('change'),
    onDidSaveTextDocument: on('save'),
    onDidOpenTextDocument: on('open'),
    onDidCloseTextDocument: on('close'),
    onDidChangeConfiguration: on('configuration'),
  },
  languages: {
    createDiagnosticCollection: disposable,
    registerOnTypeFormattingEditProvider: (lang, provider, ...chars) => {
      providers.onType = { provider, chars };
      return disposable();
    },
    registerCompletionItemProvider: (lang, provider, ...chars) => {
      providers.completion = { provider, chars };
      return disposable();
    },
    registerEvaluatableExpressionProvider: (lang, provider) => {
      providers.evaluatable = { lang, provider };
      return disposable();
    },
  },
  debug: {
    registerDebugAdapterDescriptorFactory: disposable,
    registerDebugConfigurationProvider: disposable,
  },
  commands: {
    registerCommand: (id, f) => {
      commands[id] = f;
      return disposable();
    },
  },
};

/** A document over `lines`, which edits change in place. */
function documentOf(lines) {
  const doc = {
    lines,
    version: 1,
    languageId: 'lane',
    isUntitled: true,
    isDirty: true,
    uri: { scheme: 'untitled', toString: () => 'untitled:test.lane', fsPath: 'test.lane' },
    get lineCount() {
      return lines.length;
    },
    lineAt(i) {
      const text = lines[i];
      const lead = /^\s*/.exec(text)[0].length;
      return { text, range: new Range(i, 0, i, text.length), firstNonWhitespaceCharacterIndex: lead };
    },
    offsetAt(p) {
      let n = 0;
      for (let i = 0; i < p.line; i++) n += lines[i].length + 1;
      return n + p.character;
    },
    getWordRangeAtPosition(p) {
      const text = lines[p.line];
      const re = /[A-Za-z][A-Za-z0-9_]*|[0-9][0-9_]*/g;
      let m;
      while ((m = re.exec(text)) !== null) {
        if (m.index <= p.character && p.character <= m.index + m[0].length) {
          return new Range(p.line, m.index, p.line, m.index + m[0].length);
        }
      }
      return undefined;
    },
    replace(range, text) {
      const head = lines[range.start.line].slice(0, range.start.character);
      const tail = lines[range.end.line].slice(range.end.character);
      const added = (head + text + tail).split('\n');
      lines.splice(range.start.line, range.end.line - range.start.line + 1, ...added);
      doc.version++;
    },
  };
  return doc;
}

function editorOf(doc, options = { insertSpaces: true, tabSize: 4 }) {
  return {
    document: doc,
    options,
    selection: undefined,
    visibleRanges: [],
    setDecorations() {},
    edit(build) {
      const replacements = [];
      build({ replace: (range, text) => replacements.push([range, text]), insert: (p, text) => replacements.push([new Range(p, p), text]) });
      for (const [range, text] of replacements.reverse()) doc.replace(range, text);
      return Promise.resolve(true);
    },
  };
}

// ---------------------------------------------------------------- loading

const resolve = Module._resolveFilename;
Module._resolveFilename = function (request, ...rest) {
  if (request === 'vscode') return 'vscode';
  return resolve.call(this, request, ...rest);
};
require.cache.vscode = { id: 'vscode', filename: 'vscode', loaded: true, exports: vscode };
const extension = require(path.join(__dirname, '..', 'extension.js'));
extension.activate({ subscriptions: [] });

let passed = 0;
async function test(name, body) {
  try {
    await body();
    passed++;
  } catch (e) {
    console.error(`FAIL ${name}\n${e.stack}`);
    process.exitCode = 1;
  }
}

const tick = () => new Promise((r) => setTimeout(r, 5));

/** Type `{` (closed by VS Code as `{}`) where `|` is, and give the lines and cursor after. */
async function typeBrace(text, options) {
  const lines = text.split('\n');
  const line = lines.findIndex((l) => l.includes('|'));
  const col = lines[line].indexOf('|');
  lines[line] = lines[line].replace('|', '{}');
  const doc = documentOf(lines);
  const editor = editorOf(doc, options);
  vscode.window.activeTextEditor = editor;
  vscode.window.visibleTextEditors = [editor];
  const change = { range: new Range(line, col, line, col), rangeLength: 0, text: '{}' };
  for (const f of listeners.change) f({ document: doc, contentChanges: [change], reason: undefined });
  await tick();
  const sel = editor.selection;
  return { lines: doc.lines, cursor: sel && [sel.active.line, sel.active.character] };
}

(async () => {
  await test('a loop that restarts gets its body, its restart and its end (LN-1658)', async () => {
    const r = await typeBrace('    start loop_top_right if row__count_i > 0 |');
    assert.deepStrictEqual(r.lines, [
      '    start loop_top_right if row__count_i > 0 {',
      '        ',
      '        restart loop_top_right;',
      '    } end loop_top_right;',
    ]);
    assert.deepStrictEqual(r.cursor, [1, 8]);
  });

  await test('a context gets its leave, a for-each none (LN-1658)', async () => {
    let r = await typeBrace('start context_parse |');
    assert.deepStrictEqual(r.lines, ['start context_parse {', '    ', '    leave context_parse;', '} end context_parse;']);
    r = await typeBrace('  start loop_walk for c__character in t__text |', { insertSpaces: true, tabSize: 2 });
    assert.deepStrictEqual(r.lines, ['  start loop_walk for c__character in t__text {', '    ', '  } end loop_walk;']);
    assert.deepStrictEqual(r.cursor, [1, 4]);
  });

  await test('a long condition: the end under `start` (LN-1529)', async () => {
    const r = await typeBrace('    start loop_scan if (a__count_i > 0)\n            and (b__count_i > 0) |');
    assert.deepStrictEqual(r.lines.slice(1), ['            and (b__count_i > 0) {', '        ', '        restart loop_scan;', '    } end loop_scan;']);
    assert.deepStrictEqual(r.cursor, [2, 8]);
  });

  await test('a routine gets its body and its end, with no jump (LN-1653)', async () => {
    let r = await typeBrace('procedure solve(input__text) |');
    assert.deepStrictEqual(r.lines, ['procedure solve(input__text) {', '    ', '} end solve;']);
    assert.deepStrictEqual(r.cursor, [1, 4]);
    r = await typeBrace('function half__count_i(x__count_i range 0 .. 9__count_i) range 0 .. 4__count_i\n-- requires x__count_i > 0;\n|');
    assert.deepStrictEqual(r.lines.slice(2), ['{', '    ', '} end half__count_i;']);
  });

  await test('lane.contexts.addJump off: the body and end only', async () => {
    settings['contexts.addJump'] = false;
    const r = await typeBrace('start loop_x if a__flag |');
    delete settings['contexts.addJump'];
    assert.deepStrictEqual(r.lines, ['start loop_x if a__flag {', '    ', '} end loop_x;']);
  });

  await test('lane.contexts.addEnd off: nothing added', async () => {
    settings['contexts.addEnd'] = false;
    const r = await typeBrace('start loop_x if a__flag |');
    delete settings['contexts.addEnd'];
    assert.deepStrictEqual(r.lines, ['start loop_x if a__flag {}']);
  });

  await test('Enter registers on newline and indents a continuation twice (LN-1667)', async () => {
    assert.deepStrictEqual(providers.onType.chars, ['\n']);
    const doc = documentOf(['    constant EXAMPLE__TEXT :=', '    ']);
    const edits = providers.onType.provider.provideOnTypeFormattingEdits(doc, new Position(1, 4), '\n', { insertSpaces: true, tabSize: 4 });
    assert.strictEqual(edits.length, 1);
    assert.deepStrictEqual([edits[0].range.start.character, edits[0].range.end.character, edits[0].newText], [0, 4, '            ']);
    // Already right: no edit.
    const done = documentOf(['    x__count_i := 1__count_i;', '    ']);
    assert.deepStrictEqual(providers.onType.provider.provideOnTypeFormattingEdits(done, new Position(1, 4), '\n', { insertSpaces: true, tabSize: 4 }), []);
  });

  await test('names offered in a hole, not elsewhere (LN-1673)', async () => {
    assert.deepStrictEqual(providers.completion.chars, ['{']);
    const doc = documentOf(['procedure p(rows__count_i) {', '    variable total__count_i := 0__count_i;', '    write_output("{}");', '    x := 1;', '} end p;']);
    const items = providers.completion.provider.provideCompletionItems(doc, new Position(2, 19));
    assert.deepStrictEqual(items.map((i) => [i.label, i.detail]), [
      ['total__count_i', 'variable'],
      ['rows__count_i', 'parameter'],
    ]);
    assert.strictEqual(providers.completion.provider.provideCompletionItems(doc, new Position(3, 5)), undefined);
  });

  await test('a hover asks the debugger for the whole path under the mouse (LN-1727)', async () => {
    assert.strictEqual(providers.evaluatable.lang, 'lane');
    const doc = documentOf(['procedure p(sample__probe) {', '    write_output("{sample__probe.level__metres_q}");', '    x := 1;', '} end p;']);
    const e = providers.evaluatable.provider.provideEvaluatableExpression(doc, new Position(1, 37));
    assert.strictEqual(e.expression, 'sample__probe.level__metres_q');
    assert.deepStrictEqual([e.range.start.line, e.range.start.character, e.range.end.character], [1, 19, 48]);
    // Nothing there: VS Code's own word.
    assert.strictEqual(providers.evaluatable.provider.provideEvaluatableExpression(doc, new Position(2, 6)), undefined);
  });

  await test('Step Back Into and Step Back Out send their requests to the focused Lane session (LN-1620, LN-1642)', async () => {
    const sent = [];
    const session = { id: 's1', type: 'lane', customRequest: (command, args) => sent.push([command, args]) };
    vscode.debug.activeDebugSession = session;
    vscode.debug.activeStackItem = { session, threadId: 1, frameId: 4 };
    await commands['lane.stepBackInto']();
    await commands['lane.stepBackOut']();
    assert.deepStrictEqual(sent, [
      ['stepBackInto', { threadId: 1 }],
      ['stepBackOut', { threadId: 1 }],
    ]);
    // Refused (in the main procedure, say): VS Code shows why.
    const shown = [];
    vscode.window.showErrorMessage = (m) => shown.push(m);
    session.customRequest = () => Promise.reject(new Error('this is the main procedure'));
    await commands['lane.stepBackOut']();
    assert.deepStrictEqual(shown, ['Lane: Step Back Out: this is the main procedure']);
    vscode.debug.activeDebugSession = undefined;
    vscode.debug.activeStackItem = undefined;
  });

  console.log(`${passed} test(s) passed`);
})();
