# Copyright (c) 2026 Nassim MOUALEK
# SPDX-License-Identifier: MIT OR Apache-2.0
"""The web service of bench/web in Python with FastAPI, as its documentation
advises for speed: answers of a declared type, which Pydantic writes as JSON,
uvicorn with uvloop and httptools, and asyncpg with its pool. One process for
each processor core."""

import os
from contextlib import asynccontextmanager
from random import randint, sample

import asyncpg
import uvicorn
from fastapi import FastAPI
from pydantic import BaseModel

ROWS = 10000
READ = "select id, random_number from world where id = $1"
WRITE = "update world set random_number = w.n from unnest($1::int[], $2::int[]) w(id, n) where world.id = w.id"


class Message(BaseModel):
    message: str


class World(BaseModel):
    id: int
    randomNumber: int


async def keep(connection):
    """Nothing to undo when a connection is given back."""


@asynccontextmanager
async def lifespan(app):
    """Opens the pool of this process, before its first request."""
    async with asyncpg.create_pool(host="127.0.0.1", port=int(os.environ["DB_PORT"]), user="bench", database="bench",
                                   ssl=False, min_size=16, max_size=16, reset=keep) as app.state.pool:
        yield


app = FastAPI(lifespan=lifespan)


def wanted(n):
    return min(max(n, 1), 500)


def world(row):
    return World(id=row[0], randomNumber=row[1])


@app.get("/json")
async def json() -> Message:
    return Message(message="Hello, World!")


@app.get("/db")
async def db() -> World:
    async with app.state.pool.acquire() as c:
        return world(await c.fetchrow(READ, randint(1, ROWS)))


@app.get("/queries")
async def queries(n: int = 1) -> list[World]:
    async with app.state.pool.acquire() as c:
        return [world(r) for r in await c.fetchmany(READ, [(randint(1, ROWS),) for _ in range(wanted(n))])]


@app.get("/updates")
async def updates(n: int = 1) -> list[World]:
    """Reads the rows, gives each a new number, and writes them in one
    statement."""
    ids = sorted(sample(range(1, ROWS + 1), wanted(n)))
    async with app.state.pool.acquire() as c:
        found = [World(id=r[0], randomNumber=randint(1, ROWS)) for r in await c.fetchmany(READ, [(i,) for i in ids])]
        await c.execute(WRITE, ids, [w.randomNumber for w in found])
    return found


if __name__ == "__main__":
    uvicorn.run("main:app", host="127.0.0.1", port=int(os.environ["PORT"]), workers=len(os.sched_getaffinity(0)),
                loop="uvloop", http="httptools", access_log=False, log_level="warning")
