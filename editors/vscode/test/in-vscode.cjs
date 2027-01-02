// Copyright (c) 2026 Nassim MOUALEK
// SPDX-License-Identifier: MIT OR Apache-2.0

// Runs inside VS Code (see run-in-vscode.mjs): the extension activates on
// the project, `dovy lsp` reports errors, hovers, and the Show Generated
// Code command opens what `@Data` produced, and the Test Explorer runs a
// project's tests, and Run with Profiling records programs and shows them.

const assert = require("node:assert/strict");
const fs = require("node:fs");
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
  step("test explorer");
  // Run Current File and Debug take the whole project, whose package the file uses.
  const packs = path.join(root, "packs");
  const entry = vscode.Uri.file(path.join(packs, "src", "main.dovy"));
  const ran = new Promise((resolve) => {
    const ends = vscode.tasks.onDidEndTaskProcess((e) => {
      if (e.execution.task.definition.command === "run") {
        ends.dispose();
        resolve(e.exitCode);
      }
    });
  });
  await vscode.commands.executeCommand("dovy.runFile", entry);
  assert.equal(await ran, 0, "a file that uses its project's packages runs");
  // What is asked of the debugger, whether or not lldb is installed here.
  let asked;
  const watch = vscode.debug.registerDebugAdapterTrackerFactory("dovy", {
    createDebugAdapterTracker(session) {
      asked = session.configuration;
      return undefined;
    },
  });
  void vscode.commands.executeCommand("dovy.debugFile", entry);
  await until("the debugger to be asked", () => asked);
  watch.dispose();
  assert.equal(asked.program, packs);
  assert.equal(asked.cwd, packs);
  await vscode.debug.stopDebugging();
  step("run and debug a project with packages");
  // VS Code asks the providers of an open document only.
  await vscode.workspace.openTextDocument(entry);
  const lenses = await vscode.commands.executeCommand("vscode.executeCodeLensProvider", entry);
  const links = lenses.filter((l) => l.command?.command.startsWith("dovy."));
  assert.deepEqual(links.map((l) => [l.range.start.line, l.command.command]), [
    [2, "dovy.runFile"],
    [2, "dovy.debugFile"],
  ]);
  step("run and debug above main");
  // Debug Test asks for the test by its name; where lldb is installed, it runs to its end.
  const calc = vscode.Uri.file(path.join(root, "calc", "src", "main.dovy"));
  asked = undefined;
  const again = vscode.debug.registerDebugAdapterTrackerFactory("dovy", {
    createDebugAdapterTracker(session) {
      asked = session.configuration;
      return undefined;
    },
  });
  const debugged = await ext.exports.debugTest(calc, "adds");
  again.dispose();
  assert.equal(asked.test, "adds");
  assert.equal(asked.program, path.join(root, "calc"));
  const lldb = (process.env.PATH ?? "")
    .split(path.delimiter)
    .some((d) => d !== "" && fs.existsSync(path.join(d, "lldb-dap")));
  if (lldb) assert.deepEqual(debugged, { passed: ["adds"], failed: [], skipped: [] });
  step(lldb ? "debug a test" : "debug a test: asked only, without lldb-dap");
  // Run with Profiling: a program recorded to its end, then one that is stopped.
  if (process.env.DOVY_TEST_PROFILING !== "1") {
    step("no dovy-monitor beside dovy: profiling is not tried; all passed");
    return;
  }
  // From one column: the steps before have opened others.
  await vscode.commands.executeCommand("workbench.action.closeAllEditors");
  await until("one column", () => vscode.window.tabGroups.all.length === 1);
  const hot = vscode.Uri.file(path.join(root, "hot", "src", "main.dovy"));
  const file = await ext.exports.profileFile(hot, "cpu");
  assert.ok(file, "a recording was made");
  assert.equal(path.dirname(file), path.join(root, "hot", "target", "profile"));
  const shown = await until("the recording's page", () => ext.exports.shownRecording());
  assert.equal(shown.file, file);
  assert.match(shown.html, /"name":"hot"/);
  const tab = vscode.window.tabGroups.activeTabGroup.activeTab;
  assert.equal(tab.input.viewType, "dovy.recording");
  // A click on a row shows its method beside the recording, which keeps the keyboard.
  const row = { name: "hot", place: "src/main.dovy:4", origin: "project" };
  const visible = (file) => vscode.window.visibleTextEditors.find((e) => e.document.uri.fsPath === file);
  const recordingInFront = () => vscode.window.tabGroups.activeTabGroup.activeTab.input.viewType === "dovy.recording";
  assert.ok(await shown.open(row), "the source opened");
  const declared = fs.readFileSync(hot.fsPath, "utf8").split("\n").findIndex((l) => l.includes("fun hot("));
  const source = await until("the source beside", () => visible(hot.fsPath));
  assert.equal(source.selection.start.line, declared);
  assert.ok(recordingInFront(), "the recording keeps the keyboard");
  // A row of Lines shows its line, in the same place.
  assert.ok(await shown.open({ ...row, line: true }));
  assert.equal(visible(hot.fsPath).selection.start.line, 3);
  assert.equal(vscode.window.tabGroups.all.length, 2);
  // The library's sources too, and what has none is said, not shown.
  const sort = { name: "List.sort<Int>", place: "<prelude>:744", origin: "library" };
  assert.ok(await shown.open(sort), "the library's source opened");
  const library = await until("the library's source", () =>
    vscode.window.visibleTextEditors.find((e) => e.document.uri.fsPath.endsWith("prelude.dovy")),
  );
  assert.match(library.document.lineAt(library.selection.start.line).text, /fun sort\(/);
  assert.equal(await shown.open({ name: "memcpy", place: "", origin: "native" }), false);
  assert.match(shown.said(), /memcpy has no Dovy source/);
  assert.ok(recordingInFront(), "the recording is still in front");
  // A double click goes into the source.
  assert.ok(await shown.open({ ...row, enter: true }));
  await until("the keyboard in the source", () => vscode.window.activeTextEditor?.document.uri.fsPath === hot.fsPath);
  step("profiling");
  const endless = vscode.Uri.file(path.join(root, "endless", "src", "main.dovy"));
  const recorded = ext.exports.profileFile(endless, "wall");
  await until("the program to run", () =>
    vscode.tasks.taskExecutions.some((e) => e.task.name.includes("profile")),
  );
  await new Promise((r) => setTimeout(r, 3000));
  await vscode.commands.executeCommand("dovy.stopProfiling");
  const stopped = await recorded;
  assert.ok(stopped && fs.existsSync(stopped), "what was recorded until the stop is kept");
  step("stop profiling; all passed");
}

module.exports = { run };
