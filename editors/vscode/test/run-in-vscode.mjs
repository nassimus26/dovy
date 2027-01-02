// Copyright (c) 2026 Nassim MOUALEK
// SPDX-License-Identifier: MIT OR Apache-2.0

// Runs test/in-vscode.cjs inside a real VS Code with this extension loaded,
// on a fresh Dovy project, against the dovy binary in target/release (or
// DOVY). VS Code is downloaded by @vscode/test-electron; on Linux without a
// display, run it under xvfb-run.

import { chmodSync, existsSync, mkdirSync, mkdtempSync, readFileSync, writeFileSync } from "node:fs";
import { tmpdir } from "node:os";
import path from "node:path";
import { fileURLToPath } from "node:url";
import { runTests } from "@vscode/test-electron";

const here = path.dirname(fileURLToPath(import.meta.url));
const extension = path.resolve(here, "..");
const exe = process.platform === "win32" ? "dovy.exe" : "dovy";
const dovy = process.env.DOVY ?? path.resolve(extension, "../../target/release", exe);
if (!existsSync(dovy)) {
  console.error(`no dovy binary at ${dovy}; build it with cargo build --release, or set DOVY`);
  process.exit(1);
}

const project = mkdtempSync(path.join(tmpdir(), "dovy-vscode-"));
mkdirSync(path.join(project, "src"));
mkdirSync(path.join(project, ".vscode"));
writeFileSync(path.join(project, "dovy.toml"), '[package]\nname = "shop"\nversion = "0.1.0"\n');
writeFileSync(
  path.join(project, "src", "main.dovy"),
  "@Data\nclass User(pub name: String, pub age: Int)\n\nfun main() {\n    print(User(\"Ada\", 36).name)\n}\n",
);
writeFileSync(path.join(project, "src", "broken.dovy"), "fun broken(): Int = missing\n");
// A file `dovy migrate` wrote, whose source map leads to its original.
mkdirSync(path.join(project, "original"));
writeFileSync(path.join(project, "original", "rates.py"), "def rate():\n    return 2\n");
writeFileSync(
  path.join(project, "src", "rates.dovy"),
  "// Translated by `dovy migrate` from rates.py; each part names its original lines.\n\n// original/rates.py:1-2\ninternal fun rate(): Int = 2\n",
);
// A second project in the folder, with tests for the Test Explorer.
mkdirSync(path.join(project, "calc", "src"), { recursive: true });
writeFileSync(path.join(project, "calc", "dovy.toml"), '[package]\nname = "calc"\nversion = "0.1.0"\n');
writeFileSync(
  path.join(project, "calc", "src", "main.dovy"),
  'fun add(a: Int, b: Int): Int = a + b\n\nfun main() {\n    print(add(1, 2))\n}\n\ntest "adds" {\n    assert(add(1, 2) == 3)\n}\n\ntest "fails" {\n    assert(add(1, 2) == 4)\n}\n',
);
// Programs for Run with Profiling: one that computes for a while and ends,
// one that only Stop ends, and one for the
// debugger that computes until it is ended. It needs dovy-monitor beside dovy.
const program = (name, text) => {
  mkdirSync(path.join(project, name, "src"), { recursive: true });
  writeFileSync(path.join(project, name, "dovy.toml"), `[package]\nname = "${name}"\nversion = "0.1.0"\n`);
  writeFileSync(path.join(project, name, "src", "main.dovy"), text);
};
program(
  "hot",
  "fun hot(n: Int): Int {\n    var x = n\n    for i in 0..<200000000 {\n        x = (x * 1103515245 + 12345 + i) % 2147483647\n    }\n    return x\n}\n\nfun main() {\n    print(hot(hot(3)))\n}\n",
);
program(
  "busy",
  "fun hot(n: Int): Int {\n    var x = n\n    for i in 0..<2000000 {\n        x = (x * 1103515245 + 12345 + i) % 2147483647\n    }\n    return x\n}\n\nfun main() {\n    var x = 3\n    while true {\n        x = hot(x)\n        sleep(1ms)\n    }\n}\n",
);
program("endless", "fun main() {\n    while true {\n        sleep(10ms)\n    }\n}\n");
// A project with a package of its own, for Run Current File and Debug.
program("packs", "import util\n\nfun main() {\n    print(util.two())\n}\n");
mkdirSync(path.join(project, "packs", "src", "util"));
writeFileSync(path.join(project, "packs", "src", "util", "two.dovy"), "pub fun two(): Int = 2\n");
const monitor = process.env.DOVY_MONITOR ?? path.join(path.dirname(dovy), process.platform === "win32" ? "dovy-monitor.exe" : "dovy-monitor");
const profiling = existsSync(monitor);
// Outside Windows the editor runs dovy through a script that also keeps its
// standard error, shown when the tests fail. The extension reads it too: what
// `dovy profile` can do, and why a build failed. `exec` keeps the process the
// extension stops, and a Ctrl-C leaves the copying to end by itself.
const log = path.join(project, "dovy-stderr.log");
let binary = dovy;
if (process.platform !== "win32") {
  binary = path.join(project, "dovy-logged");
  writeFileSync(binary, `#!/bin/bash\nexec '${dovy}' "$@" 2> >(trap '' INT; exec tee -a '${log}' >&2)\n`);
  chmodSync(binary, 0o755);
}
writeFileSync(path.join(project, ".vscode", "settings.json"), JSON.stringify({ "dovy.path": binary }, null, 2));
const showLog = () => {
  if (existsSync(log)) console.error(`dovy's standard error:\n${readFileSync(log, "utf8")}`);
};

// A test that hangs fails instead of holding the machine.
const limit = setTimeout(() => {
  console.error("the tests inside VS Code did not finish in 8 minutes");
  showLog();
  process.exit(1);
}, 8 * 60 * 1000);
limit.unref();

try {
  await runTests({
    version: process.env.VSCODE_VERSION ?? "stable",
    extensionDevelopmentPath: extension,
    extensionTestsPath: path.join(here, "in-vscode.cjs"),
    extensionTestsEnv: { DOVY_TEST_PROFILING: profiling ? "1" : "0" },
    launchArgs: [project, "--disable-extensions", "--disable-workspace-trust", "--skip-welcome"],
  });
} catch (e) {
  console.error(`the tests inside VS Code failed: ${e}`);
  showLog();
  process.exit(1);
}
