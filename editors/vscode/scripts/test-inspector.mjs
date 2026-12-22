// Copyright (c) 2026 Nassim MOUALEK
// SPDX-License-Identifier: MIT OR Apache-2.0

// Checks the reader of the inspector's tree, as a Dovy-UI window writes it
// to `DOVY_UI_INSPECT` (`Window.inspectJson()`).

import assert from "node:assert/strict";
import { execFileSync } from "node:child_process";
import fs from "node:fs";
import os from "node:os";
import path from "node:path";
import { fileURLToPath } from "node:url";

const here = path.dirname(fileURLToPath(import.meta.url));
const out = path.join(os.tmpdir(), `dovy-inspecttree-${process.pid}.mjs`);
execFileSync(path.join(here, "..", "node_modules", ".bin", process.platform === "win32" ? "esbuild.cmd" : "esbuild"), [
  path.join(here, "..", "src", "inspecttree.ts"),
  "--format=esm",
  "--platform=node",
  `--outfile=${out}`,
  "--log-level=warning",
], { shell: process.platform === "win32" });
const { parseTree, title, details } = await import(`file://${out}`);
fs.rmSync(out);

const el = (key, depth, type, more = {}) => ({
  key, depth, type, component: "", role: "None", label: null, text: null,
  bounds: [0, 0, 400, 300], enabled: true, focused: false, visible: true, ...more,
});
const written = JSON.stringify([
  el("1_0", 0, "Column", { component: "Counter" }),
  el("2_0", 1, "Button", { role: "Button", text: "Clicked 0", bounds: [8, 8, 120, 40], focused: true }),
  el("3_0", 1, "Row"),
  el("4_0", 2, "TextField", { label: "Name", enabled: false }),
  el("5_0", 1, "Text", { text: "Ready", visible: false }),
]);
const roots = parseTree(written);
assert.equal(roots.length, 1);
assert.equal(title(roots[0].entry), "Column <Counter>");
assert.deepEqual(roots[0].children.map((n) => n.entry.type), ["Button", "Row", "Text"]);
assert.equal(roots[0].children[1].children[0].entry.key, "4_0");
assert.equal(details(roots[0].children[0].entry), "\"Clicked 0\"  8,8 120x40  focused");
assert.equal(details(roots[0].children[1].children[0].entry), "\"Name\"  0,0 400x300  disabled");
assert.equal(details(roots[0].children[2].entry), "\"Ready\"  0,0 400x300  hidden");
// A component's runs and states, an element's redraws.
assert.equal(details(el("6_0", 0, "Column", { component: "Tally", runs: 4, states: ["3", "\"kept\""], redraws: 7 })),
  "0,0 400x300  runs 4  states 3, \"kept\"  redraws 7");
// A file half written, or none yet: an empty tree.
assert.deepEqual(parseTree("[{\"key\""), []);
assert.deepEqual(parseTree(""), []);
console.log("inspector tree: ok");
