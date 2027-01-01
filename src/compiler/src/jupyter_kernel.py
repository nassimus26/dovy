# Copyright (c) 2026 Nassim MOUALEK
# SPDX-License-Identifier: MIT OR Apache-2.0
#
# The Dovy kernel for Jupyter, written by `dovy jupyter install` next to
# kernel.json. ipykernel carries the messaging protocol. The notebook's
# cells run in one process (`Session`), which `dovy jupyter host` builds
# and which lives as long as the kernel: `dovy jupyter build` compiles
# each cell into a library that the process loads. Where that is not
# available, each cell is run by `dovy jupyter cell` instead, after the
# cells before it. Either way the cells are kept in a directory of the
# kernel's own. Lines a cell prints that
# start with "\x1edovy-display <mime> <base64>" become rich output (the
# `jupyter` package writes them); everything else is the cell's text.
# Completion and inspection come from `dovy lsp`, run for as long as the
# kernel lives, over the script `dovy jupyter compose` makes of the kept
# cells and the cell being written.

import base64
import glob
import json
import os
import re
import shutil
import subprocess
import sys
import tempfile
import threading

from ipykernel.kernelapp import IPKernelApp
from ipykernel.kernelbase import Kernel

DISPLAY = "\x1edovy-display "
DONE = "\x1edovy-done "
# How long an interrupted cell has to stop before its process is ended.
PATIENCE = 3.0


class Session:
    """The process the notebook's cells run in. `output(name, text)` gets
    what it prints, on `stdout` or `stderr`, whichever cell started it."""

    def __init__(self, program, output):
        self.output = output
        self.changed = threading.Condition()
        self.ended = {}
        self.errors = []
        # A session of its own: an interrupt is for the kernel, which asks
        # the process to stop the cell.
        self.proc = subprocess.Popen(
            [program], stdin=subprocess.PIPE, stdout=subprocess.PIPE, stderr=subprocess.PIPE,
            text=True, encoding="utf-8", errors="replace", bufsize=1, start_new_session=True,
            env=dict(os.environ, NO_COLOR="1", DOVY_JUPYTER="1"),
        )
        for name in ("stdout", "stderr"):
            threading.Thread(target=self._read, args=(name,), daemon=True).start()

    def _read(self, name):
        for line in getattr(self.proc, name):
            text, done, status = line.partition(DONE)
            if text:
                if name == "stderr":
                    self.errors.append(text)
                self.output(name, text)
            if done:
                self._end(name, status.strip())
        self._end(name, "gone")

    def _end(self, name, status):
        with self.changed:
            self.ended[name] = status
            self.changed.notify_all()

    def _tell(self, command):
        try:
            self.proc.stdin.write(command + "\n")
            self.proc.stdin.flush()
            return True
        except OSError:
            return False

    def _wait(self, limit=None):
        """How the cell ended: `ok`, `failed`, or `gone` with the process;
        None when it still runs after `limit` seconds."""
        with self.changed:
            if not self.changed.wait_for(lambda: len(self.ended) == 2, limit):
                return None
            return self.ended["stdout"]

    def run(self, library):
        self.errors = []
        self.ended = {}
        if self.proc.poll() is not None or not self._tell("run " + library):
            return "gone"
        try:
            return self._wait()
        except KeyboardInterrupt:
            self._tell("interrupt")
            status = self._wait(PATIENCE)
            if status is None:
                self.proc.kill()
                status = self._wait()
            return status

    def close(self):
        self.proc.kill()
        self.proc.wait()


