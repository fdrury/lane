// Tries the extension's text helpers with plain Node, no VS Code needed:
//   node editors/vscode/test/lane-text.test.js
'use strict';

const assert = require('assert');
const { unitRanges, contextToClose, contextEnd, parseCheck, debugConfiguration, stepBackIntoTarget } = require('../lane-text');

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
  assert.deepStrictEqual(close('procedure p(void) {\n    start loop_walk for c__character in t__text {|}\n    return;\n}'), {
    name: 'loop_walk',
    indent: '    ',
  });
  assert.deepStrictEqual(close('    start context_kind if x__flag {|'), { name: 'context_kind', indent: '    ' });
  assert.deepStrictEqual(close('start context_number on N__COUNT_I_N {|}'), { name: 'context_number', indent: '' });
});

test('a long condition on the lines above', () => {
  assert.deepStrictEqual(
    close('    start loop_scan if (a__count_i > 0)\n            and (b__count_i > 0) {|}\n    return;'),
    { name: 'loop_scan', indent: '    ' },
  );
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

console.log(`${passed} test(s) passed`);
