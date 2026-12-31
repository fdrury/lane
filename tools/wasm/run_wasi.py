"""Run a WebAssembly module that `lane build --target wasi-wasm32` wrote,
under wasmtime's WASI preview 1, as a native executable runs.

    py -3 tools/wasm/run_wasi.py [--dir <folder>] [--stack <bytes>] program.wasm [arguments...]

The module's folder (or `--dir`'s) is the current folder (preopened as
`.`), standard input, output and error are the process's own, and the
exit status is the program's. `--stack` is the most call stack the
module may use (wasmtime's `max_wasm_stack`; `lane run --target` passes
the target's, LN-2034). wasmtime validates the whole module when it compiles it, so a
module that isn't valid WebAssembly fails here (exit status 125, with
wasmtime's reason), never runs wrongly.

    py -3 tools/wasm/run_wasi.py --batch jobs.txt

runs many modules in one process (the tests use it): each line of
`jobs.txt` is a module's path, then its arguments, separated by tabs.
Module `x.wasm` writes its standard output to `x.wasm.out`, its standard
error to `x.wasm.err` and its exit status to `x.wasm.status`; standard
input is empty. A module still running after `LANE_WASM_TIMEOUT` seconds
(120 by default) is stopped, as a trap (status 134), so a module that
never ends fails its test instead of holding it up.

Needs wasmtime's Python bindings (`py -3 -m pip install --user wasmtime`);
without them it exits with status 127 and says so.
"""

import os
import sys


def run(wasmtime, engine, linker, path, args, files=None, timeout=None, folder=None):
    """Run one module; its exit status."""

    def log(text):
        if files is None:
            print(text, file=sys.stderr)
        else:
            with open(files[1], "a", encoding="utf-8") as f:
                print(text, file=f)

    try:
        module = wasmtime.Module.from_file(engine, path)
    except Exception as e:  # not valid WebAssembly
        log(f"run_wasi.py: invalid module {path}: {e}")
        return 125
    store = wasmtime.Store(engine)
    timer = None
    if timeout is not None:
        import threading

        store.set_epoch_deadline(1)
        timer = threading.Timer(timeout, engine.increment_epoch)
        timer.start()
    wasi = wasmtime.WasiConfig()
    wasi.argv = [os.path.basename(path)] + args
    if files is None:
        wasi.inherit_stdin()
        wasi.inherit_stdout()
        wasi.inherit_stderr()
    else:
        wasi.stdout_file = files[0]
        wasi.stderr_file = files[1]
    if folder is None:
        folder = os.path.dirname(os.path.abspath(path))
    wasi.preopen_dir(folder, ".")
    store.set_wasi(wasi)
    instance = linker.instantiate(store, module)
    start = instance.exports(store)["_start"]
    try:
        start(store)
    except wasmtime.ExitTrap as e:
        return e.code
    except wasmtime.Trap as e:
        log(f"run_wasi.py: trap: {e}")
        return 134
    finally:
        if timer is not None:
            timer.cancel()
    # Every module ends with `proc_exit`; returning means it didn't.
    log("run_wasi.py: _start returned without proc_exit")
    return 134


def main(argv):
    if len(argv) < 2:
        print("usage: run_wasi.py <module.wasm> [arguments...]", file=sys.stderr)
        return 64
    try:
        import wasmtime
    except ImportError:
        print(
            "run_wasi.py: wasmtime's Python bindings are not installed "
            "(py -3 -m pip install --user wasmtime)",
            file=sys.stderr,
        )
        return 127
    batch = argv[1] == "--batch"
    folder = None
    stack = None
    rest = argv[1:]
    while not batch and len(rest) >= 2 and rest[0] in ("--dir", "--stack"):
        if rest[0] == "--dir":
            folder = rest[1]
        else:
            stack = int(rest[1])
        rest = rest[2:]
    if not batch and not rest:
        print("usage: run_wasi.py [--dir <folder>] [--stack <bytes>] <module.wasm> [arguments...]", file=sys.stderr)
        return 64
    config = wasmtime.Config()
    config.epoch_interruption = batch
    if stack is not None:
        config.max_wasm_stack = stack
    engine = wasmtime.Engine(config)
    linker = wasmtime.Linker(engine)
    linker.define_wasi()
    if batch:
        timeout = float(os.environ.get("LANE_WASM_TIMEOUT", "120"))
        with open(argv[2], encoding="utf-8") as jobs:
            for line in jobs:
                line = line.rstrip("\n")
                if not line:
                    continue
                path, *args = line.split("\t")
                out, err = path + ".out", path + ".err"
                try:
                    status = run(
                        wasmtime, engine, linker, path, args, (out, err), timeout
                    )
                except Exception as e:
                    with open(err, "a", encoding="utf-8") as f:
                        print(f"run_wasi.py: {e}", file=f)
                    status = 134
                with open(path + ".status", "w", encoding="utf-8") as f:
                    f.write(str(status))
        return 0
    return run(wasmtime, engine, linker, rest[0], rest[1:], folder=folder)


if __name__ == "__main__":
    sys.stdout.flush()
    sys.exit(main(sys.argv))
