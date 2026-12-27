// Copyright (c) 2026 Nassim MOUALEK
// SPDX-License-Identifier: MIT OR Apache-2.0

// Checks the reader of `dovy test --format teamcity` against the output of
// the real binary when there is one (DOVY), else against a recorded run.

import assert from "node:assert/strict";
import { execFileSync, spawnSync } from "node:child_process";
import fs from "node:fs";
import os from "node:os";
import path from "node:path";
import { fileURLToPath } from "node:url";

const here = path.dirname(fileURLToPath(import.meta.url));
const out = path.join(os.tmpdir(), `dovy-teamcity-${process.pid}.mjs`);
execFileSync(path.join(here, "..", "node_modules", ".bin", process.platform === "win32" ? "esbuild.cmd" : "esbuild"), [
  path.join(here, "..", "src", "teamcity.ts"),
  "--format=esm",
  "--platform=node",
  `--outfile=${out}`,
  "--log-level=warning",
], { shell: process.platform === "win32" });
const { TeamCityReader, parseLine, unescape, location, findTests } = await import(`file://${out}`);
fs.rmSync(out);

assert.equal(unescape("a|nb|'c|||[d|]"), "a\nb'c|[d]");
assert.deepEqual(parseLine("##teamcity[testFinished nodeId='t0' duration='12']"), {
  name: "testFinished",
  attrs: { nodeId: "t0", duration: "12" },
});
assert.equal(parseLine("plain output"), undefined);
assert.deepEqual(location("dovy:///tmp/p/src/main.dovy:7"), { file: "/tmp/p/src/main.dovy", line: 7 });
assert.deepEqual(location("dovy://C:\\p\\src\\main.dovy:3"), { file: "C:\\p\\src\\main.dovy", line: 3 });
assert.deepEqual(location("dovy:///tmp/p/src/main.dovy"), { file: "/tmp/p/src/main.dovy" });
assert.deepEqual(findTests('fun f() {}\n\ntest "adds \\"two\\"" {\n}\n  test "b" {}\n'), [
  { name: 'adds "two"', line: 2 },
  { name: "b", line: 4 },
]);

const source = 'fun add(a: Int, b: Int): Int = a + b\n\nfun main() {\n    print(add(1, 2))\n}\n\ntest "adds" {\n    assert(add(1, 2) == 3)\n}\n\ntest "fails" {\n    assert(add(1, 2) == 4)\n}\n';
let stdout;
if (process.env.DOVY) {
  const dir = fs.mkdtempSync(path.join(os.tmpdir(), "dovy-tc-"));
  fs.mkdirSync(path.join(dir, "src"));
  fs.writeFileSync(path.join(dir, "dovy.toml"), '[package]\nname = "tc"\nversion = "0.1.0"\n');
  fs.writeFileSync(path.join(dir, "src", "main.dovy"), source);
  stdout = spawnSync(process.env.DOVY, ["test", "--format", "teamcity"], { cwd: dir, encoding: "utf8", env: { ...process.env, NO_COLOR: "1" } }).stdout;
  fs.rmSync(dir, { recursive: true, force: true });
} else {
  stdout = [
    "##teamcity[enteredTheMatrix]",
    "##teamcity[testingStarted]",
    "##teamcity[testSuiteStarted nodeId='1' parentNodeId='0' name='src/main.dovy' locationHint='dovy:///p/src/main.dovy']",
    "##teamcity[testStarted nodeId='t0' parentNodeId='1' name='adds' locationHint='dovy:///p/src/main.dovy:7']",
    "##teamcity[testFinished nodeId='t0' duration='0']",
    "##teamcity[testStarted nodeId='t1' parentNodeId='1' name='fails' locationHint='dovy:///p/src/main.dovy:11']",
    "##teamcity[testFailed nodeId='t1' message='assertion failed: (add(1, 2) == 4)' details='assertion failed: (add(1, 2) == 4)|n  left:  3|n  right: 4']",
    "##teamcity[testFinished nodeId='t1' duration='0']",
    "##teamcity[testSuiteFinished nodeId='1']",
    "##teamcity[testingFinished]",
    "",
    "test result: FAILED. 1 passed, 1 failed; 0.00 s",
    "",
  ].join("\n");
}
// Fed in small pieces, as a pipe delivers it.
const reader = new TeamCityReader();
const events = [];
for (let i = 0; i < stdout.length; i += 7) events.push(...reader.push(stdout.slice(i, i + 7)));
events.push(...reader.end());
// `dovy test` runs the tests in parallel: each reports when it is done, so
// what is fixed is the order within one test.
const tests = events.filter((e) => e.kind !== "output").sort((a, b) => (a.id < b.id ? -1 : a.id > b.id ? 1 : 0));
assert.deepEqual(tests.map((e) => e.kind), ["started", "finished", "started", "failed", "finished"]);
assert.equal(tests[0].name, "adds");
assert.equal(tests[0].line, 7);
assert.ok(tests[0].file.endsWith("main.dovy"));
assert.equal(tests[3].id, "t1");
assert.match(tests[3].details, /left: {2}3\n {2}right: 4/);
if (!process.env.DOVY) assert.ok(events.some((e) => e.kind === "output" && e.text.includes("1 failed")));
console.log(`teamcity reader: ok${process.env.DOVY ? " (against dovy)" : ""}`);
