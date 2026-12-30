// Tries the extension's text helpers with plain Node, no VS Code needed:
//   node editors/vscode/test/lane-text.test.js
'use strict';

const assert = require('assert');
const {
  unitRanges,
  contextToClose,
  routineToClose,
  contextEnd,
  parseCheck,
  debugConfiguration,
  stepBackIntoTarget,
  todoRanges,
  enterIndent,
  holeAt,
  namesInScope,
  expressionAt,
} = require('../lane-text');

let passed = 0;
function test(name, body) {
  try {
    body();
    passed++;
  } catch (e) {
    console.error(`FAIL ${name}\n${e.message}`);
    process.exitCode = 1;
  }
}

const parts = (text) => unitRanges(text).map(([a, b]) => text.slice(a, b));

test('unit parts of every name form', () => {
  assert.deepStrictEqual(parts('distance__metres_i := MAX__COUNT_I + 5__metres_i;'), [
    '__metres_i',
    '__COUNT_I',
    '__metres_i',
  ]);
  assert.deepStrictEqual(parts('best__position_i_n found__flag_n todo__count_i_queue'), [
    '__position_i_n',
    '__flag_n',
    '__count_i_queue',
  ]);
  assert.deepStrictEqual(parts('x := 1_000__count_i + 2.5__volts_q + 6.022e+23__count_f;'), [
    '__count_i',
    '__volts_q',
    '__count_f',
  ]);
  assert.deepStrictEqual(parts('max_seen__count_i digit_value__count_i(x) OK__COLOURS_STATUS'), [
    '__count_i',
    '__count_i',
    '__COLOURS_STATUS',
  ]);
  assert.deepStrictEqual(parts('"{here__point.x__count_i}"'), ['__point', '__count_i']);
});

test('a unit part from the moment its `__` is typed (LN-1666)', () => {
  assert.deepStrictEqual(parts('speed__ := 5__ + MAX__;'), ['__', '__', '__']);
  assert.deepStrictEqual(parts('x := 5__count + total__('), ['__count', '__']);
});

test('no unit part in names without one', () => {
  assert.deepStrictEqual(parts('start loop_walk for x in y { } end loop_walk'), []);
  assert.deepStrictEqual(parts('record wheel_state { write_output(x); __init__ 12_ }'), []);
});

function lines(text) {
  const all = text.split('\n');
  return [(i) => all[i], all.length];
}

function close(text) {
  const [at, count] = lines(text);
  for (let i = 0; i < count; i++) {
    const col = at(i).indexOf('{|');
    if (col >= 0) {
      const all = text.replace('{|', '{').split('\n');
      return contextToClose((k) => all[k], all.length, i, col);
    }
  }
  throw new Error('no {| in the text');
}

test('a context opened at the end of a block gets its end', () => {
  assert.deepStrictEqual(close('procedure p(void) {\n    start loop_walk for c__character in t__text {|}\n    return;\n} end p;'), {
    name: 'loop_walk',
    indent: '    ',
    jump: null,
  });
  assert.deepStrictEqual(close('    start context_kind if x__flag {|'), {
    name: 'context_kind',
    indent: '    ',
    jump: 'leave context_kind;',
  });
  assert.deepStrictEqual(close('start context_number on N__COUNT_I_N {|}'), { name: 'context_number', indent: '', jump: null });
});

test('a long condition on the lines above', () => {
  assert.deepStrictEqual(
    close('    start loop_scan if (a__count_i > 0)\n            and (b__count_i > 0) {|}\n    return;'),
    { name: 'loop_scan', indent: '    ', jump: 'restart loop_scan;' },
  );
});

test('the jump a context\'s prefix implies (LN-1658)', () => {
  const jump = (t) => close(t).jump;
  assert.strictEqual(jump('    start loop_top_right if row__count_i > 0 {|}'), 'restart loop_top_right;');
  assert.strictEqual(jump('    start loop_mine {|}'), 'restart loop_mine;');
  assert.strictEqual(jump('    start context_x {|}'), 'leave context_x;');
  assert.strictEqual(jump('    start context_x if a__flag {|}'), 'leave context_x;');
  // A for-each goes on by itself; an `on`'s body is its arms.
  assert.strictEqual(jump('    start loop_walk for c__character in t__text {|}'), null);
  assert.strictEqual(jump('    start context_key on LENGTH__COUNT_I_N {|}'), null);
});

