// Copyright (c) 2026 Nassim MOUALEK
// SPDX-License-Identifier: MIT OR Apache-2.0

// Checks Debug Test and the Run | Debug links: how the words of debugged
// tests are read, where a `main` is found, and, with a `dovy` (DOVY) and
// lldb-dap, whole sessions: the Debug profile of the Testing view against
// the real `dovy dap`, with the few parts of the editor it uses played by
// this script.

import assert from "node:assert/strict";
import { execFileSync, spawn } from "node:child_process";
import fs from "node:fs";
import { createRequire } from "node:module";
import os from "node:os";
import path from "node:path";
import { fileURLToPath } from "node:url";

const here = path.dirname(fileURLToPath(import.meta.url));
const dir = fs.realpathSync(fs.mkdtempSync(path.join(os.tmpdir(), "dovy-debugging-")));
process.on("exit", () => fs.rmSync(dir, { recursive: true, force: true }));
const bundled = (source, format) => {
  const out = path.join(dir, `${path.basename(source, ".ts")}.${format === "esm" ? "mjs" : "cjs"}`);
  execFileSync(path.join(here, "..", "node_modules", ".bin", process.platform === "win32" ? "esbuild.cmd" : "esbuild"), [
    path.join(here, "..", "src", source),
    "--bundle",
    `--format=${format}`,
    "--platform=node",
    "--external:vscode",
    `--outfile=${out}`,
    "--log-level=warning",
  ], { shell: process.platform === "win32" });
  return out;
};

const { TestResults, mainLine } = await import(`file://${bundled("debugging.ts", "esm")}`);
const said =
  "hello\r\ntest `adds` passed (12 ms)\r\ntest `is `odd`` failed (3 ms)\nassertion failed\n  at f  a.dovy:2\ntest `last` failed (0 ms)\nerror: no";
const expected = [
  { name: "adds", passed: true, durationMs: 12, details: "" },
  { name: "is `odd`", passed: false, durationMs: 3, details: "assertion failed\n  at f  a.dovy:2" },
  { name: "last", passed: false, durationMs: 0, details: "error: no" },
];
for (const size of [1, 7, said.length]) {
  const results = new TestResults();
  const ended = [];
  for (let i = 0; i < said.length; i += size) ended.push(...results.push(said.slice(i, i + size)));
  assert.deepEqual([...ended, ...results.end()], expected);
}
assert.equal(mainLine("import fs\r\n\r\nfun main(args: List<String>) {\r\n}\r\n"), 2);
assert.equal(mainLine("pub fun main() {}\n"), 0);
assert.equal(mainLine("// fun main() {}\nfun mainly() {}\nclass A {\n    fun main() {}\n}\n"), undefined);

const lldb = (process.env.PATH ?? "").split(path.delimiter).some((d) => d !== "" && fs.existsSync(path.join(d, "lldb-dap")));
if (!process.env.DOVY || !lldb) {
  console.log("debugging: ok (without sessions: they need DOVY and lldb-dap)");
  process.exit(0);
}

const root = path.join(dir, "shop");
const main = path.join(root, "src", "main.dovy");
fs.mkdirSync(path.dirname(main), { recursive: true });
fs.writeFileSync(path.join(root, "dovy.toml"), '[package]\nname = "shop"\nversion = "0.1.0"\n');
fs.writeFileSync(
  main,
  'fun twice(n: Int): Int {\n    return n * 2\n}\n\ntest "doubles" {\n    let n = 21\n    assert(twice(n) == 42)\n}\n\ntest "is wrong" {\n    assert(twice(2) == 5)\n}\n\nfun main() {\n    print(twice(1))\n}\n',
);

// The parts of `vscode` that testing.ts uses.
class Emitter {
  handlers = new Set();
  event = (f) => {
    this.handlers.add(f);
    return { dispose: () => this.handlers.delete(f) };
  };
  fire(e) {
    for (const f of [...this.handlers]) f(e);
  }
}
class Items extends Map {
  add(item) {
    this.set(item.id, item);
  }
  replace(items) {
    this.clear();
    for (const i of items) this.add(i);
  }
  forEach(f) {
    for (const i of this.values()) f(i);
  }
}
const uri = (fsPath) => ({ fsPath, toString: () => `file://${fsPath}` });
const marks = [];
const profiles = [];
const stops = [];
const trackers = new Set();
const began = new Emitter();
const over = new Emitter();
const nothing = () => ({ dispose() {} });

