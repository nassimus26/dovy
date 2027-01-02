// Copyright (c) 2026 Nassim MOUALEK
// SPDX-License-Identifier: MIT OR Apache-2.0

// Checks Run with Profiling without an editor: the commands, the messages
// and the places. With a `dovy` (DOVY) that has `dovy-monitor` beside it, a
// real program is built, recorded, and read back as the editor does it.

import assert from "node:assert/strict";
import { execFileSync, spawnSync } from "node:child_process";
import fs from "node:fs";
import os from "node:os";
import path from "node:path";
import { fileURLToPath } from "node:url";

const here = path.dirname(fileURLToPath(import.meta.url));
const out = path.join(os.tmpdir(), `dovy-recording-${process.pid}.mjs`);
execFileSync(path.join(here, "..", "node_modules", ".bin", process.platform === "win32" ? "esbuild.cmd" : "esbuild"), [
  path.join(here, "..", "src", "recording.ts"),
  "--format=esm",
  "--platform=node",
  `--outfile=${out}`,
  "--log-level=warning",
], { shell: process.platform === "win32" });
const r = await import(`file://${out}`);
fs.rmSync(out);

assert.deepEqual(r.KINDS.map((k) => k.id), ["cpu", "wall", "memory", "locks"]);
const [cpu, , , locks] = r.KINDS;

// The debugger records when its adapter says so, which one up to 0.5.8 does not.
const initialized = (body) => ({ type: "response", command: "initialize", success: true, body });
assert.deepEqual(r.debuggerKinds(initialized({ dovyProfileKinds: ["cpu", "wall"] })), ["cpu", "wall"]);
assert.equal(r.debuggerKinds(initialized({ supportsConfigurationDoneRequest: true })), undefined);
assert.equal(r.debuggerKinds(initialized(undefined)), undefined);
assert.equal(r.debuggerKinds({ type: "event", event: "initialized" }), undefined);
assert.match(r.kindInDebugger(cpu).detail, /99 samples/);
assert.equal(r.kindInDebugger(locks), locks);

// The toolchains are told apart.
assert.equal(r.problem("usage:\n  dovy profile KIND [options] -- PROGRAM [ARGUMENTS]"), undefined);
const missing = "error: `dovy profile` runs `dovy-monitor`, which is not beside `dovy` nor on PATH: it ships in the release archives";
assert.match(r.problem(missing, "linux"), /^dovy-monitor is missing/);
assert.match(r.exportError(missing, "darwin"), /^dovy-monitor is missing/);
// No release has it for Windows, so no other toolchain is proposed there.
assert.equal(r.problem(missing, "win32"), r.NOT_ON_WINDOWS);
assert.equal(r.exportError(missing, "win32"), r.NOT_ON_WINDOWS);
// 0.5.7 attaches to a running program only, and 0.1 has no profiler.
assert.match(r.problem("usage:\n  dovy profile cpu PID [--for 30s]", "linux"), /0\.5\.8/);
assert.match(r.problem("error: unrecognized subcommand 'profile'", "linux"), /0\.5\.8/);
assert.equal(r.exportError("error: a.dovyrec is no recording\n"), "a.dovyrec is no recording");

// The commands.
assert.deepEqual(r.buildArguments("/p", true), ["build", "--release", "/p"]);
assert.deepEqual(r.buildArguments("/a b.dovy", false, "/s/a b"), ["build", "/a b.dovy", "-o", "/s/a b"]);
assert.deepEqual(r.testBuildArguments(true, "adds two"), ["test", "--release", "--no-run", "adds two"]);
assert.deepEqual(r.recordArguments(cpu, "/f", "/p"), ["profile", "cpu", "--quiet", "--hz", "999", "-o", "/f", "--", "/p"]);
assert.deepEqual(r.exportArguments("/f", "html", "/g"), [
  "profile", "export", "/f", "--format", "html", "--against", "/g", "-o", "-",
]);
assert.deepEqual(r.built("Compiling\nBuilt /a b/shop\r\n"), ["/a b/shop"]);
assert.ok(r.lacksReleaseTools("error: a release build needs clang 15 or later"));
assert.ok(!r.lacksReleaseTools("error: unknown name `x`\n --> src/main.dovy:2:3"));

