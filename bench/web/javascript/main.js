// Copyright (c) 2026 Nassim MOUALEK
// SPDX-License-Identifier: MIT OR Apache-2.0

// The web service of bench/web in JavaScript: Node's own HTTP server, and
// Postgres.js, which sends the statements that wait together. One process
// for each processor core.

"use strict";

const cluster = require("node:cluster");
const http = require("node:http");
const os = require("node:os");
const { default: postgres } = require("postgres");

const ROWS = 10000;
const cores = os.availableParallelism();

if (cores > 1 && cluster.isPrimary) {
  for (let i = 0; i < cores; i++) cluster.fork();
} else {
  serve();
}

function serve() {
  const sql = postgres({
    host: "127.0.0.1", port: Number(process.env.DB_PORT), user: "bench", database: "bench",
    max: 8, max_pipeline: 1000, fetch_types: false,
  });
  const randomId = () => 1 + Math.floor(Math.random() * ROWS);
  const find = async (id) => (await sql`select id, random_number as "randomNumber" from world where id = ${id}`)[0];

  // Every statement is sent before the first answer is awaited.
  const findAll = (ids) => Promise.all(ids.map(find));

  // Reads the rows, gives each a new number, and writes them in one
  // statement.
  async function change(n) {
    const chosen = new Set();
    while (chosen.size < n) chosen.add(randomId());
    const ids = [...chosen].sort((a, b) => a - b);
    const found = await findAll(ids);
    for (const w of found) w.randomNumber = randomId();
    const numbers = found.map((w) => w.randomNumber);
    await sql`update world set random_number = w.n
      from unnest(${`{${ids}}`}::text::int[], ${`{${numbers}}`}::text::int[]) w(id, n) where world.id = w.id`;
    return found;
  }

  const wanted = (query) => Math.min(Math.max(Number.parseInt(query.slice(2), 10) || 1, 1), 500);

  function answer(url) {
    const at = url.indexOf("?");
    const path = at < 0 ? url : url.slice(0, at), query = at < 0 ? "" : url.slice(at + 1);
    switch (path) {
      case "/db": return find(randomId());
      case "/queries": return findAll(Array.from({ length: wanted(query) }, randomId));
      case "/updates": return change(wanted(query));
      default: return Promise.reject(new Error("not found"));
    }
  }

  function send(response, status, value) {
    const body = JSON.stringify(value);
    response.writeHead(status, { "Content-Type": "application/json", "Content-Length": Buffer.byteLength(body) });
    response.end(body);
  }

  http.createServer((request, response) => {
    if (request.url === "/json") {
      send(response, 200, { message: "Hello, World!" });
      return;
    }
    answer(request.url).then((x) => send(response, 200, x), (e) => send(response, 500, { error: e.message }));
  }).listen(Number(process.env.PORT), "127.0.0.1");
}