test('never twice: an end already there', () => {
  assert.strictEqual(close('    start loop_walk for c__character in t__text {|}\n        restart loop_walk;\n    } end loop_walk'), null);
  assert.strictEqual(close('    start context_kind if x__flag {|}\n        leave context_kind;\n    } else {\n        leave context_kind;\n    } end context_kind'), null);
  assert.strictEqual(close('    start loop_walk for c__character in t__text {|} end loop_walk'), null);
});

test('the end added takes its `;` (LN-1515)', () => {
  assert.strictEqual(contextEnd('loop_walk'), 'end loop_walk;');
  assert.strictEqual(close('    start loop_walk for c__character in t__text {|}\n        restart loop_walk;\n    } end loop_walk;'), null);
});

test('not for other braces', () => {
  assert.strictEqual(close('    } else {|}'), null);
  assert.strictEqual(close('function f__count_i(void) range 0 .. 1__count_i {|}'), null);
  assert.strictEqual(close('    variable here__point := point {|}'), null);
  assert.strictEqual(close('    // start loop_x {|}'), null);
  assert.strictEqual(close('    write_output("start loop_x {|}");'), null);
  assert.strictEqual(close('    x := 1;\n    {|}'), null);
  assert.strictEqual(close('    start context_x {\n        a := 1;\n        b := c {|}'), null);
  assert.strictEqual(close('    start loop_x for c in t {|} a'), null);
});

test('lane check JSON: severities, positions, help', () => {
  const out = JSON.stringify({
    diagnostics: [
      { code: 'L0911', severity: 'error', message: 'bad', file: 'a.lane', line: 39, column: 18, end_line: 39, end_column: 49, help: 'do this' },
      { code: 'L0918', severity: 'warning', message: 'reads one item', file: 'a.lane', line: 3, column: 5, end_line: 3, end_column: 5, help: null },
      { code: 'L1466', severity: 'error', message: 'whole file', file: 'a.lane', line: 0, column: 0, end_line: 0, end_column: 0, help: null },
    ],
  });
  const [e, w, f] = parseCheck(out);
  assert.deepStrictEqual(e, { file: 'a.lane', severity: 'Error', code: 'L0911', message: 'bad\nhelp: do this', startLine: 38, startCol: 17, endLine: 38, endCol: 48 });
  assert.strictEqual(w.severity, 'Warning');
  assert.deepStrictEqual([w.startLine, w.startCol, w.endLine, w.endCol], [2, 4, 2, 5]);
  assert.deepStrictEqual([f.startLine, f.startCol, f.endLine, f.endCol], [0, 0, 0, 1000]);
  assert.strictEqual(parseCheck('cannot read'), null);
  assert.deepStrictEqual(parseCheck('{"diagnostics":[]}'), []);
});

test('F5 with no launch.json debugs the open Lane file', () => {
  assert.deepStrictEqual(debugConfiguration({}, '/w/day01.lane'), {
    type: 'lane',
    request: 'launch',
    name: 'Debug this Lane file',
    program: '/w/day01.lane',
  });
  assert.strictEqual(debugConfiguration({}, '/w/notes.md'), undefined);
  assert.strictEqual(debugConfiguration({}, undefined), undefined);
  // A launch.json entry keeps what it says, and gets the open file only
  // when it names no program.
  const own = { type: 'lane', request: 'launch', name: 'day 4', program: '${workspaceFolder}/day04.lane', main: 'solve' };
  assert.deepStrictEqual(debugConfiguration(own, '/w/other.lane'), own);
  assert.strictEqual(debugConfiguration({ type: 'lane', request: 'launch', name: 'x' }, '/w/a.LANE').program, '/w/a.LANE');
  assert.strictEqual(debugConfiguration({ type: 'lane', request: 'launch', name: 'x' }, undefined), undefined);
});

