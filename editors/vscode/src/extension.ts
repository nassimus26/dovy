// Copyright (c) 2026 Nassim MOUALEK
// SPDX-License-Identifier: MIT OR Apache-2.0

// The Dovy extension for VS Code (chapter 18.5). It holds no compiler:
// the language server is `dovy lsp`, the debugger `dovy dap`, and the
// tasks call `dovy build`, `dovy run` and `dovy test`.

import * as path from "node:path";
import * as vscode from "vscode";
import {
  LanguageClient,
  LanguageClientOptions,
  ServerOptions,
  TransportKind,
} from "vscode-languageclient/node";
import { mainLine } from "./debugging";
import { DovyInspector } from "./inspector";
import { InspectNode } from "./inspecttree";
import { DovyPreviews, PreviewImage } from "./previews";
import { DovyProfiling, ShownRecording } from "./profiling";
import { KINDS, ProfileKind, projectOf, runDirectory, runTarget } from "./recording";
import { DovyTests, TestSummary } from "./testing";
import { DovyToolchains, ToolchainState } from "./toolchainui";

let client: LanguageClient | undefined;
let output: vscode.LogOutputChannel;

/** What the extension tells other extensions and its tests. */
export interface DovyApi {
  /** Whether `dovy lsp` is running. */
  serverRunning(): boolean;
  /** Why the server last failed to start, if it did. */
  serverError(): string | undefined;
  /** Runs every test in the workspace through the Test Explorer. */
  runTests(): Promise<TestSummary>;
  /** Debugs one test, and says how it ended once the session is over. */
  debugTest(file: vscode.Uri, name: string): Promise<TestSummary>;
  /** Shows the `@Preview` functions of the active file's project. */
  showPreviews(uri?: vscode.Uri): Promise<PreviewImage[]>;
  /** The inspector's tree of the window last running, and its file. */
  inspectorNodes(): InspectNode[];
  inspectorFile(): string;
  /** Runs a file with profiling and shows the recording, whose file it gives. */
  profileFile(uri: vscode.Uri, kind: ProfileKind["id"]): Promise<string | undefined>;
  /** The recording last shown. */
  shownRecording(): ShownRecording | undefined;
  /** The dovy in use, its version and the project's `[package] dovy`. */
  toolchain(): Promise<ToolchainState>;
}

let inspector: DovyInspector | undefined;

/** The variables of a program the extension runs: the inspector's file too. */
function runEnv(): Record<string, string> {
  return { ...extraEnv(), ...(inspector?.env() ?? {}) };
}

let lastError: string | undefined;

