# Copyright (c) 2026 Nassim MOUALEK
# SPDX-License-Identifier: MIT OR Apache-2.0

# An lldb operating-system plugin that shows each parked Dovy fiber as a
# thread (chapter 20.3). The runtime keeps its live fibers in a list,
# `dovy_debug_fibers`; a fiber that is not on a carrier has the registers
# its last switch saved at the top of its stack, so lldb unwinds it as it
# unwinds any thread, with the program's own unwind tables. Fibers on a
# carrier are the carrier's OS thread, which lldb already lists.

import struct

import lldb

# Thread ids of fibers, far above the system's.
BASE_TID = 1_000_000_000

X86_64 = ["rax", "rbx", "rcx", "rdx", "rsi", "rdi", "rbp", "rsp", "r8", "r9", "r10", "r11", "r12", "r13", "r14", "r15", "rip"]
X86_64_DWARF = {"rax": 0, "rdx": 1, "rcx": 2, "rbx": 3, "rsi": 4, "rdi": 5, "rbp": 6, "rsp": 7, "r8": 8, "r9": 9, "r10": 10,
                "r11": 11, "r12": 12, "r13": 13, "r14": 14, "r15": 15, "rip": 16}
ARM64 = ["x%d" % i for i in range(29)] + ["fp", "lr", "sp", "pc"]


class OperatingSystemPlugIn(object):
    def __init__(self, process):
        self.process = process
        target = process.GetTarget()
        triple = target.GetTriple() or ""
        self.arm = triple.startswith("arm64") or triple.startswith("aarch64")
        self.windows = "windows" in triple
        self.names = ARM64 if self.arm else X86_64
        self.fibers = {}

    def read(self, addr, size):
        error = lldb.SBError()
        value = self.process.ReadUnsignedFromMemory(addr, size, error)
        return value if error.Success() else None

    def table(self):
        target = self.process.GetTarget()
        for ctx in target.FindSymbols("dovy_debug_fibers"):
            addr = ctx.GetSymbol().GetStartAddress().GetLoadAddress(target)
            if addr != lldb.LLDB_INVALID_ADDRESS:
                return addr
        return None

    def get_thread_info(self):
        self.fibers = {}
        threads = []
        base = self.table()
        if base is None or self.read(base, 4) != 1:
            return threads
        off = [self.read(base + 4 * i, 4) for i in range(1, 8)]
        off_sp, off_stack, off_done, off_off_cpu, off_id, off_next, _ = off
        fiber = self.read(base + 40, 8)
        seen = 0
        while fiber and seen < 100000:
            seen += 1
            done = self.read(fiber + off_done, 1)
            off_cpu = self.read(fiber + off_off_cpu, 1)
            sp = self.read(fiber + off_sp, 8)
            ident = self.read(fiber + off_id, 8)
            if not done and off_cpu and sp and ident:
                tid = BASE_TID + ident
                self.fibers[tid] = sp
                threads.append({"tid": tid, "name": "fiber %d" % ident, "queue": "parked fibers", "state": "stopped",
                                "stop_reason": "none"})
            fiber = self.read(fiber + off_next, 8)
        return threads

    def get_register_info(self):
        registers = []
        for i, name in enumerate(self.names):
            reg = {"name": name, "bitsize": 64, "offset": 8 * i, "encoding": "uint", "format": "hex", "set": 0}
            if self.arm:
                reg["dwarf"] = reg["gcc"] = {"fp": 29, "lr": 30, "sp": 31, "pc": 32}.get(name, i)
                generic = {"fp": "fp", "lr": "ra", "sp": "sp", "pc": "pc"}.get(name)
            else:
                reg["dwarf"] = reg["gcc"] = X86_64_DWARF[name]
                generic = {"rbp": "fp", "rsp": "sp", "rip": "pc"}.get(name)
            if generic:
                reg["generic"] = generic
            registers.append(reg)
        return {"sets": ["General Purpose Registers"], "registers": registers}

    def get_register_data(self, tid):
        sp = self.fibers.get(tid)
        values = dict.fromkeys(self.names, 0)
        if sp is not None:
            word = lambda i: self.read(sp + 8 * i, 8) or 0
            if self.arm:
                # x19 to x28, fp, lr, then the floating-point registers.
                for i in range(10):
                    values["x%d" % (19 + i)] = word(i)
                values["fp"], values["lr"] = word(10), word(11)
                values["pc"], values["sp"] = values["lr"], sp + 176
            elif self.windows:
                # xmm6 to xmm15, the stack's limits, then the integers.
                for i, name in enumerate(["rsi", "rdi", "rbx", "rbp", "r12", "r13", "r14", "r15"]):
                    values[name] = word(22 + i)
                values["rip"], values["rsp"] = word(30), sp + 31 * 8
            else:
                for i, name in enumerate(["r15", "r14", "r13", "r12", "rbx", "rbp"]):
                    values[name] = word(i)
                values["rip"], values["rsp"] = word(6), sp + 7 * 8
        return struct.pack("<%dQ" % len(self.names), *[values[n] for n in self.names])
