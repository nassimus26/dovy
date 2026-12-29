// Copyright (c) 2026 Nassim MOUALEK
// SPDX-License-Identifier: MIT OR Apache-2.0

// Runs a program in a page of a headless Chrome and prints what it prints:
// `node chrome.mjs BROWSER PROGRAM.js`. The program ends the run with
// `main`, or after 30 s.
import { createServer } from "node:http";
import { readFile, mkdtemp, rm } from "node:fs/promises";
import { spawn } from "node:child_process";
import { tmpdir } from "node:os";
import { basename, dirname, extname, join } from "node:path";

const [browser, program] = process.argv.slice(2);
const page = `<!doctype html><body><script type="module">

const lines = [];
await import("./${basename(program)}").then(({ start }) => start({ write: (fd, line) => lines.push(line) })).catch((e) => lines.push(String(e)));
await fetch("/done", { method: "POST", body: lines.join("\\n") });
</script>`;
const types = { ".js": "text/javascript", ".mjs": "text/javascript", ".wasm": "application/wasm" };
let done;
const ended = new Promise((go) => (done = go));
const server = createServer(async (request, response) => {
  const { pathname } = new URL(request.url, "http://localhost");
  if (request.method === "POST") {
    let body = "";
    for await (const part of request.setEncoding("utf8")) body += part;
    response.end();
    return done(body);
  }
  if (pathname === "/") return response.writeHead(200, { "content-type": "text/html" }).end(page);
  try {
    const body = await readFile(join(dirname(program), pathname));
    response.writeHead(200, { "content-type": types[extname(pathname)] ?? "application/octet-stream" }).end(body);
  } catch {
    response.writeHead(404).end();
  }
});
await new Promise((go) => server.listen(0, "127.0.0.1", go));
const profile = await mkdtemp(join(tmpdir(), "dovy-chrome-"));
const address = `http://127.0.0.1:${server.address().port}/`;
const chrome = spawn(browser, ["--headless=new", "--disable-background-networking", "--disable-component-update", `--user-data-dir=${profile}`, "--no-first-run", "--no-sandbox", address], { stdio: "ignore" });
const gone = new Promise((go) => chrome.on("exit", go));
const late = setTimeout(() => done("nothing in 30 s"), 30_000);
console.log(await ended);
clearTimeout(late);
chrome.kill();
await gone;
server.close();
server.closeAllConnections();
await rm(profile, { recursive: true, force: true, maxRetries: 5 }).catch(() => {});