export async function activate(context: vscode.ExtensionContext): Promise<DovyApi> {
  output = vscode.window.createOutputChannel("Dovy", { log: true });
  context.subscriptions.push(output);
  const tree = new DovyInspector(context);
  inspector = tree;
  void vscode.commands.executeCommand("setContext", "dovy.active", true);
  context.subscriptions.push(
    tree,
    vscode.window.registerTreeDataProvider("dovy.inspector", tree),
    vscode.commands.registerCommand("dovy.inspectorRefresh", () => tree.reload()),
    vscode.commands.registerCommand("dovy.inspectorSelect", (node: InspectNode) => tree.select(node)),
  );

  context.subscriptions.push(
    vscode.commands.registerCommand("dovy.restartServer", async () => {
      await stopServer();
      await startServer(context);
    }),
    vscode.commands.registerCommand("dovy.runFile", (uri?: vscode.Uri) => runFile(uri)),
    vscode.commands.registerCommand("dovy.debugFile", (uri?: vscode.Uri) => debugFile(uri)),
    vscode.commands.registerCommand("dovy.removeUselessTests", () =>
      vscode.commands.executeCommand("editor.action.sourceAction", { kind: "source.fixAll.dovy", apply: "first" }),
    ),
    vscode.commands.registerCommand("dovy.showGeneratedCode", () => showGeneratedCode()),
    vscode.commands.registerCommand("dovy.showOriginalSource", () => showOriginalSource()),
    vscode.debug.registerDebugAdapterDescriptorFactory("dovy", new DovyDebugAdapterFactory()),
    vscode.languages.registerCodeLensProvider({ language: "dovy", scheme: "file" }, new MainLenses()),
    vscode.debug.registerDebugConfigurationProvider("dovy", new DovyDebugConfigurationProvider()),
    vscode.debug.onDidChangeActiveStackItem(() => void leaveGeneratedCode()),
    vscode.debug.onDidTerminateDebugSession((session) => {
      if (session.type === "dovy") {
        void closeGeneratedCode();
      }
    }),
    vscode.tasks.registerTaskProvider("dovy", new DovyTaskProvider()),
    vscode.workspace.onDidChangeConfiguration(async (e) => {
      if (e.affectsConfiguration("dovy.path") || e.affectsConfiguration("dovy.server")) {
        await stopServer();
        await startServer(context);
      }
    }),
  );

  const profiling = new DovyProfiling(dovyPath, runEnv, context.globalStorageUri, output);
  const profile = async (uri: vscode.Uri | undefined, kind: () => Promise<ProfileKind | undefined>) => {
    const file = currentDovyFile(uri);
    const chosen = file && (await kind());
    if (file === undefined || chosen === undefined) {
      return undefined;
    }
    await vscode.workspace.save(file);
    return profiling.profileFile(file, chosen);
  };
  context.subscriptions.push(
    profiling,
    vscode.commands.registerCommand("dovy.profileFile", (uri?: vscode.Uri) => profile(uri, async () => KINDS[0])),
    vscode.commands.registerCommand("dovy.profileFileAs", (uri?: vscode.Uri) =>
      profile(uri, () => profiling.chooseKind()),
    ),
  );

  const tests = new DovyTests(dovyPath, extraEnv, profiling);
  context.subscriptions.push(tests);
  const previews = new DovyPreviews(dovyPath, extraEnv, output);
  context.subscriptions.push(
    previews,
    vscode.commands.registerCommand("dovy.showPreviews", (uri?: vscode.Uri) => previews.show(uri)),
  );
  void tests.discover();

  const toolchains = new DovyToolchains(dovyPath);
  context.subscriptions.push(toolchains);
  void toolchains.check();

  await startServer(context);
  return {
    serverRunning: () => client?.isRunning() ?? false,
    serverError: () => lastError,
    runTests: () => tests.runAll(),
    debugTest: (file, name) => tests.debugTest(file, name),
    showPreviews: (uri?: vscode.Uri) => previews.show(uri),
    inspectorNodes: () => tree.nodes(),
    inspectorFile: () => tree.file,
    profileFile: (uri, kind) => profile(uri, async () => KINDS.find((k) => k.id === kind)),
    shownRecording: () => profiling.last(),
    toolchain: () => toolchains.refresh(),
  };
}

export async function deactivate(): Promise<void> {
  await stopServer();
}

/** The `dovy` binary: the `dovy.path` setting, else `dovy` on the PATH. */
export function dovyPath(): string {
  const configured = vscode.workspace.getConfiguration("dovy").get<string>("path", "").trim();
  if (configured.length === 0) {
    return "dovy";
  }
  if (configured.startsWith("~/") || configured === "~") {
    return path.join(process.env.HOME ?? process.env.USERPROFILE ?? "", configured.slice(1));
  }
  return configured;
}

function extraEnv(): Record<string, string> {
  return vscode.workspace.getConfiguration("dovy").get<Record<string, string>>("server.extraEnv", {});
}

