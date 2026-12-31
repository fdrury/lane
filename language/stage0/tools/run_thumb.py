#!/usr/bin/env python3
"""Run a Lane Cortex-M executable (`lane build --target cortex-m4`) in the
Unicorn CPU emulator, as a debug probe with semihosting would.

    py -3.14 tools/run_thumb.py program.elf [--device ADDR=VALUE ...]
        [--trace-devices] [--limit N]

It loads the ELF32 file's segments (flash, and RAM with `.data` copied
from flash by the program's own reset handler), maps the rest of each
region the program's memory map names, starts at the reset vector with
the stack pointer from the vector table, and answers the program's ARM
semihosting calls (`bkpt 0xab`): SYS_OPEN of ":tt" (standard input,
output and error by mode, as a debugger gives them), SYS_WRITE, SYS_WRITE0,
SYS_WRITEC and SYS_EXIT_EXTENDED. What the program writes goes to this
process's standard output and error, and its exit status is this
process's.

Device memory: `0x4000_0000` to `0x5FFF_FFFF` (the Cortex-M peripheral
region) and `0xE000_0000` to `0xE00F_FFFF` (the system control space) are
mapped as simulated registers. A register reads as the last value written
to it, or the value `--device ADDR=VALUE` gives, or 0. With
`--trace-devices`, each access is written to standard error as
`device read|write ADDR BYTES VALUE`, in hex, in order.

SysTick (LN-2005): the system timer at `0xE000_E010` (CSR), `0xE000_E014`
(RVR) and `0xE000_E018` (CVR) is simulated, counting one cycle per
instruction run. When it reaches zero with its interrupt enabled, the
exception is taken at the next block boundary where PRIMASK allows it,
as the core would: the eight-word frame pushed on the main stack, the
handler at vector 15 entered with `lr` = 0xFFFFFFF9. The handler's return
is the `bx lr` at the symbol `oven_systick_return`, where the frame is
popped from the stack pointer as it then is (so a handler may return
through a frame it built). `wfi` at the symbol `oven_idle` is skipped
ahead to SysTick's next zero, so an idle kernel takes no time to emulate.

Install Unicorn in user space: `py -3.14 -m pip install --user unicorn`.
Exit status 124 means the instruction limit was reached; 125 a fault the
emulator reported (an unmapped access, an undefined instruction).
"""

import struct
import sys

try:
    from unicorn import (Uc, UcError, UC_ARCH_ARM, UC_MODE_THUMB, UC_MODE_MCLASS,
                         UC_HOOK_CODE, UC_HOOK_INTR, UC_HOOK_MEM_READ,
                         UC_HOOK_MEM_WRITE, UC_PROT_ALL)
    from unicorn import UC_HOOK_BLOCK
    from unicorn.arm_const import (UC_ARM_REG_R0, UC_ARM_REG_R1, UC_ARM_REG_R2,
                                   UC_ARM_REG_R3, UC_ARM_REG_R12, UC_ARM_REG_LR,
                                   UC_ARM_REG_SP, UC_ARM_REG_PC, UC_ARM_REG_XPSR,
                                   UC_ARM_REG_PRIMASK, UC_CPU_ARM_CORTEX_M4)
except ImportError:
    sys.stderr.write("run_thumb: the Unicorn emulator is not installed "
                     "(py -3.14 -m pip install --user unicorn)\n")
    sys.exit(126)

PAGE = 0x1000
SYS_OPEN = 0x01
SYS_WRITEC = 0x03
SYS_WRITE0 = 0x04
SYS_WRITE = 0x05
SYS_EXIT = 0x18
SYS_EXIT_EXTENDED = 0x20
ADP_STOPPED_APPLICATION_EXIT = 0x20026

DEVICE_REGIONS = [(0x4000_0000, 0x2000_0000), (0xE000_0000, 0x10_0000)]
SYST_CSR = 0xE000_E010
SYST_RVR = 0xE000_E014
SYST_CVR = 0xE000_E018
SYST_ICSR = 0xE000_ED04


class SysTick:
    """SysTick, counting one cycle per instruction."""

    def __init__(self):
        self.cycles = 0
        self.csr = 0
        self.rvr = 0
        self.start = 0
        self.fire = None
        self.pending = False
        self.in_handler = False
        self.countflag = False

    def period(self):
        return self.rvr + 1

    def restart(self):
        self.start = self.cycles
        if self.csr & 1 and self.rvr > 0:
            self.fire = self.start + self.period()
        else:
            self.fire = None

    def value(self):
        if not (self.csr & 1) or self.rvr == 0:
            return 0
        e = self.cycles - self.start
        if e <= 0:
            return 0
        return self.period() - 1 - ((e - 1) % self.period())

    def advance(self):
        """Whether the counter reached zero by now (and set it pending)."""
        if self.fire is not None and self.cycles >= self.fire:
            while self.fire <= self.cycles:
                self.fire += self.period()
            self.countflag = True
            if self.csr & 2:
                self.pending = True
            return True
        return False


