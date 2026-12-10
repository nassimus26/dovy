// Copyright (c) 2026 Nassim MOUALEK
// SPDX-License-Identifier: MIT OR Apache-2.0

// Runs test/in-vscode.cjs inside a real VS Code with this extension loaded,
// on a fresh Dovy project, against the dovy binary in target/release (or
// DOVY). VS Code is downloaded by @vscode/test-electron; on Linux without a
// display, run it under xvfb-run.

import { mkdtempSync, mkdirSync, writeFileSync, existsSync } from "node:fs";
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
writeFileSync(path.join(project, ".vscode", "settings.json"), JSON.stringify({ "dovy.path": dovy }, null, 2));

// A test that hangs fails instead of holding the machine.
const limit = setTimeout(() => {
  console.error("the tests inside VS Code did not finish in 8 minutes");
  process.exit(1);
}, 8 * 60 * 1000);
limit.unref();

try {
  await runTests({
    version: process.env.VSCODE_VERSION ?? "stable",
    extensionDevelopmentPath: extension,
    extensionTestsPath: path.join(here, "in-vscode.cjs"),
    launchArgs: [project, "--disable-extensions", "--disable-workspace-trust", "--skip-welcome"],
  });
} catch (e) {
  console.error(`the tests inside VS Code failed: ${e}`);
  process.exit(1);
}