class Lsp:
    """A client of `dovy lsp` over its standard input and output."""

    def __init__(self, dovy, root):
        self.proc = subprocess.Popen([dovy, "lsp"], stdin=subprocess.PIPE, stdout=subprocess.PIPE, stderr=subprocess.DEVNULL)
        self.next_id = 0
        self.version = 0
        self.uri = "file://" + os.path.join(root, "editor.dovy")
        self.request("initialize", {"processId": os.getpid(), "rootUri": "file://" + root, "capabilities": {}})
        self.notify("initialized", {})

    def send(self, message):
        body = json.dumps(message).encode()
        self.proc.stdin.write(b"Content-Length: %d\r\n\r\n" % len(body) + body)
        self.proc.stdin.flush()

    def receive(self):
        length = 0
        while True:
            line = self.proc.stdout.readline()
            if not line:
                raise EOFError("dovy lsp stopped")
            line = line.strip()
            if not line:
                break
            name, _, value = line.decode().partition(":")
            if name.lower() == "content-length":
                length = int(value)
        return json.loads(self.proc.stdout.read(length))

    def notify(self, method, params):
        self.send({"jsonrpc": "2.0", "method": method, "params": params})

    def request(self, method, params):
        self.next_id += 1
        mine = self.next_id
        self.send({"jsonrpc": "2.0", "id": mine, "method": method, "params": params})
        while True:
            message = self.receive()
            if message.get("id") == mine and "method" not in message:
                return message.get("result")
            if "id" in message and "method" in message:
                # A request of the server's own: no answer is needed here.
                self.send({"jsonrpc": "2.0", "id": message["id"], "result": None})

    def show(self, text):
        """Opens the script, or gives the server its new text. The server
        loads a file outside any project from the disk, so it is written
        there too."""
        with open(self.uri[len("file://"):], "w", encoding="utf-8") as f:
            f.write(text)
        self.version += 1
        if self.version == 1:
            self.notify("textDocument/didOpen", {"textDocument": {"uri": self.uri, "languageId": "dovy", "version": 1, "text": text}})
        else:
            self.notify("textDocument/didChange", {"textDocument": {"uri": self.uri, "version": self.version}, "contentChanges": [{"text": text}]})

    def at(self, method, text, offset):
        """`method` at `offset` characters into `text`."""
        self.show(text)
        before = text[:offset]
        line = before.count("\n")
        column = len(before[before.rfind("\n") + 1:].encode("utf-16-le")) // 2
        return self.request(method, {"textDocument": {"uri": self.uri}, "position": {"line": line, "character": column}})