def segments(elf):
    if elf[:4] != b"\x7fELF" or elf[4] != 1 or elf[5] != 1:
        raise SystemExit("run_thumb: not a little-endian ELF32 file")
    (e_entry, e_phoff) = struct.unpack_from("<II", elf, 24)
    (e_phentsize, e_phnum) = struct.unpack_from("<HH", elf, 42)
    out = []
    for k in range(e_phnum):
        (p_type, off, vaddr, paddr, filesz, memsz, flags, align) = struct.unpack_from(
            "<8I", elf, e_phoff + k * e_phentsize)
        if p_type == 1:
            out.append((off, vaddr, paddr, filesz, memsz))
    return e_entry, out


def symbol(elf, name):
    """The value of the symbol `name` in the ELF file's symbol table."""
    (e_shoff,) = struct.unpack_from("<I", elf, 32)
    (e_shentsize, e_shnum) = struct.unpack_from("<HH", elf, 46)
    for k in range(e_shnum):
        sh = struct.unpack_from("<10I", elf, e_shoff + k * e_shentsize)
        if sh[1] != 2:
            continue
        link = struct.unpack_from("<10I", elf, e_shoff + sh[6] * e_shentsize)
        strings = elf[link[4]:link[4] + link[5]]
        for at in range(sh[4], sh[4] + sh[5], 16):
            (n, value) = struct.unpack_from("<II", elf, at)
            end = strings.index(b"\0", n)
            if strings[n:end] == name.encode():
                return value
    return None


