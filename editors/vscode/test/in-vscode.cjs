// Copyright (c) 2026 Nassim MOUALEK
// SPDX-License-Identifier: MIT OR Apache-2.0

// Runs inside VS Code (see run-in-vscode.mjs): the extension activates on
// the project, `dovy lsp` reports errors, hovers, and the Show Generated
// Code command opens what `@Data` produced, and the Test Explorer runs a
// project's tests.

const assert = require("node:assert/strict");
const path = require("node:path");
const vscode = require("vscode");

async function until(what, check, ms = 60000) {
  const end = Date.now() + ms;
  for (;;) {
    const value = await check();
    if (value) return value;
    if (Date.now() > end) throw new Error(`timed out waiting for ${what}`);
    await new Promise((r) => setTimeout(r, 250));
  }
}

function step(what) {
  console.log(`[dovy test] ${what}`);
}

async function run() {
  step("started");
  const root = vscode.workspace.workspaceFolders[0].uri.fsPath;
  const ext = vscode.extensions.getExtension("nmoualek.dovy");
  assert.ok(ext, "the Dovy extension is installed");

  step("opening src/main.dovy");
  const main = await vscode.workspace.openTextDocument(path.join(root, "src", "main.dovy"));
  const editor = await vscode.window.showTextDocument(main);
  assert.equal(main.languageId, "dovy");
  await until("the extension to activate", () => ext.isActive);

  step("activated");
  await until("the language server", () => {
    if (ext.exports.serverError()) throw new Error(`the server did not start: ${ext.exports.serverError()}`);
    return ext.exports.serverRunning();
  });
  step("server running");
  // The toolchain in use: the status bar's version, and the picker's command.
  const toolchain = await ext.exports.toolchain();
  assert.ok(toolchain.version, `dovy --version answered (${toolchain.executable})`);
  assert.ok((await vscode.commands.getCommands(true)).includes("dovy.selectToolchain"));
  step("toolchain");
  // Errors as you type, from the server.
  const broken = vscode.Uri.file(path.join(root, "src", "broken.dovy"));
  await vscode.workspace.openTextDocument(broken);
  const diagnostics = await until("diagnostics", () => {
    const d = vscode.languages.getDiagnostics(broken);
    return d.length > 0 ? d : undefined;
  });
  assert.match(diagnostics[0].message, /missing/);

  step("diagnostics");
  // Hover on the annotation shows the generated members.
  const at = main.positionAt(main.getText().indexOf("Data"));
  const hovers = await until("a hover", async () => {
    const h = await vscode.commands.executeCommand("vscode.executeHoverProvider", main.uri, at);
    return h && h.length > 0 ? h : undefined;
  });
  const text = hovers
    .flatMap((h) => h.contents)
    .map((c) => (typeof c === "string" ? c : c.value))
    .join("\n");
  assert.match(text, /Generated for `User`/);

  step("hover");
  // Show Generated Code opens the members `@Data` wrote, beside the editor.
  const user = main.positionAt(main.getText().indexOf("User"));
  editor.selection = new vscode.Selection(user, user);
  const doc = await vscode.commands.executeCommand("dovy.showGeneratedCode");
  assert.ok(doc, "a generated-code document opened");
  assert.equal(doc.languageId, "dovy");
  assert.match(doc.getText(), /^\/\/ Generated for User/);
  assert.match(doc.getText(), /fun __eq\(other: User\): Bool/);

  step("generated code");
  // Show Original Source opens the Python a migrated part came from.
  const rates = await vscode.workspace.openTextDocument(path.join(root, "src", "rates.dovy"));
  const ratesEditor = await vscode.window.showTextDocument(rates);
  const inRate = rates.positionAt(rates.getText().indexOf("fun rate"));
  ratesEditor.selection = new vscode.Selection(inRate, inRate);
  const original = await vscode.commands.executeCommand("dovy.showOriginalSource");
  assert.ok(original, "the original opened");
  assert.equal(path.basename(original.document.fileName), "rates.py");
  assert.equal(original.selection.start.line, 0);
  assert.equal(original.selection.end.line, 2);
  step("original source");
  // The tasks the extension provides.
  const tasks = await vscode.tasks.fetchTasks({ type: "dovy" });
  const names = tasks.map((t) => t.name);
  for (const name of ["build", "run", "test", "check"]) {
    assert.ok(names.some((n) => n.includes(name)), `a ${name} task, got ${names.join(", ")}`);
  }
  step("tasks");
  // The Test Explorer runs `dovy test --format teamcity` per project.
  const summary = await ext.exports.runTests();
  assert.deepEqual(summary.passed, ["adds"], JSON.stringify(summary));
  assert.deepEqual(summary.failed, ["fails"], JSON.stringify(summary));
  step("test explorer; all passed");
}

module.exports = { run };
