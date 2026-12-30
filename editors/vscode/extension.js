// The Lane extension's code: the unit part of a name dimmed
// (LN-1535), TODO marked in comments (LN-1669), a context's body, jump and
// end line added when its `{` is typed (LN-1529, LN-1658), a continued
// line indented twice on Enter (LN-1667), the names in scope offered in a
// hole (LN-1673), `lane check` on save, its warnings as warnings, never as
// errors (LN-1518), the `lane` debug type, which starts `lane debug --dap`
// (LN-1584), and its Step Back Into and Step Back Out buttons (LN-1620,
// LN-1642), and the whole path under the mouse for a hover while
// debugging (LN-1727). Colouring is the
// grammar's (syntaxes/lane.tmLanguage.json).
// Plain JavaScript with no dependencies, so the folder installs as it is.
'use strict';

const vscode = require('vscode');
const childProcess = require('child_process');
const path = require('path');
const {
  unitRanges,
  todoRanges,
  contextToClose,
  routineToClose,
  contextEnd,
  enterIndent,
  holeAt,
  namesInScope,
  parseCheck,
  debugConfiguration,
  stepBackIntoTarget,
  expressionAt,
} = require('./lane-text');

const LANE = 'lane';
// Whole documents up to this size get their unit parts found at once;
// larger ones only around what is on screen.
const WHOLE_DOCUMENT_CHARS = 1000000;
const SCREEN_MARGIN_LINES = 200;
const CHECK_TIMEOUT_MS = 30000;

let output;

function config() {
  return vscode.workspace.getConfiguration('lane');
}

/**
 * The `lane` program `lane.path` names, with `${workspaceFolder}` standing
 * for `folder` (a workspace folder, or undefined).
 */
function lanePathIn(folder) {
  let p = String(config().get('path', 'lane')).trim() || 'lane';
  if (folder) p = p.replace(/\$\{workspaceFolder\}/g, folder.uri.fsPath);
  return p;
}

/** A document's length in characters, without copying its text. */
function lengthOf(doc) {
  const last = doc.lineCount - 1;
  return doc.offsetAt(new vscode.Position(last, doc.lineAt(last).text.length));
}

// ---------------------------------------------------------------- units and TODO

/**
 * A decoration on what `rangesOf(lineText)` finds in each line: the unit
 * parts dimmed (LN-1535), TODO, FIXME and XXX in comments (LN-1669).
 * `make()` gives the decoration from the settings, or undefined when it is
 * turned off.
 */
class LineMarks {
  constructor(make, rangesOf) {
    this.make = make;
    this.rangesOf = rangesOf;
    this.decoration = undefined;
    this.timers = new Map();
  }

  /** (Re)create the decoration from the settings; none when turned off. */
  configure() {
    if (this.decoration) this.decoration.dispose();
    this.decoration = this.make(config());
  }

  refresh(editor) {
    if (!editor || editor.document.languageId !== LANE) return;
    if (!this.decoration) return;
    const doc = editor.document;
    const ranges = [];
    const mark = (line) => {
      for (const [a, b] of this.rangesOf(doc.lineAt(line).text)) ranges.push(new vscode.Range(line, a, line, b));
    };
    if (lengthOf(doc) <= WHOLE_DOCUMENT_CHARS) {
      for (let line = 0; line < doc.lineCount; line++) mark(line);
    } else {
      for (const visible of editor.visibleRanges) {
        const first = Math.max(0, visible.start.line - SCREEN_MARGIN_LINES);
        const last = Math.min(doc.lineCount - 1, visible.end.line + SCREEN_MARGIN_LINES);
        for (let line = first; line <= last; line++) mark(line);
      }
    }
    editor.setDecorations(this.decoration, ranges);
  }

  /** Refresh soon, once, however many events come first. */
  later(editor, ms) {
    if (!editor) return;
    const key = editor.document.uri.toString();
    clearTimeout(this.timers.get(key));
    this.timers.set(
      key,
      setTimeout(() => {
        this.timers.delete(key);
        this.refresh(editor);
      }, ms),
    );
  }