class DovyKernel(Kernel):
    implementation = "dovy"
    implementation_version = "0.1"
    language = "dovy"
    language_version = "0.x"
    language_info = {
        "name": "dovy",
        "mimetype": "text/x-dovy",
        "file_extension": ".dovy",
        "codemirror_mode": "kotlin",
        "pygments_lexer": "kotlin",
    }
    banner = "Dovy: each cell compiled to machine code, the notebook's declarations and values kept from cell to cell."

    def __init__(self, **kwargs):
        super().__init__(**kwargs)
        self.state = tempfile.mkdtemp(prefix="dovy-notebook-")
        self.dovy = os.environ.get("DOVY_EXE") or shutil.which("dovy") or "dovy"
        self.lsp = None
        # The process the cells run in, the program it runs, and whether
        # this system has it: None until the first cell.
        self.session_process = None
        self.host = None
        self.live = None
        # The request whose output the process's is, also between cells.
        self.request = {}

    def _editor(self, code, cursor_pos, method):
        """`method` of `dovy lsp` at the cursor, in the notebook's script."""
        done = subprocess.run(
            [self.dovy, "jupyter", "compose", "--state", self.state, "--cursor", str(cursor_pos)],
            input=code, capture_output=True, text=True,
        )
        if done.returncode != 0:
            return None
        offset, _, text = done.stdout.partition("\n")
        try:
            if self.lsp is None or self.lsp.proc.poll() is not None:
                self.lsp = Lsp(self.dovy, self.state)
            return self.lsp.at(method, text, int(offset))
        except (OSError, EOFError, ValueError):
            self.lsp = None
            return None

    def do_complete(self, code, cursor_pos):
        typed = re.search(r"[A-Za-z0-9_]*$", code[:cursor_pos]).group(0)
        result = self._editor(code, cursor_pos, "textDocument/completion") or {}
        items = result.get("items", []) if isinstance(result, dict) else result
        matches = [i["label"] for i in items if i["label"].startswith(typed)]
        return {
            "status": "ok",
            "matches": matches,
            "cursor_start": cursor_pos - len(typed),
            "cursor_end": cursor_pos,
            "metadata": {"_jupyter_types_experimental": [
                {"text": i["label"], "start": cursor_pos - len(typed), "end": cursor_pos, "signature": i.get("detail", "")}
                for i in items if i["label"].startswith(typed)
            ]},
        }

    def do_inspect(self, code, cursor_pos, detail_level=0, omit_sections=()):
        result = self._editor(code, cursor_pos, "textDocument/hover")
        if not result:
            return {"status": "ok", "found": False, "data": {}, "metadata": {}}
        value = result["contents"]["value"] if isinstance(result.get("contents"), dict) else str(result.get("contents"))
        return {"status": "ok", "found": True, "data": {"text/markdown": value, "text/plain": value}, "metadata": {}}

    def do_shutdown(self, restart):
        if getattr(self, "lsp", None) is not None:
            self.lsp.proc.kill()
        if getattr(self, "session_process", None) is not None:
            self.session_process.close()
        shutil.rmtree(self.state, ignore_errors=True)
        return {"status": "ok", "restart": restart}

    def _send(self, kind, content):
        """A message for the request of the last cell. The process's output
        comes on threads of its own, where `send_response` may not know it."""
        self.session.send(self.iopub_socket, kind, content, self.request, ident=self._topic(kind))

    def _line(self, line, silent):
        if silent:
            return
        if line.startswith(DISPLAY):
            mime, _, data = line[len(DISPLAY):].rstrip("\n").partition(" ")
            raw = base64.b64decode(data)
            value = base64.b64encode(raw).decode() if mime.startswith("image/") and mime != "image/svg+xml" else raw.decode("utf-8", "replace")
            self._send("display_data", {"data": {mime: value}, "metadata": {}})
        else:
            self._send("stream", {"name": "stdout", "text": line})

    def _error(self, text, silent):
        if text and not silent:
            self._send("stream", {"name": "stderr", "text": self._shown(text)})

    def _shown(self, text):
        """`text` without the directory of the kept cells."""
        return text.replace(os.path.join(self.state, ""), "")

    def _ok(self):
        return {"status": "ok", "execution_count": self.execution_count, "payload": [], "user_expressions": {}}

    def _failed(self, text):
        lines = self._shown(text).strip().splitlines()
        return {"status": "error", "execution_count": self.execution_count, "ename": "DovyError", "evalue": lines[0] if lines else "the cell failed", "traceback": []}

    def do_execute(self, code, silent, store_history=True, user_expressions=None, allow_stdin=False):
        self.request = self.get_parent() if hasattr(self, "get_parent") else getattr(self, "_parent_header", {})
        self.silent = silent
        if self.live is None:
            made = self._dovy("host")
            self.live = made.returncode == 0
            self.host = made.stdout.strip()
        try:
            return self._execute_live(code, silent) if self.live else self._execute_again(code, silent)
        except KeyboardInterrupt:
            # While the cell was compiled: nothing of it ran.
            self._error("interrupted\n", silent)
            return self._failed("interrupted")

    def _dovy(self, action, code=""):
        return subprocess.run(
            [self.dovy, "jupyter", action, "--state", self.state],
            input=code, capture_output=True, text=True, encoding="utf-8", env=dict(os.environ, NO_COLOR="1"),
        )

    def _execute_live(self, code, silent):
        """Runs a cell in the notebook's process."""
        built = self._dovy("build", code)
        self._error(built.stderr, silent)
        if built.returncode != 0:
            return self._failed(built.stderr)
        library = built.stdout.strip()
        if not library:
            return self._ok()
        if self.session_process is None:
            self.session_process = Session(self.host, self._output)
        status = self.session_process.run(library)
        errors = "".join(self.session_process.errors)
        if status == "ok":
            count = len(glob.glob(os.path.join(glob.escape(self.state), "cell-*.dovy")))
            os.replace(os.path.join(self.state, "cell.new"), os.path.join(self.state, "cell-%05d.dovy" % (count + 1)))
            os.replace(os.path.join(self.state, "session.new"), os.path.join(self.state, "session"))
            return self._ok()
        if status == "gone":
            self._forget()
            lost = "the notebook's process ended: its values and declarations are gone, run the cells again\n"
            self._error(lost, silent)
            errors = errors or lost
        return self._failed(errors)

    def _output(self, name, text):
        if name == "stdout":
            self._line(text, self.silent)
        else:
            self._error(text, self.silent)

    def _forget(self):
        """Starts afresh, as a restarted kernel does."""
        self.session_process.close()
        self.session_process = None
        for name in ["session", *glob.glob("cell-*.dovy", root_dir=self.state)]:
            path = os.path.join(self.state, name)
            if os.path.exists(path):
                os.remove(path)

    def _execute_again(self, code, silent):
        """Runs the kept cells and then this one, whose output is shown."""
        proc = subprocess.Popen(
            [self.dovy, "jupyter", "cell", "--state", self.state],
            stdin=subprocess.PIPE,
            stdout=subprocess.PIPE,
            stderr=subprocess.PIPE,
            text=True,
            env=dict(os.environ, NO_COLOR="1"),
        )
        errors = []

        def drain():
            errors.append(proc.stderr.read())

        reader = threading.Thread(target=drain)
        reader.start()
        proc.stdin.write(code)
        proc.stdin.close()
        for line in proc.stdout:
            self._line(line, silent)
        status = proc.wait()
        reader.join()
        err = "".join(errors)
        self._error(err, silent)
        return self._ok() if status == 0 else self._failed(err)


if __name__ == "__main__":
    IPKernelApp.launch_instance(kernel_class=DovyKernel)
