// The Lane extension's code: the unit part of a name dimmed
// (LN-1535), a context's end line added when its `{` is typed (LN-1529),
// `lane check` on save, its warnings as warnings, never as errors
// (LN-1518), the `lane` debug type, which starts `lane debug --dap`
// (LN-1584), and its Step Back Into button (LN-1620). Colouring is the grammar's (syntaxes/lane.tmLanguage.json).
// Plain JavaScript with no dependencies, so the folder installs as it is.
'use strict';

const vscode = require('vscode');
const childProcess = require('child_process');
const path = require('path');
const { unitRanges, contextToClose, contextEnd, parseCheck, debugConfiguration, stepBackIntoTarget } = require('./lane-text');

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

// ---------------------------------------------------------------- units

class UnitSizer {
  constructor() {
    this.decoration = undefined;
    this.timers = new Map();
  }

  /** (Re)create the decoration from the settings; none when turned off. */
  configure() {
    if (this.decoration) this.decoration.dispose();
    this.decoration = undefined;
    const c = config();
    if (!c.get('units.dim', true)) return;
    let opacity = Number(c.get('units.opacity', 0.6));
    if (!(opacity >= 0.2 && opacity <= 1)) opacity = 0.6;
    // Dimmed, not smaller: a smaller font through CSS changes a character's
    // width without VS Code knowing, and moves the cursor (LN-1537).
    this.decoration = vscode.window.createTextEditorDecorationType({
      opacity: String(opacity),
    });
  }

  refresh(editor) {
    if (!editor || editor.document.languageId !== LANE) return;
    if (!this.decoration) return;
    const doc = editor.document;
    const ranges = [];
    if (lengthOf(doc) <= WHOLE_DOCUMENT_CHARS) {
      for (const [a, b] of unitRanges(doc.getText())) {
        ranges.push(new vscode.Range(doc.positionAt(a), doc.positionAt(b)));
      }
    } else {
      for (const visible of editor.visibleRanges) {
        const first = Math.max(0, visible.start.line - SCREEN_MARGIN_LINES);
        const last = Math.min(doc.lineCount - 1, visible.end.line + SCREEN_MARGIN_LINES);
        for (let line = first; line <= last; line++) {
          for (const [a, b] of unitRanges(doc.lineAt(line).text)) {
            ranges.push(new vscode.Range(line, a, line, b));
          }
        }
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

// ---------------------------------------------------------------- context ends

/** Add `} end loop_x;` (or its missing ` end loop_x;`) when a `{` opens a context. */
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
  const found = contextToClose((i) => doc.lineAt(i).text, doc.lineCount, at.line, at.character);
  if (!found) return;
  const version = doc.version;
  const closed = doc.lineAt(at.line).text[at.character + 1] === '}';
  // After this change has been applied everywhere, and only if nothing
  // else was typed meanwhile.
  setTimeout(() => {
    if (doc.version !== version || vscode.window.activeTextEditor !== editor) return;
    if (closed) {
      // `{|}` becomes `{|} end loop_x;`; Enter then puts the end on its own line.
      editor.edit((b) => b.insert(at.translate(0, 2), ` ${contextEnd(found.name)}`));
    } else {
      editor.insertSnippet(new vscode.SnippetString(`$0} ${contextEnd(found.name)}`), at.translate(0, 1));
    }
  }, 0);
}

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
 * Step Back Into (LN-1620): DAP has one step back, which `lane debug`
 * makes go over a call (LN-1602), so going back into one is a request of
 * Lane's own, `stepBackInto`, sent from the debug toolbar's button.
 */
async function stepBackInto() {
  const target = stepBackIntoTarget(vscode.debug.activeStackItem, vscode.debug.activeDebugSession);
  if (!target) {
    vscode.window.showInformationMessage('Lane: Step Back Into works while a Lane program is stopped in the debugger.');
    return;
  }
  try {
    await target.session.customRequest('stepBackInto', { threadId: target.threadId });
  } catch (e) {
    vscode.window.showErrorMessage(`Lane: Step Back Into: ${e && e.message ? e.message : e}`);
  }
}

// ---------------------------------------------------------------- activation

function activate(context) {
  output = vscode.window.createOutputChannel('Lane');
  const sizer = new UnitSizer();
  const checker = new Checker();
  sizer.configure();
  sizer.refreshAll();
  context.subscriptions.push(
    output,
    sizer,
    checker,
    vscode.window.onDidChangeVisibleTextEditors(() => sizer.refreshAll()),
    vscode.window.onDidChangeTextEditorVisibleRanges((e) => {
      if (lengthOf(e.textEditor.document) > WHOLE_DOCUMENT_CHARS) sizer.later(e.textEditor, 50);
    }),
    vscode.workspace.onDidChangeTextDocument((e) => {
      addContextEnd(e);
      for (const editor of vscode.window.visibleTextEditors) {
        if (editor.document === e.document) sizer.later(editor, 100);
      }
    }),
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
    vscode.workspace.onDidChangeConfiguration((e) => {
      if (e.affectsConfiguration('lane.units')) {
        sizer.configure();
        sizer.refreshAll();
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