test('Step Back Into goes to the focused Lane session and thread', () => {
  const lane = { id: 's1', type: 'lane' };
  // The focused thread or stack frame names the thread.
  assert.deepStrictEqual(stepBackIntoTarget({ session: lane, threadId: 3 }, lane), { session: lane, threadId: 3 });
  assert.deepStrictEqual(stepBackIntoTarget({ session: lane, threadId: 1, frameId: 7 }, lane), { session: lane, threadId: 1 });
  // Nothing focused (or VS Code before 1.90, with no activeStackItem), or
  // a focus in another session: the VM's one thread.
  assert.deepStrictEqual(stepBackIntoTarget(undefined, lane), { session: lane, threadId: 1 });
  assert.deepStrictEqual(stepBackIntoTarget({ session: { id: 's2', type: 'lane' }, threadId: 5 }, lane), { session: lane, threadId: 1 });
  // No session, or one that isn't Lane's: nothing to send.
  assert.strictEqual(stepBackIntoTarget(undefined, undefined), undefined);
  assert.strictEqual(stepBackIntoTarget({ session: { id: 'p', type: 'python' }, threadId: 1 }, { id: 'p', type: 'python' }), undefined);
});

test('TODO, FIXME and XXX in comments only (LN-1669)', () => {
  const marks = (t) => todoRanges(t).map(([a, b]) => t.slice(a, b));
  assert.deepStrictEqual(marks('x := 1; // TODO: FIXME later, XXX'), ['TODO', 'FIXME', 'XXX']);
  assert.deepStrictEqual(marks('/// TODO document'), ['TODO']);
  assert.deepStrictEqual(marks('write_output("TODO // not a comment"); x := TODO__count_i;'), []);
  assert.deepStrictEqual(marks('write_output("a // b"); // TODOS, but TODO'), ['TODO']);
});

// Enter at the end of the line before `|`: the indentation the new line
// gets, or [it, the `}` line's below] when that moves too.
function enter(text, unit = '    ') {
  const all = text.split('\n');
  const line = all.findIndex((l) => l.includes('|'));
  all[line] = all[line].replace('|', '');
  const r = enterIndent((k) => all[k], all.length, line, unit);
  return r && (r.closeIndent === null ? r.indent : [r.indent, r.closeIndent]);
}

test('Enter in an unfinished statement indents twice (LN-1667, R117)', () => {
  assert.strictEqual(enter('    constant EXAMPLE__TEXT :=\n|'), '            ');
  assert.strictEqual(enter('    x__count_i := total__count_i(a__count_i,\n|'), '            ');
  // Later continuation lines stay where the first went.
  assert.strictEqual(enter('    x__count_i := total__count_i(a__count_i,\n            b__count_i,\n|'), '            ');
  assert.strictEqual(enter('    x__count_i := a__count_i\n            + b__count_i // why\n|'), '            ');
  assert.strictEqual(enter('    start loop_scan if (a__count_i > 0)\n|'), '            ');
  // A tab for a level when the file is indented with tabs.
  assert.strictEqual(enter('\tx__count_i := a__count_i\n|', '\t'), '\t\t\t');
});

test('Enter after a statement goes back to its level (LN-1667)', () => {
  assert.strictEqual(enter('    x__count_i := a__count_i\n            + b__count_i;\n|'), '    ');
  assert.strictEqual(enter('    constant T__TEXT :=\n            "a\\n"\n            "b; {c__count_i}\\n";\n|'), '    ');
  assert.strictEqual(enter('    x__count_i := 1__count_i;\n|'), '    ');
  // After a long condition's `{`: the body one level in from `start`, and
  // the `}` below back at `start`'s level.
  assert.deepStrictEqual(enter('    start loop_scan if (a__count_i > 0)\n            and (b__count_i > 0) {\n|\n            } end loop_scan;'), [
    '        ',
    '    ',
  ]);
  assert.strictEqual(enter('procedure p(void) {\n|'), '    ');
  assert.strictEqual(enter('    constant X__count_i[3__count_i] := {\n        1__count_i,\n        2__count_i,\n    };\n|'), '    ');
});