async function startServer(context: vscode.ExtensionContext): Promise<void> {
  if (!vscode.workspace.getConfiguration("dovy").get<boolean>("server.enable", true)) {
    return;
  }
  const command = dovyPath();
  const cwd = vscode.workspace.workspaceFolders?.[0]?.uri.fsPath;
  const serverOptions: ServerOptions = {
    command,
    args: ["lsp"],
    transport: TransportKind.stdio,
    options: { cwd, env: { ...process.env, ...extraEnv() } },
  };
  const clientOptions: LanguageClientOptions = {
    documentSelector: [
      { scheme: "file", language: "dovy" },
      { scheme: "untitled", language: "dovy" },
      // Configuration files, checked against the program's types (24.3).
      { scheme: "file", pattern: "**/config/*.{toml,yaml,yml,json,properties}" },
    ],
    synchronize: {
      fileEvents: [
        vscode.workspace.createFileSystemWatcher("**/*.dovy"),
        vscode.workspace.createFileSystemWatcher("**/dovy.toml"),
        vscode.workspace.createFileSystemWatcher("**/config/*.{toml,yaml,yml,json,properties}"),
      ],
    },
    outputChannel: output,
  };
  client = new LanguageClient("dovy", "Dovy Language Server", serverOptions, clientOptions);
  try {
    await client.start();
  } catch (e) {
    client = undefined;
    lastError = `${command} lsp: ${e}`;
    output.error(`Could not start the Dovy language server: ${lastError}`);
    // Not awaited: activation must not wait for someone to answer.
    void vscode.window
      .showErrorMessage(
        `Could not start the Dovy language server with \`${command} lsp\`: ${e}. Choose or download a Dovy toolchain.`,
        "Select Toolchain…",
        "Open Settings",
      )
      .then((choice) => {
        if (choice === "Select Toolchain…") {
          void vscode.commands.executeCommand("dovy.selectToolchain");
        } else if (choice === "Open Settings") {
          void vscode.commands.executeCommand("workbench.action.openSettings", "dovy.path");
        }
      });
  }
}

async function stopServer(): Promise<void> {
  const c = client;
  client = undefined;
  if (c !== undefined) {
    try {
      await c.stop();
    } catch {
      // The server may already be gone.
    }
  }
}

/**
 * Opens, beside the editor, what the compiler wrote for the type around the
 * cursor (`@Data`, `@Derive` and the other generators), from the server's
 * `dovy/generatedCode` request.
 */
export async function showGeneratedCode(): Promise<vscode.TextDocument | undefined> {
  const editor = vscode.window.activeTextEditor;
  if (editor === undefined || editor.document.languageId !== "dovy") {
    void vscode.window.showWarningMessage("Put the cursor in a Dovy type first.");
    return undefined;
  }
  if (client === undefined) {
    void vscode.window.showWarningMessage("The Dovy language server is not running.");
    return undefined;
  }
  const result = await client.sendRequest<{ type: string; code: string } | null>("dovy/generatedCode", {
    textDocument: { uri: editor.document.uri.toString() },
    position: editor.selection.active,
  });
  if (result === null || result === undefined) {
    void vscode.window.showInformationMessage("The compiler generates nothing for the type here.");
    return undefined;
  }
  const doc = await vscode.workspace.openTextDocument({
    language: "dovy",
    content: `// Generated for ${result.type}\n\n${result.code}\n`,
  });
  await vscode.window.showTextDocument(doc, { viewColumn: vscode.ViewColumn.Beside, preview: true });
  return doc;
}

/**
 * Opens beside the editor the original (Python, Java, ...) of the migrated
 * part at the cursor, with its lines selected, from the server's
 * `dovy/originalSource` request (spec 16.8): the source map `dovy migrate`
 * writes before each part.
 */
export async function showOriginalSource(): Promise<vscode.TextEditor | undefined> {
  const editor = vscode.window.activeTextEditor;
  if (editor === undefined || editor.document.languageId !== "dovy") {
    void vscode.window.showWarningMessage("Put the cursor in migrated Dovy code first.");
    return undefined;
  }
  if (client === undefined) {
    void vscode.window.showWarningMessage("The Dovy language server is not running.");
    return undefined;
  }
  type Range = { start: { line: number; character: number }; end: { line: number; character: number } };
  const result = await client.sendRequest<{ uri: string; range: Range; found: boolean } | null>(
    "dovy/originalSource",
    { textDocument: { uri: editor.document.uri.toString() }, position: editor.selection.active },
  );
  if (result === null || result === undefined) {
    void vscode.window.showInformationMessage("This code was not written by `dovy migrate`.");
    return undefined;
  }
  const uri = vscode.Uri.parse(result.uri);
  if (!result.found) {
    void vscode.window.showWarningMessage(`The original is not at ${uri.fsPath}.`);
    return undefined;
  }
  const range = new vscode.Range(
    result.range.start.line,
    result.range.start.character,
    result.range.end.line,
    result.range.end.character,
  );
  const doc = await vscode.workspace.openTextDocument(uri);
  return vscode.window.showTextDocument(doc, {
    viewColumn: vscode.ViewColumn.Beside,
    preview: true,
    preserveFocus: true,
    selection: range,
  });
}