const at = new Date(2027, 0, 2, 3, 4, 5);
assert.equal(r.recordingFile("/w/shop", "/e", "my shop", cpu, at), path.join("/w/shop/target/profile/my-shop-cpu-20270102-030405.dovyrec"));
assert.equal(r.recordingFile(undefined, "/e", "é", locks, at), path.join("/e/program-locks-20270102-030405.dovyrec"));

// What the test runner writes, and recordings with nothing in them.
assert.equal(r.testLine("hello"), "hello");
assert.equal(r.testLine("\u0001begin 0"), undefined);
assert.equal(r.testLine("\u0001pass 0 14"), "test passed (14 ms)");
assert.equal(r.testLine("\u0001fail 2 3"), "test failed (3 ms)");
assert.equal(r.nothingRecorded('{"kind":"cpu","empty":false,"nanos":1}'), undefined);
assert.match(r.nothingRecorded('{"kind":"cpu","empty":true,"nanos":2500000}'), /2\.5 ms/);
assert.match(r.nothingRecorded('{"kind":"locks","empty":true,"nanos":1}'), /no fiber waited/);

// A row's method is declared above the line that ran.
const lines = [
  "// fun get() is not here", "class A {", "    fun get(): Int {", "        let get = 1", "    }", "}", "class B {",
  "    pub fun get(): Int {", "        let get = 1", "    }", "}", "lazy let EARLY: Int = 3", "fun List<Int>.total(): Int = 3",
  'test "adds two" {', "    assert true", "}", "fun getAll() {}",
];
for (const [name, ran, declared] of [
  ["A.get", 3, 2], ["B.get", 8, 7], ["B.get<Int, List<(Int) -> Int>>", 8, 7], ["B", 8, 6],
  ["EARLY.init", 11, 11], ["EARLY", 11, 11], ["List.total<Int>", 12, 12], ['test "adds two"', 14, 13],
  ["main.<lambda:5>", 8, 4], ["main.<lambda:500>", 8, 8],
  // The source changed since it was recorded.
  ["getAll", 1, 16], ["gone", 4, 4], ["A.get", 900, 7],
]) {
  assert.equal(r.declarationOf(lines, name, ran), declared, name);
}
assert.equal(r.declarationOf([], "main", 0), 0);

