# Copyright (c) 2026 Nassim MOUALEK
# SPDX-License-Identifier: MIT OR Apache-2.0
#
# The Jupyter kernel's live session (chapter 18.7), driven through the
# kernel class itself with a stand-in for `ipykernel`, so that it runs
# where Jupyter is not installed. Arguments: the kernel's file, a scratch
# directory and, optionally, `fallback`, or a tutorial whose cells to run.
# Used by tests/python.rs and
# tests/selfhost_unit.rs.

import importlib.util
import os
import re
import signal
import sys
import threading
import time
import types

sent = []
# What to do once the running cell has printed `begun`, if anything. Not
# after some time: compiling the cell takes seconds on a slow machine.
once_begun = None


class Wire:
    def send(self, stream, kind, content, parent=None, ident=None):
        global once_begun
        sent.append((kind, content, parent))
        if once_begun is not None and content.get("text") == "begun\n":
            act, once_begun = once_begun, None
            threading.Timer(0.3, act).start()


class Kernel:
    def __init__(self):
        self.session = Wire()
        self.iopub_socket = None
        self.execution_count = 0

    def _topic(self, kind):
        return kind

    def get_parent(self):
        return self.asked


kernelbase = types.ModuleType("ipykernel.kernelbase")
kernelbase.Kernel = Kernel
kernelapp = types.ModuleType("ipykernel.kernelapp")
kernelapp.IPKernelApp = None
sys.modules.update({"ipykernel": types.ModuleType("ipykernel"), "ipykernel.kernelbase": kernelbase, "ipykernel.kernelapp": kernelapp})

spec = importlib.util.spec_from_file_location("jupyter_kernel", sys.argv[1])
module = importlib.util.module_from_spec(spec)
spec.loader.exec_module(module)
work = sys.argv[2]


def new_kernel():
    kernel = module.DovyKernel()
    kernel.asked = {}
    return kernel


kernel = new_kernel()


def interrupt():
    os.kill(os.getpid(), signal.SIGINT)


def run(code, begun=None):
    """The status of a cell and what it sent; `begun` is called while it runs."""
    global once_begun
    kernel.asked = {"cell": code}
    sent.clear()
    once_begun = begun
    reply = kernel.do_execute(code, False)
    return reply["status"], "".join(c["text"] for k, c, _ in sent if k == "stream")


def expect(code, status, output, **how):
    got = run(code, **how)
    if got[0] != status or (got[1] != output if isinstance(output, str) else not all(o in got[1] for o in output)):
        sys.exit(f"for the cell\n{code}\nexpected {(status, output)}\ngot {got}")
    print("passed:", code.strip().splitlines()[0])


signal.signal(signal.SIGINT, signal.default_int_handler)
log = os.path.join(work, "log")

if "fallback" in sys.argv:
    # As on a system whose cells do not load into a process.
    kernel.live = False
    expect("let x = 20\nprint(x)", "ok", ["20\n"])
    expect("x + 1", "ok", "21\n")
    expect("missing", "error", ["cannot find `missing`"])
    kernel.do_shutdown(False)
    sys.exit(0)

if sys.argv[-1].endswith(".md"):
    # Each cell of the page gives the `text` block after it: all it prints,
    # or a part of the error it stops with.
    with open(sys.argv[-1], encoding="utf-8") as f:
        blocks = re.findall(r"(?ms)^```([a-z ]*)\n(.*?)^```$", f.read())
    cells = 0
    for (lang, code), (after, text) in zip(blocks, blocks[1:] + [("", "")]):
        if lang != "kotlin dovy" or "fun main" in code:
            continue
        cells += 1
        status, got = run(code)
        want = text if after == "text" else ""
        if got != want and not (status == "error" and want.strip() and want.strip() in got):
            shown = [c for k, c, _ in sent if k == "display_data"]
            if status != "ok" or got or not shown:
                sys.exit(f"for the cell\n{code}\nthe page shows {want!r}, the kernel gives {(status, got)}")
    kernel.do_shutdown(False)
    if cells == 0:
        sys.exit("the page has no cell")
    sys.exit(0)

# A side effect happens once, whatever runs after it.
expect(f'import fs\nfs.appendText("{log}", "once\\n")?\nlet x = 41\nvar n = 1', "ok", "")
assert kernel.live, "the live session is not available"
expect("n += 1\nx + n", "ok", "43\n")
# A cell that fails to compile, or fails while it runs, is not kept.
expect('let x: Int = "no"', "error", ["expected `Int`, found `String`"])
expect("let x = [1][n]", "error", ["index out of range"])
expect("let gone = x\nif n > 0 {\n    fail(\"stop\")\n}", "error", ["stop"])
expect("gone", "error", ["cannot find `gone`"])
expect("print(x)\nn", "ok", "41\n2\n")
with open(log) as f:
    assert f.read() == "once\n", "the first cell ran again"

# A closure shares its variable with the cells after it.
expect("let grow: () -> Int = {\n    n += 10\n    n\n}\nn = 5", "ok", "")
expect("grow()", "ok", "15\n")
expect("n = 100\ngrow()", "ok", "110\n")

# A task started in one cell goes on in the others, and what it prints
# between cells is shown under the last one.
expect("import sync.{Atomic}\nlet ticks = Atomic(0)\nTaskScope.root.spawn {\n    while true {\n        ticks.update { t -> t + 1 }\n        sleep(1ms)\n    }\n}", "ok", "")
expect("let seen = ticks.load()\nsleep(60ms)\nticks.load() > seen", "ok", "true\n")
expect("TaskScope.root.after(100ms) { print(\"late\") }", "ok", "")
deadline = time.time() + 60
while time.time() < deadline and not any(c.get("text") == "late\n" for _, c, _ in sent):
    time.sleep(0.02)
