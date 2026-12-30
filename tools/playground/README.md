# Lane playground

A static page that runs stage 0 in the browser. Stage 0 builds for
`wasm32-wasip1` as it is (the standard library's WASI port, nothing
else), so `lane.wasm` is the whole compiler: **Run** runs a program on
Lane's VM (`lane run`), **Check** checks it (`lane check`), and **Build
and run** compiles it with `lane build --target wasi-wasm32`
(`language/stage0/src/wasm/`) and runs the module that writes. Nothing
leaves the page, and nothing is fetched from anywhere but this folder.

| File | Role |
|------|------|
| `index.html` | The page: an editor, the buttons, the output |
| `wasi.js` | A WASI preview 1 host, with files in memory (one folder, `.`), for `lane.wasm` and the modules it writes |
| `test.mjs` | The host checked under Node: run, build, run the module, and an error |

## Build and serve

`lane.wasm` is built, not committed (`.gitignore`):

```text
rustup target add wasm32-wasip1
cd language/stage0
RUSTFLAGS="-C link-arg=-zstack-size=67108864" cargo build --release --target wasm32-wasip1
cp target/wasm32-wasip1/release/lane.wasm ../../tools/playground/
cd ../../tools/playground
node test.mjs
py -3 -m http.server 8000
```

then open `http://localhost:8000/`. A browser won't fetch `lane.wasm`
from a page opened as a file, so it needs the small server.

The stack: natively, stage 0 runs its passes on a thread with 64 MiB of
stack (`COMPILER_STACK` in `main.rs`, for deeply nested source). WASI
has no threads, so under it `main` runs the command on the module's own
stack, and the link argument above gives it the same 64 MiB.

## What it can't do

- Standard input is empty, and there are no arguments beyond the
  command's, so a program that reads them sees none.
- The files are the one program (`program.lane`) and what a run writes;
  there is no project folder, so `use` of another module and recipes
  can't be found.
- `lane.wasm` is about 8 MB; compiling it takes the browser a moment
  the first time.