test('Enter leaves lists, blocks, comments and proof lines alone', () => {
  assert.strictEqual(enter('    constant X__count_i[3__count_i] := {\n        1__count_i,\n|'), null);
  assert.strictEqual(enter('record point {\n    x__count_i,\n|'), null);
  assert.strictEqual(enter('        leave context_x;\n    }\n|'), null);
  assert.strictEqual(enter('    // a comment that goes on\n|'), null);
  assert.strictEqual(enter('    x := 1; // note\n// |'), null);
  assert.strictEqual(enter('-- requires a__count_i > 0\n|'), null);
  assert.strictEqual(enter('|'), null);
});

test('holes: inside one or not (LN-1673)', () => {
  const at = (t) => holeAt(t.replace('|', ''), t.indexOf('|'));
  assert.strictEqual(at('write_output("a {|}");'), 16);
  assert.strictEqual(at('write_output("a {x__co|unt_i}");'), 16);
  assert.strictEqual(at('write_output("a {x__count_i} |");'), -1);
  assert.strictEqual(at('write_output("a {{|");'), -1);
  assert.strictEqual(at('x := {|}'), -1);
  assert.strictEqual(at('// "a {|}"'), -1);
  assert.strictEqual(at('write_output("a \\" {|}");'), 19);
});

function closeRoutine(text) {
  const all = text.replace('{|', '{').split('\n');
  const i = text.split('\n').findIndex((l) => l.includes('{|'));
  return routineToClose((k) => all[k], all.length, i, text.split('\n')[i].indexOf('{|'));
}

test('a routine opened gets its end (LN-1653)', () => {
  assert.deepStrictEqual(closeRoutine('procedure solve(input__text) {|}'), { name: 'solve', indent: '', jump: null });
  assert.deepStrictEqual(closeRoutine('function twice__count_i(x__count_i range 0 .. 9__count_i) range 0 .. 18__count_i {|}'), {
    name: 'twice__count_i',
    indent: '',
    jump: null,
  });
  // A long signature and its proof lines.
  assert.deepStrictEqual(
    closeRoutine('function half__count_i(x__count_i range 0 .. 9__count_i)\n        range 0 .. 4__count_i\n-- requires x__count_i > 0;\n-- ensures half__count_i <= x__count_i;\n{|}'),
    { name: 'half__count_i', indent: '', jump: null },
  );
  // Before another routine, which isn't this one's end.
  assert.deepStrictEqual(closeRoutine('procedure a(void) {|}\n\nprocedure b(void) {\n    return;\n} end b;').name, 'a');
});

test('a routine\'s end is never added twice, nor for other braces', () => {
  assert.strictEqual(closeRoutine('procedure solve(void) {|}\n    return;\n} end solve;'), null);
  assert.strictEqual(closeRoutine('procedure solve(void) {|} end solve;'), null);
  assert.strictEqual(closeRoutine('    start context_x {|}'), null);
  assert.strictEqual(closeRoutine('    variable here__point := point {|}'), null);
  assert.strictEqual(closeRoutine('procedure p(void) {\n    start context_x {|}'), null);
  assert.strictEqual(closeRoutine('// function f__count_i(void) {|}'), null);
});

