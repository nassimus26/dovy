# Copyright (c) 2026 Nassim MOUALEK
# SPDX-License-Identifier: MIT OR Apache-2.0

# tasks in Python, written as main.dovy is: SIZE lightweight tasks, one per
# job, each computing the Collatz length of its number and sending it on a
# bounded queue of 1024, while the main task receives every result. The
# tasks are asyncio tasks, Python's lightweight tasks.

import asyncio
import sys


def collatz(n):
    steps = 0
    while n != 1:
        n = n // 2 if n % 2 == 0 else 3 * n + 1
        steps += 1
    return steps


async def job(i, results):
    await results.put(collatz(i + 1))


async def main():
    size = int(sys.argv[1]) if len(sys.argv) > 1 else 1000
    results = asyncio.Queue(1024)

    async def spawn():
        for i in range(size):
            asyncio.ensure_future(job(i, results))
            if i % 1024 == 1023:
                await asyncio.sleep(0)

    spawner = asyncio.ensure_future(spawn())
    total = longest = 0
    for _ in range(size):
        steps = await results.get()
        total += steps
        if steps > longest:
            longest = steps
    await spawner
    print(total, longest)


asyncio.run(main())
