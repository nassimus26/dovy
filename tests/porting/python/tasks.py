# Copyright (c) 2026 Nassim MOUALEK
# SPDX-License-Identifier: MIT OR Apache-2.0

# asyncio: coroutines awaited in order, gathered at once, a queue between
# a producer and a consumer, and a timeout.

import asyncio


async def fetch(name, delay):
    await asyncio.sleep(delay)
    return f"{name}:{len(name)}"


async def producer(queue, n):
    for i in range(n):
        await queue.put(i * i)
    await queue.put(None)


async def consumer(queue):
    total = 0
    while True:
        item = await queue.get()
        if item is None:
            return total
        total += item


async def main():
    first = await fetch("alpha", 0.01)
    print(first)
    results = await asyncio.gather(fetch("b", 0.03), fetch("gamma", 0.01), fetch("de", 0.02))
    print(results)
    queue = asyncio.Queue(maxsize=2)
    _, total = await asyncio.gather(producer(queue, 5), consumer(queue))
    print(total)
    try:
        await asyncio.wait_for(fetch("slow", 1.0), timeout=0.05)
    except asyncio.TimeoutError:
        print("timed out")


asyncio.run(main())