test('the names a hole can use (LN-1673)', () => {
  const text = [
    'constant LIMIT__COUNT_I := 10__count_i;',
    'function twice__count_i(x__count_i) {',
    '    return x__count_i * 2__count_i;',
    '} end twice__count_i;',
    'procedure solve(input__text,',
    '        rows__count_i) {',
    '    variable total__count_i := 0__count_i;',
    '    start loop_walk for c__character in input__text {',
    '        constant SEEN__COUNT_I := 1__count_i; // constant NOT__THIS',
    '        write_output("{|}");',
    '        constant LATER__COUNT_I := 2__count_i;',
    '    } end loop_walk;',
    '} end solve;',
    'constant BELOW__COUNT_I := 3__count_i;',
  ];
  const line = text.findIndex((l) => l.includes('|'));
  const got = namesInScope((k) => text[k], text.length, line).map((n) => `${n.kind} ${n.name}`);
  assert.deepStrictEqual(got, [
    'constant SEEN__COUNT_I',
    'variable c__character',
    'variable total__count_i',
    'parameter input__text',
    'parameter rows__count_i',
    'constant LIMIT__COUNT_I',
    'function twice__count_i',
    'constant BELOW__COUNT_I',
  ]);
  // In another routine, its own parameter; outside any, the file's names.
  assert.deepStrictEqual(namesInScope((k) => text[k], text.length, 2).map((n) => n.name), [
    'x__count_i',
    'LIMIT__COUNT_I',
    'twice__count_i',
    'BELOW__COUNT_I',
  ]);
  assert.deepStrictEqual(namesInScope((k) => text[k], text.length, 13).map((n) => n.name), [
    'LIMIT__COUNT_I',
    'twice__count_i',
    'BELOW__COUNT_I',
  ]);
});

const languageConfiguration = JSON.parse(require('fs').readFileSync(require('path').join(__dirname, '..', 'language-configuration.json'), 'utf8'));

// What VS Code appends on Enter with `before` left of the cursor and
// `after` right of it, by the first onEnterRule that matches.
function onEnter(before, after = '') {
  for (const r of languageConfiguration.onEnterRules) {
    if (!new RegExp(r.beforeText).test(before)) continue;
    if (r.afterText && !new RegExp(r.afterText).test(after)) continue;
    return r.action.appendText;
  }
  return undefined;
}

test('Enter continues a comment as C++, Rust and Go do, and a doc comment (LN-1668)', () => {
  // `//`: when text follows the cursor, as VS Code's own rule.
  assert.strictEqual(onEnter('    // split this ', 'comment'), '// ');
  assert.strictEqual(onEnter('    x := 1; // note ', 'more'), '// ');
  assert.strictEqual(onEnter('    // the end of a comment', ''), undefined);
  // `///`: always while it has text, so an empty `///` line ends it.
  assert.strictEqual(onEnter('/// Gives the total', ''), '/// ');
  assert.strictEqual(onEnter('    ///', ''), undefined);
  assert.strictEqual(onEnter('///', 'text'), '/// ');
  assert.strictEqual(onEnter('    x := 1;', ''), undefined);
});

test('editing settings: `{` closes before a quote, braces are not coloured (LN-1670, LN-1671)', () => {
  assert.ok(languageConfiguration.autoCloseBefore.includes('"'));
  for (const c of ';:.,=}])> \n\t') assert.ok(languageConfiguration.autoCloseBefore.includes(c), JSON.stringify(c));
  assert.deepStrictEqual(languageConfiguration.colorizedBracketPairs, [
    ['(', ')'],
    ['[', ']'],
  ]);
  const pkg = JSON.parse(require('fs').readFileSync(require('path').join(__dirname, '..', 'package.json'), 'utf8'));
  const lane = pkg.contributes.configurationDefaults['[lane]'];
  assert.strictEqual(lane['files.trimTrailingWhitespace'], true); // LN-1674
  assert.strictEqual(lane['editor.formatOnType'], true); // LN-1667
});