const dir = fs.realpathSync(fs.mkdtempSync(path.join(os.tmpdir(), "dovy-profiling-")));
try {
  fs.mkdirSync(path.join(dir, "src"));
  fs.writeFileSync(path.join(dir, "dovy.toml"), '[package]\nname = "hot"\nversion = "0.1.0"\n');
  const source = path.join(dir, "src", "main.dovy");
  fs.writeFileSync(
    source,
    "fun hot(n: Int): Int {\n    var x = n\n    for i in 0..<60000000 {\n        x = (x * 1103515245 + 12345 + i) % 2147483647\n    }\n    return x\n}\n\nfun main() {\n    print(hot(hot(3)))\n}\n",
  );
  assert.equal(r.projectOf(source), dir);
  assert.deepEqual(r.findPlace("src/main.dovy:12", ["/elsewhere", dir]), { file: source, line: 11 });
  assert.deepEqual(r.findPlace(`${source}:1`, []), { file: source, line: 0 });
  assert.equal(r.findPlace("<prelude>:3", [dir]), undefined);
  assert.deepEqual(r.findPlace("<prelude>:3", [dir], () => source), { file: source, line: 2 });
  assert.equal(r.findPlace("", [dir]), undefined);
  assert.equal(r.findPlace("src/gone.dovy:1", [dir]), undefined);

  const dovy = process.env.DOVY;
  const monitor = process.env.DOVY_MONITOR ?? (dovy && path.join(path.dirname(dovy), "dovy-monitor"));
  const real = process.platform !== "win32" && dovy !== undefined && fs.existsSync(monitor);
  if (real) {
    const run = (args, cwd = dir) => {
      const done = spawnSync(dovy, args, { cwd, encoding: "utf8", env: { ...process.env, NO_COLOR: "1" } });
      assert.equal(done.status, 0, `dovy ${args.join(" ")}: ${done.stdout}${done.stderr}`);
      return done.stdout + done.stderr;
    };
    const usage = spawnSync(dovy, ["profile"], { encoding: "utf8" });
    assert.equal(r.problem(usage.stdout + usage.stderr), undefined);
    // The dev build, which needs no LLVM.
    const [program] = r.built(run(r.buildArguments(source, false)));
    const file = path.join(dir, "hot.dovyrec");
    run(r.recordArguments(cpu, file, program));
    const json = run(r.exportArguments(file, "json", file));
    assert.equal(r.nothingRecorded(json), undefined);
    const hot = JSON.parse(json).graphs[0].own.functions.find((f) => f.name === "hot");
    assert.equal(r.findPlace(hot.place, [dir]).file, source);
    assert.ok(hot.before > 0);
    const page = run(r.exportArguments(file, "html"));
    assert.ok(page.startsWith("<!DOCTYPE html>") && page.includes("acquireVsCodeApi"), page.slice(0, 200));

    // Each kind of function, of the project, of a package and of the
    // library: its row shows its declaration.
    const kinds = path.join(dir, "kinds");
    fs.cpSync(path.join(here, "..", "..", "testdata", "kinds"), kinds, {
      recursive: true,
      filter: (f) => path.basename(f) !== "target",
    });
    const rows = (args) => {
      const [made] = r.built(run(args, kinds));
      run(r.recordArguments(cpu, file, made), kinds);
      return JSON.parse(run(r.exportArguments(file, "json"))).graphs[0].all.functions;
    };
    const all = [
      ...rows(r.buildArguments(kinds, false)),
      ...rows(r.testBuildArguments(false)).filter((f) => f.name.startsWith("test ")),
    ];
    const shown = (row) => {
      const found = r.findPlace(row.place, [kinds], (name) => spawnSync(dovy, r.sourceArguments(name), { encoding: "utf8" }).stdout.trim());
      assert.ok(found, `${row.name}: ${row.place} is not found`);
      const text = fs.readFileSync(found.file, "utf8").split("\n");
      return text[r.declarationOf(text, row.name, found.line)];
    };
    const kindOf = (row) => row.name.replace(/<lambda:\d+>/, "<lambda>");
    const marks = (line) => (line.split("// row: ")[1] ?? "").split("; ");
    const mine = all.filter((f) => f.origin === "project" && !f.name.startsWith("__"));
    for (const row of mine) assert.ok(marks(shown(row)).includes(kindOf(row)), `${row.name} shows ${shown(row)}`);
    // A kind that no row named would pass unseen.
    const marked = ["src/main.dovy", "src/shapes/shapes.dovy", "spare/src/spare.dovy"]
      .flatMap((f) => fs.readFileSync(path.join(kinds, f), "utf8").split("\n"))
      .filter((l) => l.includes("// row: "))
      .flatMap(marks);
    for (const kind of marked) assert.ok(kind === "apply" || mine.some((f) => kindOf(f) === kind), `no row for ${kind}`);
    const sort = all.find((f) => f.name.startsWith("List.sort<"));
    assert.equal(sort.origin, "library");
    assert.match(shown(sort), /fun sort\(/);
  }
  console.log(`profiling: ok${real ? " (against dovy)" : " (without a recording: no dovy-monitor beside DOVY)"}`);
} finally {
  fs.rmSync(dir, { recursive: true, force: true });
}
