// Check the playground's WASI host under Node, as the page uses it:
// `lane.wasm` runs a program on the VM, then builds it for
// `wasi-wasm32`, and the module it writes runs too.
//
//   node tools/playground/test.mjs [path/to/lane.wasm]

import { readFile } from 'node:fs/promises';
import { run } from './wasi.js';

const lanePath = process.argv[2] ?? new URL('./lane.wasm', import.meta.url);
const lane = await WebAssembly.compile(await readFile(lanePath));

const program = `procedure main(void) {
    variable total__count_i range 0 .. 1_000__count_i := 0;
    start loop_sum if loop_sum.restarts() < 10__count_i {
        total__count_i := total__count_i + loop_sum.restarts();
        restart loop_sum;
    } end loop_sum;
    write_output("total {total__count_i}\\n");
    return;
} end main;
`;

let failed = 0;
const expect = (what, got, want) => {
  if (got !== want) {
    failed += 1;
    console.log(`FAIL ${what}: got ${JSON.stringify(got)}, want ${JSON.stringify(want)}`);
  } else {
    console.log(`ok   ${what}`);
  }
};

const files = new Map([['program.lane', new TextEncoder().encode(program)]]);
const vm = await run(lane, ['lane', 'run', 'program.lane', '--main', 'main'], files);
expect('lane run: output', vm.stdout, 'total 45\n');
expect('lane run: status', vm.code, 0);

const built = await run(
  lane,
  ['lane', 'build', 'program.lane', '--main', 'main', '--target', 'wasi-wasm32'],
  files,
);
expect('lane build: status', built.code, 0);
expect('lane build: wrote program.wasm', files.has('program.wasm'), true);
if (files.has('program.wasm')) {
  const module = await WebAssembly.compile(files.get('program.wasm'));
  const ran = await run(module, ['program.wasm'], new Map());
  expect('the module: output', ran.stdout, 'total 45\n');
  expect('the module: status', ran.code, 0);
}

const broken = new Map([['program.lane', new TextEncoder().encode('procedure main(void) {\n    return\n} end main;\n')]]);
const error = await run(lane, ['lane', 'check', 'program.lane'], broken);
expect('lane check: an error is reported', error.stderr.includes('error['), true);
expect('lane check: status 65', error.code, 65);

process.exit(failed === 0 ? 0 : 1);