  refreshAll() {
    for (const editor of vscode.window.visibleTextEditors) this.refresh(editor);
  }

  dispose() {
    for (const t of this.timers.values()) clearTimeout(t);
    if (this.decoration) this.decoration.dispose();
  }
}

function unitDimming(c) {
  if (!c.get('units.dim', true)) return undefined;
  let opacity = Number(c.get('units.opacity', 0.6));
  if (!(opacity >= 0.2 && opacity <= 1)) opacity = 0.6;
  // Dimmed, not smaller: a smaller font through CSS changes a character's
  // width without VS Code knowing, and moves the cursor (LN-1537).
  return vscode.window.createTextEditorDecorationType({ opacity: String(opacity) });
}

function todoMarking(c) {
  if (!c.get('todo.highlight', true)) return undefined;
  // A colour of the extension's own (package.json), which a theme or the
  // user's workbench.colorCustomizations can change.
  const colour = new vscode.ThemeColor('lane.todoForeground');
  return vscode.window.createTextEditorDecorationType({
    color: colour,
    fontWeight: 'bold',
    overviewRulerColor: colour,
    overviewRulerLane: vscode.OverviewRulerLane.Right,
  });
}

// ---------------------------------------------------------------- context ends

/** One level of indentation in `editor`: its tab size in spaces, or a tab. */
function indentUnit(editor) {
  const o = editor.options;
  return o.insertSpaces === false ? '\t' : ' '.repeat(Number(o.tabSize) || 4);
}

/**
 * When a `{` opens a context, write its body line, the jump its prefix
 * implies (LN-1658: `restart loop_x;` after `start loop_x if`, `leave
 * context_x;`, none for a for-each or an `on`) and its end (LN-1529),
 * and put the cursor on the body line:
 *
 *     start loop_x if a__flag {
 *         |
 *         restart loop_x;
 *     } end loop_x;
 */
function addContextEnd(event) {
  if (event.document.languageId !== LANE) return;
  if (!config().get('contexts.addEnd', true)) return;
  // Undo and redo replay edits; only typing adds an end (1 = undo, 2 = redo).
  if (event.reason === 1 || event.reason === 2) return;
  if (event.contentChanges.length !== 1) return;
  const change = event.contentChanges[0];
  if (change.rangeLength !== 0 || (change.text !== '{' && change.text !== '{}')) return;
  const editor = vscode.window.activeTextEditor;
  if (!editor || editor.document !== event.document) return;
  const doc = event.document;
  const at = change.range.start;
  const lineAt = (i) => doc.lineAt(i).text;
  // A context's end (LN-1529), or a function's or procedure's (LN-1653).
  const found =
    contextToClose(lineAt, doc.lineCount, at.line, at.character) ||
    routineToClose(lineAt, doc.lineCount, at.line, at.character);
  if (!found) return;
  const version = doc.version;
  // After this change has been applied everywhere, and only if nothing
  // else was typed meanwhile.
  setTimeout(() => {
    if (doc.version !== version || vscode.window.activeTextEditor !== editor) return;
    const body = found.indent + indentUnit(editor);
    const jump = found.jump && config().get('contexts.addJump', true) ? `${body}${found.jump}\n` : '';
    // Everything after the `{`: the `}` VS Code closed it with, if any,
    // and trailing spaces.
    const rest = new vscode.Range(at.translate(0, 1), doc.lineAt(at.line).range.end);
    const text = `\n${body}\n${jump}${found.indent}} ${contextEnd(found.name)}`;
    editor.edit((b) => b.replace(rest, text)).then((done) => {
      if (!done) return;
      const p = new vscode.Position(at.line + 1, body.length);
      editor.selection = new vscode.Selection(p, p);
    });
  }, 0);
}

// ---------------------------------------------------------------- Enter

/**
 * On Enter, a continued line two levels in from its statement's first line,
 * later ones at the same place, and the line after the statement back at
 * its first line's level (LN-1667, R117). VS Code runs it when
 * `editor.formatOnType` is on, which the extension turns on for Lane.
 */
