#!/usr/bin/env node
// Copyright (c) 2026 Nassim MOUALEK
// SPDX-License-Identifier: MIT OR Apache-2.0
//
// Drives `dovy lsp` over stdio as the editor plugins do, with no editor:
// initialize, open a project file holding a type error, expect the error in
// publishDiagnostics, fix it with didChange, expect the diagnostics cleared,
// then hover and semantic tokens, shutdown and exit.
//
// Usage: node editors/test/lsp-roundtrip.mjs [path/to/dovy]
// The binary defaults to $DOVY, then target/release/dovy, then target/debug/dovy.

import { spawn } from "node:child_process";
import { existsSync, mkdtempSync, mkdirSync, rmSync, writeFileSync } from "node:fs";
import { tmpdir } from "node:os";
import { dirname, join, resolve } from "node:path";
import { fileURLToPath, pathToFileURL } from "node:url";

const repo = resolve(dirname(fileURLToPath(import.meta.url)), "..", "..");
const dovy =
  process.argv[2] ??
  process.env.DOVY ??
  [join(repo, "target", "release", "dovy"), join(repo, "target", "debug", "dovy")].find(existsSync);
if (!dovy || !existsSync(dovy)) {
  console.error("no dovy binary: build it with `cargo build --release -p dovy_cli` or pass its path");
  process.exit(2);
}

const BAD = `fun main() {
    let x: Int = "hello"
    print(x)
}
`;
const GOOD = `fun main() {
    let x: Int = 42
    print(x)
}
`;

const dir = mkdtempSync(join(tmpdir(), "dovy-lsp-"));
mkdirSync(join(dir, "src"));
writeFileSync(join(dir, "dovy.toml"), `[package]\nname = "roundtrip"\nversion = "0.1.0"\n`);
writeFileSync(join(dir, "src", "main.dovy"), BAD);
const fileUri = pathToFileURL(join(dir, "src", "main.dovy")).href;

const server = spawn(dovy, ["lsp"], { cwd: dir, stdio: ["pipe", "pipe", "inherit"] });
let buffer = Buffer.alloc(0);
const waiting = [];
const seen = [];

server.stdout.on("data", (chunk) => {
  buffer = Buffer.concat([buffer, chunk]);
  for (;;) {
    const end = buffer.indexOf("\r\n\r\n");
    if (end < 0) return;
    const header = buffer.subarray(0, end).toString("ascii");
    const m = /Content-Length:\s*(\d+)/i.exec(header);
    if (!m) throw new Error(`bad header: ${header}`);
    const length = Number(m[1]);
    if (buffer.length < end + 4 + length) return;
    const message = JSON.parse(buffer.subarray(end + 4, end + 4 + length).toString("utf8"));
    buffer = buffer.subarray(end + 4 + length);
    seen.push(message);
    deliver();
  }
});

function deliver() {
  for (let i = 0; i < waiting.length; i++) {
    const w = waiting[i];
    const j = seen.findIndex(w.match);
    if (j >= 0) {
      const [message] = seen.splice(j, 1);
      waiting.splice(i--, 1);
      clearTimeout(w.timer);
      w.resolve(message);
    }
  }
}

function waitFor(what, match, ms = 60000) {
  return new Promise((resolve, reject) => {
    const w = { match, resolve, timer: setTimeout(() => reject(new Error(`timed out waiting for ${what}`)), ms) };
    waiting.push(w);
    deliver();
  });
}

function send(message) {
  const body = Buffer.from(JSON.stringify({ jsonrpc: "2.0", ...message }), "utf8");
  server.stdin.write(`Content-Length: ${body.length}\r\n\r\n`);
  server.stdin.write(body);
}

let nextId = 0;
async function request(method, params) {
  const id = ++nextId;
  send({ id, method, params });
  const reply = await waitFor(method, (m) => m.id === id && m.method === undefined);
  if (reply.error) throw new Error(`${method} failed: ${JSON.stringify(reply.error)}`);
  return reply.result;
}
const notify = (method, params) => send({ method, params });
const diagnostics = () =>
  waitFor("publishDiagnostics", (m) => m.method === "textDocument/publishDiagnostics" && m.params.uri === fileUri).then(
    (m) => m.params.diagnostics,
  );

// Requests from the server (workspace/configuration, registerCapability...)
// get an empty answer, as an editor without those features gives.
setInterval(() => {
  const j = seen.findIndex((m) => m.id !== undefined && m.method !== undefined);
  if (j >= 0) {
    const [m] = seen.splice(j, 1);
    send({ id: m.id, result: m.method === "workspace/configuration" ? m.params.items.map(() => null) : null });
  }
}, 20).unref();

function check(condition, message) {
  if (!condition) throw new Error(message);
  console.log(`ok - ${message}`);
}

try {
  const init = await request("initialize", {
    processId: process.pid,
    clientInfo: { name: "dovy-editors-roundtrip" },
    rootUri: pathToFileURL(dir).href,
    workspaceFolders: [{ uri: pathToFileURL(dir).href, name: "roundtrip" }],
    capabilities: {
      general: { positionEncodings: ["utf-16"] },
      textDocument: {
        publishDiagnostics: { relatedInformation: true },
        hover: { contentFormat: ["markdown", "plaintext"] },
        semanticTokens: { requests: { full: true }, tokenTypes: [], tokenModifiers: [], formats: ["relative"] },
        synchronization: { didSave: true },
      },
    },
  });
  check(init.capabilities?.textDocumentSync !== undefined, "initialize: the server announces text synchronization");
  check(init.capabilities?.hoverProvider, "initialize: the server announces hover");
  notify("initialized", {});

  notify("textDocument/didOpen", { textDocument: { uri: fileUri, languageId: "dovy", version: 1, text: BAD } });
  let diags = await diagnostics();
  check(diags.length >= 1, `didOpen: ${diags.length} diagnostic(s) published for the type error`);
  const error = diags.find((d) => d.severity === 1);
  check(error !== undefined && error.range.start.line === 1, `the error is on line 2: "${error?.message}"`);

  notify("textDocument/didChange", {
    textDocument: { uri: fileUri, version: 2 },
    contentChanges: [{ text: GOOD }],
  });
  for (;;) {
    diags = await diagnostics();
    if (diags.every((d) => d.severity !== 1)) break;
  }
  check(true, "didChange: the error is gone after the fix");

  const hover = await request("textDocument/hover", { textDocument: { uri: fileUri }, position: { line: 1, character: 8 } });
  const hoverText = JSON.stringify(hover?.contents ?? "");
  check(hoverText.includes("Int"), `hover on x shows its type: ${hoverText.slice(0, 80)}`);

  if (init.capabilities?.semanticTokensProvider) {
    const tokens = await request("textDocument/semanticTokens/full", { textDocument: { uri: fileUri } });
    check(Array.isArray(tokens?.data) && tokens.data.length > 0, `semantic tokens: ${tokens.data.length / 5} tokens`);
  }

  await request("shutdown", null);
  notify("exit", null);
  const code = await new Promise((resolve) => server.on("exit", resolve));
  check(code === 0, "shutdown and exit: the server stops cleanly");
  console.log("lsp round trip passed");
} catch (e) {
  console.error(`not ok - ${e.message}`);
  server.kill();
  process.exitCode = 1;
} finally {
  rmSync(dir, { recursive: true, force: true });
}
