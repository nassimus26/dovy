# Copyright (c) 2026 Nassim MOUALEK
# SPDX-License-Identifier: MIT OR Apache-2.0

# channels in Python at its best: asyncio's tasks and its bounded queue, which
# need no lock, and no wait while there is something to read or room to write.

import asyncio
import sys


async def stage(inp, out):
    while True:
        v = inp.get_nowait() if not inp.empty() else await inp.get()
        if v is not None:
            v += 1
        if out.full():
            await out.put(v)
        else:
            out.put_nowait(v)
        if v is None:
            return


async def produce(out, size):
    for i in range(size):
        if out.full():
            await out.put(i)
        else:
            out.put_nowait(i)
    await out.put(None)


async def main():
    size = int(sys.argv[1]) if len(sys.argv) > 1 else 1000
    chans = [asyncio.Queue(64) for _ in range(5)]
    tasks = [asyncio.create_task(stage(a, b)) for a, b in zip(chans, chans[1:])]
    tasks.append(asyncio.create_task(produce(chans[0], size)))
    last = chans[4]
    total = 0
    while (v := last.get_nowait() if not last.empty() else await last.get()) is not None:
        total += v
    print(total)


asyncio.run(main())