const enterFormatter = {
  provideOnTypeFormattingEdits(doc, position, ch, options) {
    if (!config().get('indent.continuation', true)) return [];
    const unit = options.insertSpaces ? ' '.repeat(options.tabSize) : '\t';
    const found = enterIndent((i) => doc.lineAt(i).text, doc.lineCount, position.line, unit);
    if (!found) return [];
    const edits = [];
    const reindent = (line, indent) => {
      const l = doc.lineAt(line);
      const lead = l.firstNonWhitespaceCharacterIndex;
      if (l.text.slice(0, lead) !== indent) edits.push(vscode.TextEdit.replace(new vscode.Range(line, 0, line, lead), indent));
    };
    reindent(position.line, found.indent);
    if (found.closeIndent !== null) reindent(position.line + 1, found.closeIndent);
    return edits;
  },
};

// ---------------------------------------------------------------- names in holes

const COMPLETION_KIND = {
  variable: vscode.CompletionItemKind.Variable,
  parameter: vscode.CompletionItemKind.Variable,
  constant: vscode.CompletionItemKind.Constant,
  function: vscode.CompletionItemKind.Function,
};

/**
 * Inside a hole, the names declared above it in its routine, its
 * parameters, and the file's constants and functions, nearest first
 * (LN-1673). Elsewhere, and after a `.` (a field), nothing, so VS Code's
 * own word suggestions show.
 */
const holeNames = {
  provideCompletionItems(doc, position) {
    const text = doc.lineAt(position.line).text;
    if (holeAt(text, position.character) < 0) return undefined;
    const word = doc.getWordRangeAtPosition(position);
    const start = word ? word.start.character : position.character;
    if (text[start - 1] === '.') return undefined;
    return namesInScope((i) => doc.lineAt(i).text, doc.lineCount, position.line).map((n, i) => {
      const item = new vscode.CompletionItem(n.name, COMPLETION_KIND[n.kind]);
      item.detail = n.kind;
      item.sortText = String(i).padStart(5, '0');
      return item;
    });
  },
};

// ---------------------------------------------------------------- lane check

const SEVERITY = {
  Error: vscode.DiagnosticSeverity.Error,
  Warning: vscode.DiagnosticSeverity.Warning,
  Information: vscode.DiagnosticSeverity.Information,
  Hint: vscode.DiagnosticSeverity.Hint,
};

class Checker {
  constructor() {
    this.collection = vscode.languages.createDiagnosticCollection(LANE);
    this.running = new Map(); // document -> child process
    this.reported = new Map(); // document -> uris its last check reported on
    this.missing = false;
  }

  lanePath(doc) {
    return lanePathIn(vscode.workspace.getWorkspaceFolder(doc.uri));
  }

  check(doc) {
    if (doc.languageId !== LANE || doc.uri.scheme !== 'file' || doc.isUntitled) return;
    if (path.extname(doc.uri.fsPath) !== '.lane') return;
    if (!config().get('check.onSave', true) || this.missing) return;
    const key = doc.uri.toString();
    const old = this.running.get(key);
    if (old) old.kill();
    const dir = path.dirname(doc.uri.fsPath);
    const file = path.basename(doc.uri.fsPath);
    const lane = this.lanePath(doc);
    const child = childProcess.execFile(
      lane,
      ['check', '--format', 'json', file],
      { cwd: dir, timeout: CHECK_TIMEOUT_MS, maxBuffer: 16 * 1024 * 1024, windowsHide: true },
      (error, stdout, stderr) => {
        if (this.running.get(key) !== child) return; // a newer check replaced it
        this.running.delete(key);
        if (error && error.code === 'ENOENT') {
          this.missing = true;
          output.appendLine(`lane check: cannot run \`${lane}\`; set lane.path to the lane program`);
          vscode.window
            .showInformationMessage(
              `Lane: cannot run \`${lane}\` to check files on save. Set "lane.path" to the lane program, or turn off "lane.check.onSave".`,
              'Open Settings',
            )
            .then((pick) => {
              if (pick) vscode.commands.executeCommand('workbench.action.openSettings', 'lane.');
            });
          return;
        }
        if (error && error.killed) return;
        this.report(doc, dir, stdout, stderr);
      },
    );
    this.running.set(key, child);
  }

