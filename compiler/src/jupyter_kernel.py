# Copyright (c) 2026 Nassim MOUALEK
# SPDX-License-Identifier: MIT OR Apache-2.0
#
# The Dovy kernel for Jupyter, written by `dovy jupyter install` next to
# kernel.json. ipykernel carries the messaging protocol; each cell is run
# by `dovy jupyter cell`, which keeps the notebook's cells in a directory
# of its own for as long as the kernel lives. Lines the cell prints that
# start with "\x1edovy-display <mime> <base64>" become rich output (the
# `jupyter` package writes them); everything else is the cell's text.
# Completion and inspection come from `dovy lsp`, run for as long as the
# kernel lives, over the script `dovy jupyter compose` makes of the kept
# cells and the cell being written.

import base64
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
    banner = "Dovy: each cell compiled with Cranelift, the notebook's declarations and values kept from cell to cell."

    def __init__(self, **kwargs):
        super().__init__(**kwargs)
        self.state = tempfile.mkdtemp(prefix="dovy-notebook-")
        self.dovy = os.environ.get("DOVY_EXE") or shutil.which("dovy") or "dovy"
        self.lsp = None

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
        shutil.rmtree(self.state, ignore_errors=True)
        return {"status": "ok", "restart": restart}

    def _line(self, line, silent):
        if silent:
            return
        if line.startswith(DISPLAY):
            mime, _, data = line[len(DISPLAY):].rstrip("\n").partition(" ")
            raw = base64.b64decode(data)
            value = base64.b64encode(raw).decode() if mime.startswith("image/") and mime != "image/svg+xml" else raw.decode("utf-8", "replace")
            self.send_response(self.iopub_socket, "display_data", {"data": {mime: value}, "metadata": {}})
        else:
            self.send_response(self.iopub_socket, "stream", {"name": "stdout", "text": line})

    def do_execute(self, code, silent, store_history=True, user_expressions=None, allow_stdin=False):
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
        err = "".join(errors).replace(os.path.join(self.state, ""), "")
        if status == 0:
            if err and not silent:
                self.send_response(self.iopub_socket, "stream", {"name": "stderr", "text": err})
            return {"status": "ok", "execution_count": self.execution_count, "payload": [], "user_expressions": {}}
        if not silent:
            self.send_response(self.iopub_socket, "stream", {"name": "stderr", "text": err})
        return {"status": "error", "execution_count": self.execution_count, "ename": "DovyError", "evalue": err.strip().splitlines()[0] if err.strip() else "the cell failed", "traceback": []}


if __name__ == "__main__":
    IPKernelApp.launch_instance(kernel_class=DovyKernel)
