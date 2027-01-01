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
assert.equal(r.buildTarget(path.join("/p", "src", "text", "main.dovy"), "/p"), "/p");
assert.equal(r.buildTarget(path.join("/p", "tools", "one.dovy"), "/p"), path.join("/p", "tools", "one.dovy"));
assert.equal(r.buildTarget("/one.dovy", undefined), "/one.dovy");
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
  assert.equal(r.findPlace("", [dir]), undefined);
  assert.equal(r.findPlace("src/gone.dovy:1", [dir]), undefined);

  const dovy = process.env.DOVY;
  const monitor = process.env.DOVY_MONITOR ?? (dovy && path.join(path.dirname(dovy), "dovy-monitor"));
  const real = process.platform !== "win32" && dovy !== undefined && fs.existsSync(monitor);
  if (real) {
    const run = (args) => {
      const done = spawnSync(dovy, args, { cwd: dir, encoding: "utf8", env: { ...process.env, NO_COLOR: "1" } });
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
  }
  console.log(`profiling: ok${real ? " (against dovy)" : " (without a recording: no dovy-monitor beside DOVY)"}`);
} finally {
  fs.rmSync(dir, { recursive: true, force: true });
}