test('Step Back Out: a toolbar button after Step Back Into, and the launch fields (LN-1642, LN-1595, LN-1603)', () => {
  const pkg = JSON.parse(require('fs').readFileSync(require('path').join(__dirname, '..', 'package.json'), 'utf8'));
  const stopped = "debugType == 'lane' && debugState == 'stopped'";
  const command = (id) => pkg.contributes.commands.find((c) => c.command === id);
  assert.strictEqual(command('lane.stepBackInto').icon, '$(sign-in)');
  const out = command('lane.stepBackOut');
  assert.deepStrictEqual([out.title, out.category, out.icon, out.enablement], ['Step Back Out', 'Lane', '$(sign-out)', stopped]);
  const toolbar = pkg.contributes.menus['debug/toolBar'];
  const into = toolbar.find((m) => m.command === 'lane.stepBackInto');
  const outButton = toolbar.find((m) => m.command === 'lane.stepBackOut');
  assert.deepStrictEqual([into.group, outButton.group], ['navigation@51', 'navigation@52']);
  assert.strictEqual(outButton.when, into.when);
  assert.ok(pkg.contributes.menus.commandPalette.some((m) => m.command === 'lane.stepBackOut' && m.when === stopped));
  assert.ok(pkg.activationEvents.includes('onCommand:lane.stepBackOut'));
  // The launch fields `lane debug --dap` reads besides the program.
  const fields = pkg.contributes.debuggers[0].configurationAttributes.launch.properties;
  for (const f of ['main', 'args', 'input', 'stopOnEntry', 'target', 'keepChecks', 'auditChecks', 'stepBackMemory']) {
    assert.ok(fields[f] && fields[f].description, f);
  }
  assert.deepStrictEqual([fields.keepChecks.type, fields.auditChecks.type, fields.stepBackMemory.type], ['boolean', 'boolean', 'integer']);
  assert.strictEqual(fields.stepBackMemory.default, 256);
});

/** What a hover at the `|` of `marked` asks the debugger for, or null. */
function hovered(marked) {
  const col = marked.indexOf('|');
  const text = marked.replace('|', '');
  const found = expressionAt(text, col);
  return found && text.slice(found[0], found[1]);
}

test('a hover takes the whole path the word under the mouse ends (LN-1727)', () => {
  const line = '    total__metres_q := sample__probe.level__metres_q + grid__count_i[first + 2__count_i].x__count_i;';
  const at = (word, k = 0) => {
    const col = line.indexOf(word) + k;
    return hovered(line.slice(0, col) + '|' + line.slice(col));
  };
  assert.strictEqual(at('total__metres_q'), 'total__metres_q');
  assert.strictEqual(at('level__metres_q', 3), 'sample__probe.level__metres_q');
  assert.strictEqual(at('sample__probe', 2), 'sample__probe');
  assert.strictEqual(at('.x__count_i', 1), 'grid__count_i[first + 2__count_i].x__count_i');
  // On the `]`, the element; on a name in the index, that name.
  assert.strictEqual(at('].x__count_i'), 'grid__count_i[first + 2__count_i]');
  assert.strictEqual(at('first'), 'first');
  // A number, a dot or an operator: VS Code's word, or nothing.
  assert.strictEqual(at('2__count_i'), null);
  assert.strictEqual(at('.level__metres_q'), null);
  assert.strictEqual(at('+ grid'), null);
  assert.strictEqual(hovered('    a__count_i[first][f|irst + 1__count_i]'), 'first');
  assert.strictEqual(hovered('    a__count_i[first][first + 1__count_i|]'), 'a__count_i[first][first + 1__count_i]');
  assert.strictEqual(hovered('    rows__row[last].cells__count_i[first].v|alue__count_i'), 'rows__row[last].cells__count_i[first].value__count_i');
});

test('a hover takes a method with no arguments, a hole, and nothing in a literal or a comment (LN-1727)', () => {
  assert.strictEqual(hovered('    n__count_i := line__text.us|ed();'), 'line__text.used()');
  assert.strictEqual(hovered('    n__count_i := li|ne__text.used();'), 'line__text');
  assert.strictEqual(hovered('    x__count_i := twice__count_i(he|re__point.x__count_i);'), 'here__point');
  assert.strictEqual(hovered('    write_output("at {here__point.x|__count_i} now");'), 'here__point.x__count_i');
  assert.strictEqual(hovered('    write_output("at here__point.x|__count_i now");'), null);
  assert.strictEqual(hovered('    x__count_i := 1__count_i; // see a__probe.le|vel'), null);
  assert.strictEqual(hovered('    x__count_i := { 1__count_i, 2__count_i |};'), null);
  assert.strictEqual(hovered('    x__count_i := [1__count_i|];'), null);
});

console.log(`${passed} test(s) passed`);
