# Copyright (c) 2026 Nassim MOUALEK
# SPDX-License-Identifier: MIT OR Apache-2.0
#
# The Dovy kernel for Jupyter, written by `dovy jupyter install` next to
# kernel.json. ipykernel carries the messaging protocol; each cell is run
# by `dovy jupyter cell`, which keeps the notebook's cells in a directory
# of its own for as long as the kernel lives. Lines the cell prints that
# start with "\x1edovy-display <mime> <base64>" become rich output (the
# `jupyter` package writes them); everything else is the cell's text.

import base64
import os
import shutil
import subprocess
import sys
import tempfile
import threading

from ipykernel.kernelapp import IPKernelApp
from ipykernel.kernelbase import Kernel

DISPLAY = "\x1edovy-display "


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

    def do_shutdown(self, restart):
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