/** One session, as the editor leads it; it goes on from each stop. */
function startDebugging(_folder, configuration, options) {
  assert.ok(options.testRun, "the session belongs to the test run");
  const session = { configuration };
  const watching = [...trackers].map((t) => t.createDebugAdapterTracker(session)).filter(Boolean);
  const child = spawn(process.env.DOVY, ["dap"], { cwd: configuration.cwd, stdio: ["pipe", "pipe", "ignore"] });
  let seq = 0;
  const waiting = new Map();
  const ask = (command, args = {}) =>
    new Promise((resolve) => {
      waiting.set(++seq, resolve);
      const body = JSON.stringify({ seq, type: "request", command, arguments: args });
      child.stdin.write(`Content-Length: ${Buffer.byteLength(body)}\r\n\r\n${body}`);
    });
  child.stdin.on("error", () => {});
  child.on("close", () => over.fire(session));
  return new Promise((resolve) => {
    const on = async (m) => {
      for (const w of watching) w.onDidSendMessage(m);
      if (m.type === "response") {
        waiting.get(m.request_seq)?.(m);
        if (m.command === "launch" && !m.success) {
          child.stdin.end();
          resolve(false);
        }
      } else if (m.event === "initialized") {
        began.fire(session);
        resolve(true);
        await ask("setBreakpoints", { source: { path: main }, breakpoints: [{ line: 7 }] });
        await ask("setExceptionBreakpoints", { filters: ["failures"] });
        void ask("configurationDone");
      } else if (m.event === "stopped") {
        const threadId = m.body.threadId;
        const trace = await ask("stackTrace", { threadId, startFrame: 0, levels: 1 });
        const frame = trace.body.stackFrames[0];
        const n = await ask("evaluate", { expression: "n + 1", frameId: frame.id, context: "watch" });
        stops.push([m.body.reason, m.body.text, frame.line, n.success ? n.body.result : undefined]);
        void ask("continue", { threadId });
      } else if (m.event === "terminated") {
        void ask("disconnect");
        child.stdin.end();
      }
    };
    let rest = Buffer.alloc(0);
    child.stdout.on("data", (chunk) => {
      rest = Buffer.concat([rest, chunk]);
      for (;;) {
        const head = rest.indexOf("\r\n\r\n");
        if (head < 0) return;
        const length = Number(/Content-Length: (\d+)/.exec(rest.subarray(0, head).toString())[1]);
        if (rest.length < head + 4 + length) return;
        const m = JSON.parse(rest.subarray(head + 4, head + 4 + length).toString());
        rest = rest.subarray(head + 4 + length);
        void on(m);
      }
    });
    void ask("initialize", { adapterID: "dovy", pathFormat: "path" }).then(() => void ask("launch", configuration));
  });
}

const run = {
  appendOutput() {},
  end: () => marks.push(["end"]),
  started: (i) => marks.push(["started", i.label]),
  passed: (i) => marks.push(["passed", i.label]),
  failed: (i, m) => marks.push(["failed", i.label, m.message.split("\n")[0]]),
  skipped: (i) => marks.push(["skipped", i.label]),
  errored: (i, m) => marks.push(["errored", i.label, m.message]),
};
const editor = {
  TestRunProfileKind: { Run: 1, Debug: 2 },
  TestRunRequest: class {
    constructor(include) {
      this.include = include;
    }
  },
  TestMessage: class {
    constructor(message) {
      this.message = message;
    }
  },
  CancellationTokenSource: class {
    token = { isCancellationRequested: false, onCancellationRequested: nothing };
    dispose() {}
  },
  Range: class {},
  Location: class {},
  Uri: { file: uri },
  tests: {
    createTestController: () => ({
      items: new Items(),
      createRunProfile: (label, kind, handler) => profiles.push({ label, kind, handler }),
      createTestItem(id, label, at) {
        const children = new Items();
        const item = { id, label, uri: at, children };
        children.add = (child) => children.set(child.id, Object.assign(child, { parent: item }));
        return item;
      },
      createTestRun: () => run,
    }),
  },
  workspace: {
    workspaceFolders: [{ uri: uri(root) }],
    createFileSystemWatcher: () => ({ onDidCreate() {}, onDidChange() {}, onDidDelete() {}, dispose() {} }),
    onDidChangeTextDocument: nothing,
    findFiles: async () => [uri(main)],
    fs: { readFile: async (u) => fs.readFileSync(u.fsPath) },
    asRelativePath: (u) => path.relative(root, u.fsPath),
    getWorkspaceFolder: () => undefined,
    saveAll: async () => true,
  },
  debug: {
    registerDebugAdapterTrackerFactory: (_type, t) => {
      trackers.add(t);
      return { dispose: () => trackers.delete(t) };
    },
    onDidStartDebugSession: began.event,
    onDidTerminateDebugSession: over.event,
    startDebugging,
    stopDebugging: async () => {},
  },
};
const Module = createRequire(import.meta.url)("node:module");
const load = Module._load;
Module._load = (name, ...rest) => (name === "vscode" ? editor : load(name, ...rest));
const { DovyTests } = createRequire(import.meta.url)(bundled("testing.ts", "cjs"));

const tests = new DovyTests(() => process.env.DOVY, () => ({}), {});
await tests.discover();
const taken = () => [marks.splice(0), stops.splice(0)];
assert.equal(profiles.filter((p) => p.kind === editor.TestRunProfileKind.Debug).length, 1);

assert.deepEqual(await tests.debugTest(uri(main), "doubles"), { passed: ["doubles"], failed: [], skipped: [] });
assert.deepEqual(taken(), [[["started", "doubles"], ["passed", "doubles"], ["end"]], [["breakpoint", undefined, 7, "22"]]]);

await tests.debugTest(uri(main), "is wrong");
const [[, failed], [stopped]] = taken();
assert.equal(failed[0], "failed");
assert.match(failed[2], /assertion failed/);
assert.deepEqual([stopped[0], stopped[2]], ["exception", 11]);
assert.match(stopped[1], /assertion failed/);

// The whole project, in one session.
await tests.debug(new editor.TestRunRequest(undefined), new editor.CancellationTokenSource().token);
assert.deepEqual(tests.summary(), { passed: ["doubles"], failed: ["is wrong"], skipped: [] });
taken();

// A program that does not compile says so on the test.
fs.appendFileSync(main, "\nfun broken(): Int = missing\n");
await tests.debugTest(uri(main), "doubles");
assert.match(taken()[0][1].join(" "), /errored doubles the program does not compile/);
assert.equal(trackers.size + began.handlers.size + over.handlers.size, 0, "nothing keeps listening");
console.log("debugging: ok");