function currentDovyFile(uri?: vscode.Uri): vscode.Uri | undefined {
  const target = uri ?? vscode.window.activeTextEditor?.document.uri;
  if (target === undefined || !target.fsPath.endsWith(".dovy")) {
    void vscode.window.showWarningMessage("Open a .dovy file first.");
    return undefined;
  }
  return target;
}

async function runFile(uri?: vscode.Uri): Promise<void> {
  const file = currentDovyFile(uri);
  if (file === undefined) {
    return;
  }
  await vscode.workspace.save(file);
  const folder = vscode.workspace.getWorkspaceFolder(file);
  const target = runTarget(file.fsPath, projectOf(file.fsPath));
  const task = makeTask(
    { type: "dovy", command: "run", args: [target], cwd: runDirectory(target) },
    folder ?? vscode.TaskScope.Workspace,
  );
  await vscode.tasks.executeTask(task);
}

/** Run and Debug above the `main` of a file. */
class MainLenses implements vscode.CodeLensProvider {
  provideCodeLenses(document: vscode.TextDocument): vscode.CodeLens[] {
    const line = mainLine(document.getText());
    if (line === undefined) {
      return [];
    }
    const at = document.lineAt(line).range;
    return [
      new vscode.CodeLens(at, { title: "$(play) Run", command: "dovy.runFile", arguments: [document.uri] }),
      new vscode.CodeLens(at, { title: "$(debug-alt) Debug", command: "dovy.debugFile", arguments: [document.uri] }),
    ];
  }
}

/** What `dovy dap` builds and launches to debug `file`, and where it runs. */
function launched(file: string): { program: string; cwd: string } {
  const program = runTarget(file, projectOf(file));
  return { program, cwd: runDirectory(program) };
}

async function debugFile(uri?: vscode.Uri): Promise<void> {
  const file = currentDovyFile(uri);
  if (file === undefined) {
    return;
  }
  await vscode.workspace.save(file);
  await vscode.debug.startDebugging(vscode.workspace.getWorkspaceFolder(file), {
    type: "dovy",
    request: "launch",
    name: `Debug ${path.basename(file.fsPath)}`,
    ...launched(file.fsPath),
  });
}

/** `dovy dap` stands in front of lldb-dap and builds the program it launches. */
/**
 * The file a build writes beside its output with the code the compiler
 * generates for annotations (`@Data`, `@Builder`): the debugger opens it
 * when it stops or steps in that code.
 */
function isGeneratedCode(path: string): boolean {
  return path.endsWith(".generated.dovy");
}

/** Closes the generated file where it is open. */
async function closeGeneratedCode(): Promise<void> {
  const tabs = vscode.window.tabGroups.all
    .flatMap((group) => group.tabs)
    .filter((tab) => tab.input instanceof vscode.TabInputText && isGeneratedCode(tab.input.uri.fsPath));
  if (tabs.length > 0) {
    await vscode.window.tabGroups.close(tabs, true);
  }
}

/**
 * Once the debugger is out of generated code, back in a file of the
 * program, the generated file is closed: it is shown only while the
 * program is stopped in it.
 */
async function leaveGeneratedCode(): Promise<void> {
  const session = vscode.debug.activeDebugSession;
  const item = vscode.debug.activeStackItem;
  if (session === undefined || session.type !== "dovy" || item === undefined) {
    return;
  }
  try {
    const trace = await session.customRequest("stackTrace", { threadId: item.threadId, startFrame: 0, levels: 1 });
    const path: unknown = trace?.stackFrames?.[0]?.source?.path;
    if (typeof path === "string" && !isGeneratedCode(path)) {
      await closeGeneratedCode();
    }
  } catch {
    // The program runs again: there is no stack to read.
  }
}

class DovyDebugAdapterFactory implements vscode.DebugAdapterDescriptorFactory {
  createDebugAdapterDescriptor(session: vscode.DebugSession): vscode.ProviderResult<vscode.DebugAdapterDescriptor> {
    const cwd = session.configuration.cwd ?? session.workspaceFolder?.uri.fsPath;
    return new vscode.DebugAdapterExecutable(dovyPath(), ["dap"], { cwd, env: runEnv() });
  }
}