def run(path, devices, trace, limit):
    elf = open(path, "rb").read()
    entry, segs = segments(elf)
    uc = Uc(UC_ARCH_ARM, UC_MODE_THUMB | UC_MODE_MCLASS)
    try:
        uc.ctl_set_cpu_model(UC_CPU_ARM_CORTEX_M4)
    except Exception:
        pass
    mapped = []

    def map_range(start, size):
        lo = start // PAGE * PAGE
        hi = (start + size + PAGE - 1) // PAGE * PAGE
        for (a, b) in mapped:
            if lo < b and a < hi:
                lo2, hi2 = max(lo, a), min(hi, b)
                if lo < lo2:
                    map_range(lo, lo2 - lo)
                if hi2 < hi:
                    map_range(hi2, hi - hi2)
                return
        uc.mem_map(lo, hi - lo, UC_PROT_ALL)
        mapped.append((lo, hi))

    # Flash holds the first segment and `.data`'s image; RAM the second
    # segment, with the stack above it up to the initial stack pointer.
    flash = segs[0]
    for (off, vaddr, paddr, filesz, memsz) in segs:
        map_range(vaddr, max(memsz, 1))
        if paddr != vaddr:
            map_range(paddr, max(filesz, 1))
    sp0, reset = struct.unpack_from("<II", elf, flash[0])
    for (off, vaddr, paddr, filesz, memsz) in segs:
        if paddr != vaddr:
            uc.mem_write(paddr, elf[off:off + filesz])
        else:
            uc.mem_write(vaddr, elf[off:off + filesz])
    ram = segs[1] if len(segs) > 1 else None
    if ram is not None:
        top = sp0
        map_range(ram[1], top - ram[1])

    for (base, size) in DEVICE_REGIONS:
        uc.mem_map(base, size, UC_PROT_ALL)
    words = dict(devices)

    tick = SysTick()

    def on_read(uc_, access, address, size, value, data):
        if address == SYST_CVR:
            words[address] = tick.value()
        elif address == SYST_CSR:
            tick.advance()
            words[address] = tick.csr | (0x1_0000 if tick.countflag else 0)
            tick.countflag = False
        v = words.get(address, 0) & ((1 << (8 * size)) - 1)
        uc_.mem_write(address, v.to_bytes(size, "little"))
        if trace:
            sys.stderr.write("device read 0x%08x %d 0x%x\n" % (address, size, v))

    def on_write(uc_, access, address, size, value, data):
        v = value & ((1 << (8 * size)) - 1)
        words[address] = v
        if address == SYST_CSR:
            was = tick.csr & 1
            tick.csr = v & 7
            if not was and (v & 1):
                tick.restart()
            elif not (v & 1):
                tick.fire = None
        elif address == SYST_RVR:
            tick.rvr = v & 0xFF_FFFF
        elif address == SYST_CVR:
            tick.countflag = False
            tick.restart()
        elif address == SYST_ICSR and v & (1 << 25):
            tick.pending = False
        if trace:
            sys.stderr.write("device write 0x%08x %d 0x%x\n" % (address, size, v))

    for (base, size) in DEVICE_REGIONS:
        uc.hook_add(UC_HOOK_MEM_READ, on_read, begin=base, end=base + size - 1)
        uc.hook_add(UC_HOOK_MEM_WRITE, on_write, begin=base, end=base + size - 1)

    state = {"exit": None, "handles": {}}
    out = sys.stdout.buffer
    err = sys.stderr.buffer

    def read_word(addr):
        return struct.unpack("<I", uc.mem_read(addr, 4))[0]

    def read_cstr(addr):
        bs = bytearray()
        while True:
            b = uc.mem_read(addr, 1)[0]
            if b == 0:
                return bytes(bs)
            bs.append(b)
            addr += 1

    def semihost():
        op = uc.reg_read(UC_ARM_REG_R0)
        arg = uc.reg_read(UC_ARM_REG_R1)
        result = 0
        if op == SYS_OPEN:
            name = read_cstr(read_word(arg))
            mode = read_word(arg + 4)
            if name == b":tt":
                result = 1 if mode < 4 else (2 if mode < 8 else 3)
            else:
                result = 0xFFFF_FFFF
        elif op == SYS_WRITEC:
            out.write(uc.mem_read(arg, 1))
        elif op == SYS_WRITE0:
            out.write(read_cstr(arg))
        elif op == SYS_WRITE:
            handle, ptr, n = read_word(arg), read_word(arg + 4), read_word(arg + 8)
            data = bytes(uc.mem_read(ptr, n))
            (err if handle == 3 else out).write(data)
            result = 0
        elif op == SYS_EXIT_EXTENDED:
            reason, code = read_word(arg), read_word(arg + 4)
            state["exit"] = code if reason == ADP_STOPPED_APPLICATION_EXIT else 1
            uc.emu_stop()
            return
        elif op == SYS_EXIT:
            state["exit"] = 0 if arg == ADP_STOPPED_APPLICATION_EXIT else 1
            uc.emu_stop()
            return
        else:
            result = 0xFFFF_FFFF
        uc.reg_write(UC_ARM_REG_R0, result)

    # Semihosting is `bkpt 0xab`: found where it runs, answered, and
    # stepped over.
    def on_code(uc_, address, size, data):
        if size == 2 and uc_.mem_read(address, 2) == b"\xab\xbe":
            semihost()
            if state["exit"] is None:
                uc_.reg_write(UC_ARM_REG_PC, (address + 2) | 1)

    # The program's one `bkpt 0xab` is at its symbol `lane_semihost`;
    # without the symbol, every instruction is looked at (slower).
    at = symbol(elf, "lane_semihost")
    if at is not None:
        at &= ~1
        uc.hook_add(UC_HOOK_CODE, on_code, begin=at, end=at + 1)
    else:
        uc.hook_add(UC_HOOK_CODE, on_code, begin=flash[1], end=flash[1] + flash[4])

    # SysTick's exception, entered and left as the core does (no other
    # exception is simulated: every other vector is the fault handler).
    vector = struct.unpack_from("<I", elf, flash[0] + 4 * 15)[0]
    lengths = {}

    def instructions(address, size):
        key = (address, size)
        n = lengths.get(key)
        if n is None:
            n, at = 0, address
            code = uc.mem_read(address, size)
            k = 0
            while k < size:
                h = code[k] | (code[k + 1] << 8) if k + 1 < size else 0
                k += 4 if (h >> 11) in (0b11101, 0b11110, 0b11111) else 2
                n += 1
            lengths[key] = n
        return n

    def enter(uc_, ret):
        sp = uc_.reg_read(UC_ARM_REG_SP)
        xpsr = uc_.reg_read(UC_ARM_REG_XPSR)
        pad = sp & 4
        if pad:
            sp -= 4
        sp -= 32
        regs = [uc_.reg_read(r) for r in (UC_ARM_REG_R0, UC_ARM_REG_R1, UC_ARM_REG_R2,
                                           UC_ARM_REG_R3, UC_ARM_REG_R12, UC_ARM_REG_LR)]
        frame = regs + [ret & ~1, (xpsr & 0xF800_0000) | 0x0100_0000 | (0x200 if pad else 0)]
        uc_.mem_write(sp, struct.pack("<8I", *[w & 0xFFFF_FFFF for w in frame]))
        uc_.reg_write(UC_ARM_REG_SP, sp)
        uc_.reg_write(UC_ARM_REG_LR, 0xFFFF_FFF9)
        uc_.reg_write(UC_ARM_REG_PC, vector | 1)
        tick.pending = False
        tick.in_handler = True

    def leave(uc_, address, size, data):
        sp = uc_.reg_read(UC_ARM_REG_SP)
        frame = struct.unpack("<8I", uc_.mem_read(sp, 32))
        for r, v in zip((UC_ARM_REG_R0, UC_ARM_REG_R1, UC_ARM_REG_R2, UC_ARM_REG_R3,
                         UC_ARM_REG_R12, UC_ARM_REG_LR), frame[:6]):
            uc_.reg_write(r, v)
        sp += 32 + (4 if frame[7] & 0x200 else 0)
        uc_.reg_write(UC_ARM_REG_SP, sp)
        xpsr = uc_.reg_read(UC_ARM_REG_XPSR)
        uc_.reg_write(UC_ARM_REG_XPSR, (xpsr & 0x07FF_FFFF) | (frame[7] & 0xF800_0000))
        tick.in_handler = False
        uc_.reg_write(UC_ARM_REG_PC, frame[6] | 1)

    def can_enter(uc_):
        return (tick.pending and not tick.in_handler
                and uc_.reg_read(UC_ARM_REG_PRIMASK) & 1 == 0)

    def on_block(uc_, address, size, data):
        tick.cycles += instructions(address, size)
        tick.advance()
        if can_enter(uc_):
            enter(uc_, address)

    def on_idle(uc_, address, size, data):
        if not tick.pending:
            if tick.fire is None or not (tick.csr & 2):
                state["exit"] = 124
                state["idle"] = True
                uc_.emu_stop()
                return
            tick.cycles = max(tick.cycles, tick.fire)
            tick.advance()
        uc_.reg_write(UC_ARM_REG_PC, (address + 2) | 1)

    def on_wake(uc_, address, size, data):
        if can_enter(uc_):
            enter(uc_, address)

    hooks = {"oven_systick_return": leave, "oven_idle": on_idle, "oven_wake": on_wake}
    if symbol(elf, "oven_systick") is not None:
        uc.hook_add(UC_HOOK_BLOCK, on_block)
        for name, fn in hooks.items():
            at = symbol(elf, name)
            if at is not None:
                at &= ~1
                uc.hook_add(UC_HOOK_CODE, fn, begin=at, end=at + 1)

    def on_intr(uc_, intno, data):
        state["fault"] = intno
        uc_.emu_stop()

    uc.hook_add(UC_HOOK_INTR, on_intr)
    uc.reg_write(UC_ARM_REG_SP, sp0)
    try:
        uc.emu_start(reset | 1, 0xFFFF_FFFF, count=limit)
    except UcError as e:
        out.flush()
        sys.stderr.write("run_thumb: fault at 0x%08x: %s\n" % (uc.reg_read(UC_ARM_REG_PC), e))
        return 125
    out.flush()
    err.flush()
    if state.get("idle"):
        sys.stderr.write("run_thumb: waits for an interrupt that is never coming at 0x%08x\n"
                         % uc.reg_read(UC_ARM_REG_PC))
        return 124
    if state["exit"] is not None:
        return state["exit"]
    if "fault" in state:
        sys.stderr.write("run_thumb: exception %d at 0x%08x\n"
                         % (state["fault"], uc.reg_read(UC_ARM_REG_PC)))
        return 125
    sys.stderr.write("run_thumb: stopped after %d instructions at 0x%08x\n"
                     % (limit, uc.reg_read(UC_ARM_REG_PC)))
    return 124


def main(argv):
    if not argv:
        sys.stderr.write(__doc__)
        return 2
    path = argv[0]
    devices = []
    trace = False
    limit = 200_000_000
    k = 1
    while k < len(argv):
        a = argv[k]
        if a == "--device" and k + 1 < len(argv):
            addr, value = argv[k + 1].split("=")
            devices.append((int(addr.replace("_", ""), 0), int(value.replace("_", ""), 0)))
            k += 2
        elif a == "--trace-devices":
            trace = True
            k += 1
        elif a == "--limit" and k + 1 < len(argv):
            limit = int(argv[k + 1])
            k += 2
        else:
            sys.stderr.write(__doc__)
            return 2
    return run(path, devices, trace, limit)


if __name__ == "__main__":
    sys.exit(main(sys.argv[1:]))
