// A small WASI preview 1 host, for the Lane playground: enough of
// `wasi_snapshot_preview1` for stage 0 compiled to `wasm32-wasip1`
// (`lane.wasm`) and for the modules `lane build --target wasi-wasm32`
// writes. Files live in memory, in one folder preopened as ".".
// No dependencies: it runs in a browser and under Node (`test.mjs`).

const ERRNO = {
  SUCCESS: 0, BADF: 8, EXIST: 20, INVAL: 28, ISDIR: 31, NOENT: 44,
  NOSYS: 52, NOTDIR: 54, NOTSUP: 58,
};

// The process ended: `proc_exit` throws this, so `_start` returns.
export class Exit extends Error {
  constructor(code) {
    super(`exit ${code}`);
    this.code = code;
  }
}

// Run `module` (a WebAssembly.Module) with `args` (argv, the program's
// name first) and `files` (a Map from name to Uint8Array, read and
// written in place). Returns { code, stdout, stderr } (text).
export async function run(module, args, files) {
  const out = [];
  const err = [];
  const encoder = new TextEncoder();
  const decoder = new TextDecoder();
  let memory = null;
  const view = () => new DataView(memory.buffer);
  const bytes = () => new Uint8Array(memory.buffer);
  const text = (ptr, len) => decoder.decode(bytes().subarray(ptr, ptr + len));
  // fd 0-2 are the standard streams; fd 3 is the folder "."; files after.
  const fds = new Map([
    [0, { kind: 'stdin' }],
    [1, { kind: 'stdout' }],
    [2, { kind: 'stderr' }],
    [3, { kind: 'dir', name: '.' }],
  ]);
  let next = 4;
  const name = (ptr, len) => {
    let n = text(ptr, len);
    while (n.startsWith('./')) n = n.slice(2);
    return n === '' ? '.' : n;
  };
  const argv = args.map((a) => encoder.encode(a + '\0'));
  const iovs = (ptr, count) => {
    const v = view();
    const list = [];
    for (let k = 0; k < count; k++) {
      list.push([v.getUint32(ptr + 8 * k, true), v.getUint32(ptr + 8 * k + 4, true)]);
    }
    return list;
  };
  const filestat = (ptr, type, size) => {
    const v = view();
    bytes().fill(0, ptr, ptr + 64);
    v.setUint8(ptr + 16, type);
    v.setBigUint64(ptr + 24, 1n, true);
    v.setBigUint64(ptr + 32, BigInt(size), true);
  };
  const wasi = {
    args_sizes_get(countPtr, sizePtr) {
      view().setUint32(countPtr, argv.length, true);
      view().setUint32(sizePtr, argv.reduce((n, a) => n + a.length, 0), true);
      return ERRNO.SUCCESS;
    },
    args_get(argvPtr, bufPtr) {
      let at = bufPtr;
      argv.forEach((a, k) => {
        view().setUint32(argvPtr + 4 * k, at, true);
        bytes().set(a, at);
        at += a.length;
      });
      return ERRNO.SUCCESS;
    },
    environ_sizes_get(countPtr, sizePtr) {
      view().setUint32(countPtr, 0, true);
      view().setUint32(sizePtr, 0, true);
      return ERRNO.SUCCESS;
    },
    environ_get() {
      return ERRNO.SUCCESS;
    },
    clock_time_get(id, precision, ptr) {
      view().setBigUint64(ptr, BigInt(Date.now()) * 1000000n, true);
      return ERRNO.SUCCESS;
    },
    random_get(ptr, len) {
      crypto.getRandomValues(bytes().subarray(ptr, ptr + len));
      return ERRNO.SUCCESS;
    },
    sched_yield() {
      return ERRNO.SUCCESS;
    },
    proc_exit(code) {
      throw new Exit(code);
    },
    fd_close(fd) {
      return fds.delete(fd) ? ERRNO.SUCCESS : ERRNO.BADF;
    },
    fd_fdstat_get(fd, ptr) {
      const f = fds.get(fd);
      if (!f) return ERRNO.BADF;
      const v = view();
      bytes().fill(0, ptr, ptr + 24);
      // 2 character device, 3 directory, 4 regular file.
      v.setUint8(ptr, f.kind === 'dir' ? 3 : f.kind === 'file' ? 4 : 2);
      v.setBigUint64(ptr + 8, 0xffffffffn, true);
      v.setBigUint64(ptr + 16, 0xffffffffn, true);
      return ERRNO.SUCCESS;
    },
    fd_filestat_get(fd, ptr) {
      const f = fds.get(fd);
      if (!f) return ERRNO.BADF;
      if (f.kind === 'file') filestat(ptr, 4, files.get(f.name).length);
      else filestat(ptr, f.kind === 'dir' ? 3 : 2, 0);
      return ERRNO.SUCCESS;
    },
    fd_prestat_get(fd, ptr) {
      if (fd !== 3) return ERRNO.BADF;
      view().setUint8(ptr, 0);
      view().setUint32(ptr + 4, 1, true);
      return ERRNO.SUCCESS;
    },
    fd_prestat_dir_name(fd, ptr, len) {
      if (fd !== 3) return ERRNO.BADF;
      bytes().set(encoder.encode('.').subarray(0, len), ptr);
      return ERRNO.SUCCESS;
    },
    fd_read(fd, iovPtr, count, readPtr) {
      const f = fds.get(fd);
      if (!f) return ERRNO.BADF;
      let n = 0;
      if (f.kind === 'file') {
        const data = files.get(f.name);
        for (const [ptr, len] of iovs(iovPtr, count)) {
          const chunk = data.subarray(f.pos, f.pos + len);
          bytes().set(chunk, ptr);
          f.pos += chunk.length;
          n += chunk.length;
          if (chunk.length < len) break;
        }
      } else if (f.kind !== 'stdin') {
        return ERRNO.BADF;
      }
      view().setUint32(readPtr, n, true);
      return ERRNO.SUCCESS;
    },
    fd_write(fd, iovPtr, count, writtenPtr) {
      const f = fds.get(fd);
      if (!f) return ERRNO.BADF;
      let n = 0;
      for (const [ptr, len] of iovs(iovPtr, count)) {
        const chunk = bytes().slice(ptr, ptr + len);
        if (f.kind === 'stdout') out.push(chunk);
        else if (f.kind === 'stderr') err.push(chunk);
        else if (f.kind === 'file') {
          const data = files.get(f.name);
          const end = f.pos + chunk.length;
          const grown = new Uint8Array(Math.max(end, data.length));
          grown.set(data);
          grown.set(chunk, f.pos);
          files.set(f.name, grown);
          f.pos = end;
        } else return ERRNO.BADF;
        n += len;
      }
      view().setUint32(writtenPtr, n, true);
      return ERRNO.SUCCESS;
    },
    fd_readdir(fd, buf, len, cookie, usedPtr) {
      view().setUint32(usedPtr, 0, true);
      return ERRNO.SUCCESS;
    },
    path_open(dirfd, dirflags, ptr, len, oflags, rightsBase, rightsInheriting, fdflags, fdPtr) {
      if (dirfd !== 3) return ERRNO.BADF;
      const n = name(ptr, len);
      const CREAT = 1, DIRECTORY = 2, EXCL = 4, TRUNC = 8;
      if (n === '.') {
        if (!(oflags & DIRECTORY) && (oflags & (CREAT | TRUNC))) return ERRNO.ISDIR;
        fds.set(next, { kind: 'dir', name: '.' });
      } else {
        if (oflags & DIRECTORY) return files.has(n) ? ERRNO.NOTDIR : ERRNO.NOENT;
        if (files.has(n) && (oflags & EXCL)) return ERRNO.EXIST;
        if (!files.has(n)) {
          if (!(oflags & CREAT)) return ERRNO.NOENT;
          files.set(n, new Uint8Array(0));
        }
        if (oflags & TRUNC) files.set(n, new Uint8Array(0));
        const append = (fdflags & 1) !== 0;
        fds.set(next, { kind: 'file', name: n, pos: append ? files.get(n).length : 0 });
      }
      view().setUint32(fdPtr, next, true);
      next += 1;
      return ERRNO.SUCCESS;
    },
    path_filestat_get(fd, flags, ptr, len, buf) {
      const n = name(ptr, len);
      if (n === '.') filestat(buf, 3, 0);
      else if (files.has(n)) filestat(buf, 4, files.get(n).length);
      else return ERRNO.NOENT;
      return ERRNO.SUCCESS;
    },
    path_unlink_file(fd, ptr, len) {
      return files.delete(name(ptr, len)) ? ERRNO.SUCCESS : ERRNO.NOENT;
    },
    path_create_directory() {
      return ERRNO.NOTSUP;
    },
    path_remove_directory() {
      return ERRNO.NOTSUP;
    },
    path_readlink() {
      return ERRNO.INVAL;
    },
  };
  const instance = await WebAssembly.instantiate(module, { wasi_snapshot_preview1: wasi });
  memory = instance.exports.memory;
  let code = 0;
  try {
    instance.exports._start();
  } catch (e) {
    if (e instanceof Exit) code = e.code;
    else {
      err.push(encoder.encode(`trap: ${e.message}\n`));
      code = 134;
    }
  }
  const join = (parts) => decoder.decode(concat(parts));
  return { code, stdout: join(out), stderr: join(err) };
}

function concat(parts) {
  const all = new Uint8Array(parts.reduce((n, p) => n + p.length, 0));
  let at = 0;
  for (const p of parts) {
    all.set(p, at);
    at += p.length;
  }
  return all;
}