class DovyDebugConfigurationProvider implements vscode.DebugConfigurationProvider {
  provideDebugConfigurations(folder: vscode.WorkspaceFolder | undefined): vscode.DebugConfiguration[] {
    return [
      {
        type: "dovy",
        request: "launch",
        name: "Debug Dovy project",
        program: folder?.uri.fsPath ?? "${workspaceFolder}",
        cwd: folder?.uri.fsPath ?? "${workspaceFolder}",
      },
    ];
  }

  /** F5 with no launch.json debugs the file in the editor. */
  resolveDebugConfiguration(
    folder: vscode.WorkspaceFolder | undefined,
    config: vscode.DebugConfiguration,
  ): vscode.ProviderResult<vscode.DebugConfiguration> {
    if (!config.type && !config.request && !config.name) {
      const editor = vscode.window.activeTextEditor;
      if (editor?.document.languageId !== "dovy") {
        return undefined;
      }
      config.type = "dovy";
      config.request = "launch";
      config.name = "Debug current Dovy file";
      Object.assign(config, launched(editor.document.uri.fsPath));
    }
    if (config.cwd === undefined) {
      config.cwd = folder?.uri.fsPath;
    }
    return config;
  }

  /** `"program": "${file}"` in a launch.json names a file, whose project may have packages. */
  resolveDebugConfigurationWithSubstitutedVariables(
    _folder: vscode.WorkspaceFolder | undefined,
    config: vscode.DebugConfiguration,
  ): vscode.ProviderResult<vscode.DebugConfiguration> {
    if (typeof config.program === "string" && path.isAbsolute(config.program) && config.program.endsWith(".dovy")) {
      config.program = launched(config.program).program;
    }
    return config;
  }
}

interface DovyTaskDefinition extends vscode.TaskDefinition {
  command: string;
  args?: string[];
  cwd?: string;
}

function makeTask(def: DovyTaskDefinition, scope: vscode.WorkspaceFolder | vscode.TaskScope): vscode.Task {
  const args = [def.command, ...(def.args ?? [])];
  const cwd = def.cwd ?? (typeof scope === "object" ? scope.uri.fsPath : undefined);
  const execution = new vscode.ProcessExecution(dovyPath(), args, { cwd, env: def.command === "run" ? runEnv() : extraEnv() });
  const task = new vscode.Task(def, scope, args.join(" "), "dovy", execution, ["$dovy"]);
  if (def.command === "build" || def.command === "check") {
    task.group = vscode.TaskGroup.Build;
  } else if (def.command === "test") {
    task.group = vscode.TaskGroup.Test;
  }
  task.presentationOptions = { reveal: vscode.TaskRevealKind.Always, clear: true };
  return task;
}

/** Build, run, test and check for each workspace folder that holds a `dovy.toml`. */
class DovyTaskProvider implements vscode.TaskProvider {
  async provideTasks(): Promise<vscode.Task[]> {
    const tasks: vscode.Task[] = [];
    for (const folder of vscode.workspace.workspaceFolders ?? []) {
      const manifests = await vscode.workspace.findFiles(
        new vscode.RelativePattern(folder, "**/dovy.toml"),
        "**/{node_modules,target,vendor,.git}/**",
        20,
      );
      for (const manifest of manifests) {
        const dir = path.dirname(manifest.fsPath);
        const rel = path.relative(folder.uri.fsPath, dir);
        for (const command of ["build", "run", "test", "check"]) {
          const def: DovyTaskDefinition = { type: "dovy", command, args: [], cwd: dir };
          const task = makeTask(def, folder);
          if (rel.length > 0) {
            task.name = `${command} (${rel})`;
          } else {
            task.name = command;
          }
          tasks.push(task);
        }
      }
    }
    return tasks;
  }

  resolveTask(task: vscode.Task): vscode.Task | undefined {
    const def = task.definition as DovyTaskDefinition;
    if (typeof def.command !== "string") {
      return undefined;
    }
    const scope = task.scope ?? vscode.TaskScope.Workspace;
    const resolved = makeTask(def, scope);
    resolved.name = task.name;
    return resolved;
  }
}
