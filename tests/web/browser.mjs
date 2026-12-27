// Copyright (c) 2026 Nassim MOUALEK
// SPDX-License-Identifier: MIT OR Apache-2.0

// Runs `browser.dovy` with a server for its requests.
import { createServer } from "node:http";
import { pathToFileURL } from "node:url";

const server = createServer(async (request, response) => {
  let body = "";
  for await (const part of request) body += part;
  if (request.url !== "/hello") return response.writeHead(404).end();
  response.writeHead(200, { "content-type": "text/plain" }).end(`${request.method} ${request.headers["x-name"]} ${body}`);
});
await new Promise((go) => server.listen(0, "127.0.0.1", go));
globalThis.base = `http://127.0.0.1:${server.address().port}`;
globalThis.later = (ms, value) =>
  new Promise((go, no) => setTimeout(() => (value === undefined ? no(new Error("too late")) : go(value)), ms));
globalThis.callIt = async (f, x) => (await f(x)) + 0.5;

const { start } = await import(pathToFileURL(process.argv[2]));
try {
  await start({ write: (fd, line) => console.log(line) });
} finally {
  server.close();
  server.closeAllConnections();
}