  report(doc, dir, stdout, stderr) {
    const key = doc.uri.toString();
    for (const uri of this.reported.get(key) || []) this.collection.delete(uri);
    const byFile = new Map();
    const add = (uri, d) => {
      const k = uri.toString();
      if (!byFile.has(k)) byFile.set(k, { uri, list: [] });
      byFile.get(k).list.push(d);
    };
    const found = parseCheck(stdout);
    if (found === null) {
      // The program couldn't be loaded (no bakery, a missing file, ...):
      // `lane check` says why on standard error, and that is an error.
      const why = (stderr || stdout || '').trim();
      if (why) {
        output.appendLine(why);
        const d = new vscode.Diagnostic(new vscode.Range(0, 0, 0, 1000), why, vscode.DiagnosticSeverity.Error);
        d.source = 'lane check';
        add(doc.uri, d);
      }
    } else {
      for (const f of found) {
        const uri = !f.file || f.file === path.basename(doc.uri.fsPath)
          ? doc.uri
          : vscode.Uri.file(path.resolve(dir, f.file));
        const range = new vscode.Range(f.startLine, f.startCol, f.endLine, f.endCol);
        const d = new vscode.Diagnostic(range, f.message, SEVERITY[f.severity]);
        d.source = 'lane check';
        if (f.code) d.code = f.code;
        add(uri, d);
      }
    }
    if (!byFile.has(key)) byFile.set(key, { uri: doc.uri, list: [] });
    for (const { uri, list } of byFile.values()) this.collection.set(uri, list);
    this.reported.set(key, [...byFile.values()].map((v) => v.uri));
  }

  forget(doc) {
    const key = doc.uri.toString();
    const child = this.running.get(key);
    if (child) child.kill();
    this.running.delete(key);
    for (const uri of this.reported.get(key) || []) this.collection.delete(uri);
    this.reported.delete(key);
  }

  dispose() {
    for (const child of this.running.values()) child.kill();
    this.collection.dispose();
  }
}

// ---------------------------------------------------------------- debugging

/** Starts `lane debug --dap` for each debugging session (LN-1584). */
class DebugAdapterFactory {
  createDebugAdapterDescriptor(session) {
    let folder = session.workspaceFolder;
    const program = session.configuration && session.configuration.program;
    if (!folder && program) folder = vscode.workspace.getWorkspaceFolder(vscode.Uri.file(program));
    return new vscode.DebugAdapterExecutable(lanePathIn(folder), ['debug', '--dap']);
  }
}

/** F5 with no launch.json debugs the open .lane file. */
class DebugConfigurations {
  provideDebugConfigurations() {
    return [
      {
        type: LANE,
        request: 'launch',
        name: 'Debug this Lane file',
        program: '${file}',
      },
    ];
  }

  resolveDebugConfiguration(folder, config) {
    const editor = vscode.window.activeTextEditor;
    const file = editor && editor.document.languageId === LANE ? editor.document.uri.fsPath : undefined;
    const resolved = debugConfiguration(config, file);
    if (!resolved) {
      vscode.window.showInformationMessage('Lane: open a .lane file to debug it, or name one as "program" in launch.json.');
      return undefined;
    }
    return resolved;
  }
}

/**
 * Step Back Into (LN-1620) and Step Back Out (LN-1642): DAP has one step
 * back, which `lane debug` makes go over a call (LN-1602), so going back
 * into one, and back out of the routine to its call, are requests of
 * Lane's own, `stepBackInto` and `stepBackOut`, sent from the debug
 * toolbar's buttons.
 */
