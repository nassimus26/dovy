# Copyright (c) 2026 Nassim MOUALEK
# SPDX-License-Identifier: MIT OR Apache-2.0

# channels in Python, written as main.dovy is: threads and bounded queues,
# with None for the end.

import queue
import sys
import threading


def stage(inp, out):
    while (v := inp.get()) is not None:
        out.put(v + 1)
    out.put(None)


def main():
    size = int(sys.argv[1]) if len(sys.argv) > 1 else 1000
    first = queue.Queue(64)
    last = first
    for _ in range(4):
        nxt = queue.Queue(64)
        threading.Thread(target=stage, args=(last, nxt), daemon=True).start()
        last = nxt

    def produce():
        for i in range(size):
            first.put(i)
        first.put(None)

    threading.Thread(target=produce, daemon=True).start()
    total = 0
    while (v := last.get()) is not None:
        total += v
    print(total)


main()
