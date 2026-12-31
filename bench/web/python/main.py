# Copyright (c) 2026 Nassim MOUALEK
# SPDX-License-Identifier: MIT OR Apache-2.0
"""The web service of bench/web in Python: Granian through its own interface,
RSGI, uvloop, and asyncpg with its pool. One process for each processor
core."""

import asyncio
import os
from random import randint, sample

import asyncpg
import orjson
from granian import Granian
from granian.constants import Interfaces, Loops

ROWS = 10000
READ = "select id, random_number from world where id = $1"
WRITE = "update world set random_number = w.n from unnest($1::int[], $2::int[]) w(id, n) where world.id = w.id"
HEADERS = [("content-type", "application/json")]


def wanted(query):
    n = query[2:]
    return min(max(int(n), 1), 500) if n.isdigit() else 1


def world(row):
    return {"id": row[0], "randomNumber": row[1]}


class App:
    def __rsgi_init__(self):
        """Opens the pool of this process, before its first request."""
        self.pool = asyncio.get_event_loop().run_until_complete(asyncpg.create_pool(
            host="127.0.0.1", port=int(os.environ["DB_PORT"]), user="bench", database="bench", ssl=False,
            min_size=16, max_size=16, reset=self.keep))

    async def keep(self, connection):
        """Nothing to undo when a connection is given back."""

    async def json(self, query):
        return {"message": "Hello, World!"}

    async def db(self, query):
        async with self.pool.acquire() as c:
            return world(await c.fetchrow(READ, randint(1, ROWS)))

    async def queries(self, query):
        async with self.pool.acquire() as c:
            return [world(r) for r in await c.fetchmany(READ, [(randint(1, ROWS),) for _ in range(wanted(query))])]

    async def updates(self, query):
        """Reads the rows, gives each a new number, and writes them in one
        statement."""
        ids = sorted(sample(range(1, ROWS + 1), wanted(query)))
        async with self.pool.acquire() as c:
            found = [world(r) for r in await c.fetchmany(READ, [(i,) for i in ids])]
            for w in found:
                w["randomNumber"] = randint(1, ROWS)
            await c.execute(WRITE, ids, [w["randomNumber"] for w in found])
        return found

    ROUTES = {"/json": json, "/db": db, "/queries": queries, "/updates": updates}

    async def __rsgi__(self, scope, protocol):
        route = self.ROUTES.get(scope.path)
        if route is None:
            protocol.write(404, [])
            return
        protocol.write_bytes(200, HEADERS, orjson.dumps(await route(self, scope.query_string)))


app = App()

if __name__ == "__main__":
    Granian("main:app", address="127.0.0.1", port=int(os.environ["PORT"]), interface=Interfaces.RSGI, loop=Loops.uvloop,
            workers=len(os.sched_getaffinity(0)), log_enabled=False).serve()