async function stepBackRequest(request, title) {
  const target = stepBackIntoTarget(vscode.debug.activeStackItem, vscode.debug.activeDebugSession);
  if (!target) {
    vscode.window.showInformationMessage(`Lane: ${title} works while a Lane program is stopped in the debugger.`);
    return;
  }
  try {
    await target.session.customRequest(request, { threadId: target.threadId });
  } catch (e) {
    vscode.window.showErrorMessage(`Lane: ${title}: ${e && e.message ? e.message : e}`);
  }
}

/**
 * What a hover asks the debugger for (LN-1727): the whole path the word
 * under the mouse ends (`sample__probe.level__metres_q`, `x__count_i[first
 * + 2]`), where VS Code would send the word alone.
 */
const hoverExpressions = {
  provideEvaluatableExpression(document, position) {
    const text = document.lineAt(position.line).text;
    const found = expressionAt(text, position.character);
    if (!found) return undefined;
    const range = new vscode.Range(position.line, found[0], position.line, found[1]);
    return new vscode.EvaluatableExpression(range, text.slice(found[0], found[1]));
  },
};

const stepBackInto = () => stepBackRequest('stepBackInto', 'Step Back Into');
const stepBackOut = () => stepBackRequest('stepBackOut', 'Step Back Out');

// ---------------------------------------------------------------- activation

function activate(context) {
  output = vscode.window.createOutputChannel('Lane');
  const units = new LineMarks(unitDimming, unitRanges);
  const todos = new LineMarks(todoMarking, todoRanges);
  const marks = [units, todos];
  const checker = new Checker();
  for (const m of marks) {
    m.configure();
    m.refreshAll();
  }
  context.subscriptions.push(
    output,
    ...marks,
    checker,
    vscode.window.onDidChangeVisibleTextEditors(() => {
      for (const m of marks) m.refreshAll();
    }),
    vscode.window.onDidChangeTextEditorVisibleRanges((e) => {
      if (lengthOf(e.textEditor.document) <= WHOLE_DOCUMENT_CHARS) return;
      for (const m of marks) m.later(e.textEditor, 50);
    }),
    vscode.workspace.onDidChangeTextDocument((e) => {
      addContextEnd(e);
      for (const editor of vscode.window.visibleTextEditors) {
        if (editor.document !== e.document) continue;
        for (const m of marks) m.later(editor, 100);
      }
    }),
    vscode.languages.registerOnTypeFormattingEditProvider(LANE, enterFormatter, '\n'),
    vscode.languages.registerCompletionItemProvider(LANE, holeNames, '{'),
    vscode.languages.registerEvaluatableExpressionProvider(LANE, hoverExpressions),
    vscode.workspace.onDidSaveTextDocument((doc) => checker.check(doc)),
    vscode.workspace.onDidOpenTextDocument((doc) => {
      if (!doc.isDirty) checker.check(doc);
    }),
    vscode.workspace.onDidCloseTextDocument((doc) => checker.forget(doc)),
    vscode.debug.registerDebugAdapterDescriptorFactory(LANE, new DebugAdapterFactory()),
    vscode.debug.registerDebugConfigurationProvider(LANE, new DebugConfigurations()),
    vscode.debug.registerDebugConfigurationProvider(
      LANE,
      { provideDebugConfigurations: () => new DebugConfigurations().provideDebugConfigurations() },
      vscode.DebugConfigurationProviderTriggerKind.Dynamic,
    ),
    vscode.commands.registerCommand('lane.stepBackInto', stepBackInto),
    vscode.commands.registerCommand('lane.stepBackOut', stepBackOut),
    vscode.workspace.onDidChangeConfiguration((e) => {
      if (e.affectsConfiguration('lane.units')) {
        units.configure();
        units.refreshAll();
      }
      if (e.affectsConfiguration('lane.todo')) {
        todos.configure();
        todos.refreshAll();
      }
      if (e.affectsConfiguration('lane.path') || e.affectsConfiguration('lane.check')) {
        checker.missing = false;
      }
    }),
  );
  for (const doc of vscode.workspace.textDocuments) {
    if (!doc.isDirty) checker.check(doc);
  }
}

function deactivate() {}

module.exports = { activate, deactivate };
