// Copyright (c) 2026 Nassim MOUALEK
// SPDX-License-Identifier: MIT OR Apache-2.0

// Checks what Run Current File, Debug and Run with Profiling run for a
// file: its project, whose packages it may use, or the file alone. With a
// `dovy` (DOVY), each choice is run.

import assert from "node:assert/strict";
import { execFileSync, spawnSync } from "node:child_process";
import fs from "node:fs";
import os from "node:os";
import path from "node:path";
import { fileURLToPath } from "node:url";

const here = path.dirname(fileURLToPath(import.meta.url));
const out = path.join(os.tmpdir(), `dovy-run-${process.pid}.mjs`);
execFileSync(path.join(here, "..", "node_modules", ".bin", process.platform === "win32" ? "esbuild.cmd" : "esbuild"), [
  path.join(here, "..", "src", "recording.ts"),
  "--format=esm",
  "--platform=node",
  `--outfile=${out}`,
  "--log-level=warning",
], { shell: process.platform === "win32" });
const { projectOf, runDirectory, runTarget } = await import(`file://${out}`);
fs.rmSync(out);

const dir = fs.realpathSync(fs.mkdtempSync(path.join(os.tmpdir(), "dovy-run-")));
const write = (name, text) => {
  const file = path.join(dir, ...name.split("/"));
  fs.mkdirSync(path.dirname(file), { recursive: true });
  fs.writeFileSync(file, text);
  return file;
};
try {
  // A workspace, whose own dovy.toml describes no package, and a member.
  write("dovy.toml", '[workspace]\nmembers = ["shop"]\n');
  write("shop/dovy.toml", '[package]\nname = "shop"\nversion = "0.1.0"\n');
  const shop = path.join(dir, "shop");
  const main = write("shop/src/main.dovy", "import prices\n\nfun main() {\n    print(prices.total(2))\n}\n");
  const prices = write("shop/src/prices/total.dovy", "pub fun total(n: Int): Int = n * 21\n");
  const example = write("shop/examples/one.dovy", 'fun main() {\n    print("one")\n}\n');
  const loose = write("loose.dovy", 'print("loose")\n');
  // An exercise with a `main` of its own beside the project's.
  write("book/dovy.toml", '[package]\nname = "book"\nversion = "0.1.0"\n');
  const first = write("book/src/main.dovy", 'fun main() {\n    print("first")\n}\n');
  const exercise = write("book/src/exercise.dovy", 'fun main() {\n    print("exercise")\n}\n');

  const cases = [
    [main, shop, "42"],
    [prices, shop, "42"],
    [example, example, "one"],
    [loose, loose, "loose"],
    [exercise, exercise, "exercise"],
  ];
  assert.equal(projectOf(loose), undefined);
  assert.equal(runTarget(first, projectOf(first)), path.join(dir, "book"));
  const dovy = process.env.DOVY;
  for (const [file, target, says] of cases) {
    const chosen = runTarget(file, projectOf(file));
    assert.equal(chosen, target, file);
    assert.equal(runDirectory(chosen), target === file ? path.dirname(file) : target);
    if (dovy !== undefined) {
      // As the task does.
      const done = spawnSync(dovy, ["run", chosen], { cwd: runDirectory(chosen), encoding: "utf8" });
      assert.equal(done.status, 0, `${file}: ${done.stdout}${done.stderr}`);
      assert.equal(done.stdout.trim(), says, file);
    }
  }
  console.log(`run: ok${dovy !== undefined ? " (against dovy)" : ""}`);
} finally {
  fs.rmSync(dir, { recursive: true, force: true });
}