assert any(c.get("text") == "late\n" for _, c, _ in sent), sent

# Completion and inspection see the cells kept.
code = "let more = ticks.lo"
assert "load" in kernel.do_complete(code, len(code))["matches"], kernel.do_complete(code, len(code))
seen = kernel.do_inspect("x + 1", 0)
assert seen["found"] and "Int" in seen["data"]["text/plain"], seen

# A resource stays open.
path = os.path.join(work, "data")
with open(path, "w") as f:
    f.write("kept open")
expect(f'use file = fs.File.open("{path}")?', "ok", "")
os.remove(path)
expect("let text = file.readAll()?\ntext", "ok", "kept open\n")

# A function and a type declared again; the value of the old type goes
# when a cell next names it, and the others stay.
expect("class Point(pub let a: Int) {\n    pub fun size(): Int = a\n}\nlet p = Point(4)\nfun of(p: Point): Int = p.size()\nof(p)", "ok", "4\n")
expect("fun of(p: Point): Int = p.size() * 10\nof(p)", "ok", "40\n")
expect("class Point(pub let a: Int, pub let b: Int) {\n    pub fun size(): Int = a + b\n}", "ok", "")
expect("of(Point(1, 2))", "ok", "30\n")
expect("p.a", "error", ["`p` is not kept: its type was declared again", "cannot find `p`"])

# A `lazy let` is computed once, and again when it is declared again; the
# types of one cell are those of the next.
expect("lazy let big: Int = {\n    print(\"computed\")\n    7\n}\nbig", "ok", "computed\n7\n")
expect("big", "ok", "7\n")
expect("lazy let big: Int = 8\nbig", "ok", "8\n")
expect("open class A() {\n    pub open fun hi(): String = \"A\"\n}\nclass B : A() {\n    pub override fun hi(): String = \"B\"\n}\nlet v: A = B()", "ok", [])
expect("let w = match v {\n    is B -> \"is B\"\n    else -> \"is not\"\n}\n\"$w ${v.hi()}\"", "ok", "is B B\n")

# A trait value of one cell is tested for another trait in the next, which
# finds a type with parameters too, one a function of the cell made, and a
# trait value inside another.
expect("trait Named { fun name(): String }\ntrait Scored : Named { fun score(): Int }\nclass Plain : Named { pub fun name(): String = \"plain\" }\nclass One : Scored {\n    pub fun name(): String = \"one\"\n    pub fun score(): Int = 1\n}\nclass Holder<T>(pub let held: T) : Scored {\n    pub fun name(): String = \"holder\"\n    pub fun score(): Int = 7\n}", "ok", "")
expect("fun hide<T>(x: T): any Named = Holder([x])\nlet plain: any Named = Plain()\nlet one: any Named = One()\nlet holder: any Named = Holder(3)\nlet hidden = hide(\"a\")\nlet scored: any Scored = Holder(true)\nlet nested: any Named = scored", "ok", "")
expect("fun score(x: any Named): Int? = (x as? any Scored)?.score()\n\"${score(plain)} ${score(one)} ${score(holder)} ${score(hidden)} ${score(nested)}\"", "ok", "null 1 7 7 7\n")
# A function kept by an earlier cell finds the types made after it, of a
# declaration it never saw too.
expect("let rate = { x: any Named -> (x as? any Scored)?.score() }\nrate(holder)", "ok", "7\n")
expect("class Two : Scored {\n    pub fun name(): String = \"two\"\n    pub fun score(): Int = 2\n}\nlet late: any Named = Two()\nlet wide: any Named = Holder([1.5])\nlet outer: any Scored = Holder(late)\nlet inner: any Named = outer\n\"${rate(late)} ${rate(wide)} ${rate(inner)} ${rate(plain)}\"", "ok", "2 7 7 null\n")
# One declared again is another type; the cells after it compile.
expect("class Holder<T, U>(pub let held: T, pub let other: U) : Scored {\n    pub fun name(): String = \"pair\"\n    pub fun score(): Int = 9\n}\nfun hide<T>(x: T): any Named = Holder([x], 0)\nlet pair: any Named = Holder(1, true)\n\"${rate(pair)} ${rate(late)}\"", "ok", "9 2\n")
expect("\"${score(pair)} ${score(late)} ${score(wide)}\"", "ok", "9 2 7\n")

# An interrupt stops the cell and leaves the session.
started = time.time()
expect("print(\"begun\")\nsleep(600s)", "error", ["interrupted"], begun=interrupt)
assert time.time() - started < 300
expect("x", "ok", "41\n")

# A cell that never waits is stopped with the process, which is said.
module.PATIENCE = 0.5
endless = "print(\"begun\")\nvar turns = 0\nwhile true {\n    turns += 1\n}"
expect(endless, "error", ["its values and declarations are gone"], begun=interrupt)
expect("x", "error", ["cannot find `x`"])
expect("let x = 1\nx", "ok", "1\n")

# The process ends with its kernel, even in a cell that never waits: a
# kernel that is killed only leaves a closed input behind.
proc = kernel.session_process.proc
late = threading.Timer(300, proc.kill)
late.start()
expect(endless, "error", ["its values and declarations are gone"], begun=proc.stdin.close)
late.cancel()
assert proc.wait(60) == 0, f"the process outlived its kernel: {proc.returncode}"

# A restarted kernel starts afresh.
kernel.do_shutdown(True)
assert not os.path.exists(kernel.state)
kernel = new_kernel()
expect("x", "error", ["cannot find `x`"])
kernel.do_shutdown(False)
