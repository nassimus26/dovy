// Copyright (c) 2026 Nassim MOUALEK
// SPDX-License-Identifier: MIT OR Apache-2.0

// Run with Profiling (chapter 20.9): a file is built as Run does, but
// optimized, started in a terminal under `dovy profile KIND -- PROGRAM`,
// which records it until it ends or is stopped, and its recording opened.
// The view of a `.dovyrec` file is the page of `dovy profile export`; the
// extension opens the sources that it asks for.

import * as cp from "node:child_process";
import * as fs from "node:fs";
import * as os from "node:os";
import * as path from "node:path";
import * as vscode from "vscode";
import type { DovyLineNotes, LastRecording } from "./linenotes";
import {
  KINDS,
  ProfileKind,
  buildArguments,
  built,
  declarationOf,
  exportArguments,
  exportError,
  findPlace,
  lacksReleaseTools,
  nothingRecorded,
  problem,
  projectOf,
  recordArguments,
  recordingFile,
  runDirectory,
  runTarget,
  sourceArguments,
} from "./recording";

/** A message for the user, and where its button leads. */
class Refused extends Error {
  constructor(
    message: string,
    readonly button?: string,
    readonly press?: () => void,
  ) {
    super(message);
  }
}

/** The output of a command that has ended, and its exit status. */
interface Ended {
  status: number | null;
  stdout: string;
  stderr: string;
}

/** A recording being shown, for the extension's tests. */
export interface ShownRecording {
  file: string;
  html: string;
  /** What the page asks for when a row is clicked. */
  open(row: Row): Promise<boolean>;
  /** What the page was last told to say. */
  said(): string | undefined;
}

/** A row of the page whose source is asked for. */
interface Row {
  name: string;
  place: string;
  origin: string;
  /** The row is a line, not a function: no declaration is looked for. */
  line?: boolean;
  /** Go into the source, not only show it. */
  enter?: boolean;
}

const VIEW = "dovy.recording";

/** When `program` was built, in milliseconds since 1970. */
export function builtAt(program: string): number | undefined {
  const at = fs.statSync(program, { throwIfNoEntry: false })?.mtimeMs;
  return at === undefined ? undefined : Math.floor(at);
}

/**
 * Waits for `pid` to end, 10 seconds at most: a task whose terminal was
 * closed is over for the editor while its recording is still being written.
 */
async function gone(pid: number | undefined): Promise<void> {
  for (let i = 0; pid !== undefined && i < 200; i++) {
    try {
      process.kill(pid, 0);
    } catch {
      return;
    }
    await new Promise((r) => setTimeout(r, 50));
  }
}

export class DovyProfiling implements vscode.Disposable, vscode.CustomReadonlyEditorProvider {
  private readonly disposables: vscode.Disposable[] = [];
  private readonly status = vscode.window.createStatusBarItem(vscode.StatusBarAlignment.Left);
  /** The processes that record now, by the name of what they run. */
  private readonly running = new Map<number, string>();
  private shown: ShownRecording | undefined;
  /** The files that show the library's sources, by toolchain and name. */
  private readonly sources = new Map<string, string | undefined>();
  /** The line that a row shows. */
  private readonly mark = vscode.window.createTextEditorDecorationType({
    isWholeLine: true,
    backgroundColor: new vscode.ThemeColor("editor.rangeHighlightBackground"),
    overviewRulerColor: new vscode.ThemeColor("editorOverviewRuler.rangeHighlightForeground"),
  });

  constructor(
    private readonly dovy: () => string,
    private readonly env: () => Record<string, string>,
    private readonly storage: vscode.Uri,
    private readonly output: vscode.LogOutputChannel,
    private readonly notes: DovyLineNotes,
  ) {
    this.status.command = "dovy.stopProfiling";
    this.status.tooltip = "Stop the program and show what was recorded";
    this.disposables.push(
      this.status,
      this.mark,
      vscode.commands.registerCommand("dovy.stopProfiling", () => this.stop()),
      vscode.window.registerCustomEditorProvider(VIEW, this, {
        supportsMultipleEditorsPerDocument: true,
        webviewOptions: { retainContextWhenHidden: true },
      }),
    );
  }

  dispose(): void {
    this.disposables.forEach((d) => d.dispose());
  }

  /** The recording last shown. */
  last(): ShownRecording | undefined {
    return this.shown;
  }

  /** Asks what to record. */
  async chooseKind(title = "Run with Profiling", kinds = KINDS): Promise<ProfileKind | undefined> {
    const chosen = await vscode.window.showQuickPick(
      kinds.map((records) => ({ label: records.title, detail: records.detail, records })),
      { title, placeHolder: "What to record" },
    );
    return chosen?.records;
  }

  /** Builds, runs and records `uri`, and shows the recording; its file, or undefined when there is none. */
  async profileFile(uri: vscode.Uri, kind: ProfileKind): Promise<string | undefined> {
    const source = uri.fsPath;
    return this.telling(async () => {
      const root = projectOf(source);
      const target = runTarget(source, root);
      const cwd = runDirectory(target);
      const name = path.basename(target, ".dovy");
      const file = this.fileFor(root, name, kind);
      const script = root === undefined ? path.join(path.dirname(file), name) : undefined;
      const program = await this.build(name, cwd, (release) =>
        buildArguments(target, release, script),
      );
      if (program === undefined) return undefined;
      const scope = vscode.workspace.getWorkspaceFolder(uri) ?? vscode.TaskScope.Workspace;
      const built = builtAt(program);
      await this.record(name, scope, cwd, recordArguments(kind, file, program));
      return this.show(name, file, { built, bases: [cwd] });
    });
  }

  /** Runs `work`, and says what it refuses. */
  async telling<T>(work: () => Promise<T | undefined>): Promise<T | undefined> {
    try {
      return await work();
    } catch (e) {
      const { button, press } = e instanceof Refused ? e : { button: undefined, press: undefined };
      const message = e instanceof Error ? e.message : String(e);
      this.output.error(message);
      // Not awaited: a test must not wait for someone to answer.
      void vscode.window.showErrorMessage(message, ...(button ? [button] : [])).then((b) => b && press?.());
      return undefined;
    }
  }

  /** The file of a new recording, in a directory that exists. */
  fileFor(root: string | undefined, name: string, kind: ProfileKind): string {
    const file = recordingFile(root, path.join(this.storage.fsPath, "profile"), name, kind, new Date());
    fs.mkdirSync(path.dirname(file), { recursive: true });
    return file;
  }

  /**
   * The program that `args` builds, optimized unless LLVM's tools are
   * missing; undefined when the user cancels.
   */
  async build(name: string, cwd: string, args: (release: boolean) => string[]): Promise<string | undefined> {
    return vscode.window.withProgress(
      { location: vscode.ProgressLocation.Notification, title: `Building ${name} for profiling`, cancellable: true },
      async (_, token) => {
        const usage = await this.run(["profile"], cwd, token);
        if (token.isCancellationRequested) return undefined;
        const missing = problem(usage.stdout + usage.stderr);
        if (missing !== undefined) {
          throw new Refused(missing, "Select Toolchain…", () => {
            void vscode.commands.executeCommand("dovy.selectToolchain");
          });
        }
        const make = async (release: boolean) => {
          const words = args(release);
          const done = await this.run(words, cwd, token);
          this.output.info(`dovy ${words.join(" ")}\n${done.stdout}${done.stderr}`);
          return done;
        };
        let done = await make(true);
        if (done.status !== 0 && lacksReleaseTools(done.stdout + done.stderr)) {
          void vscode.window.showWarningMessage(
            "The release build needs tools that are not here: the dev build is measured instead, which is not optimized.",
          );
          done = await make(false);
        }
        if (token.isCancellationRequested) return undefined;
        if (done.status !== 0) {
          const first = /^error(?:\[[^\]]*\])?: .*$/m.exec(done.stdout + done.stderr)?.[0];
          throw new Refused(`${name} does not build: ${first ?? "the output says why."}`, "Show Output", () =>
            this.output.show(),
          );
        }
        const programs = built(`${done.stdout}\n${done.stderr}`);
        if (programs.length !== 1) {
          throw new Refused(
            programs.length === 0
              ? "There is no program here to profile: dovy built none."
              : `${programs.length} programs were built: open a file of the one to profile.`,
          );
        }
        return path.resolve(cwd, programs[0]);
      },
    );
  }

  /**
   * Runs the program in a terminal, where it reads and writes as when it is
   * run, until it ends or is stopped. Ctrl-C, closing the terminal and
   * Terminate Task keep the recording too.
   */
  private record(
    name: string,
    scope: vscode.WorkspaceFolder | vscode.TaskScope,
    cwd: string,
    args: string[],
  ): Promise<void> {
    const task = new vscode.Task(
      { type: "dovy", command: "profile", args: args.slice(1), cwd },
      scope,
      `profile ${name}`,
      "dovy",
      new vscode.ProcessExecution(this.dovy(), args, { cwd, env: this.env() }),
      [],
    );
    task.presentationOptions = { reveal: vscode.TaskRevealKind.Always, clear: true };
    return new Promise((resolve, reject) => {
      let started: vscode.TaskExecution | undefined;
      let pid: number | undefined;
      // A task may end before `executeTask` answers: it is known by its arguments.
      const mine = (e: vscode.TaskExecution) =>
        e === started ||
        (e.task.definition.type === "dovy" &&
          JSON.stringify(e.task.definition.args) === JSON.stringify(task.definition.args));
      const events = vscode.Disposable.from(
        vscode.tasks.onDidStartTaskProcess((e) => {
          if (mine(e.execution)) {
            pid = e.processId;
            this.follow(pid, name);
          }
        }),
        // Also when the process could not be started.
        vscode.tasks.onDidEndTask((e) => {
          if (mine(e.execution)) {
            events.dispose();
            void gone(pid).then(() => {
              this.unfollow(pid);
              resolve();
            });
          }
        }),
      );
      vscode.tasks.executeTask(task).then(
        (e) => (started = e),
        (e) => {
          events.dispose();
          reject(e);
        },
      );
    });
  }

  /** Counts `pid` among what Stop Profiling stops. */
  follow(pid: number | undefined, name: string): void {
    if (pid !== undefined) this.running.set(pid, name);
    this.update();
  }

  unfollow(pid: number | undefined): void {
    if (pid !== undefined) this.running.delete(pid);
    this.update();
  }

  private update(): void {
    void vscode.commands.executeCommand("setContext", "dovy.profiling", this.running.size > 0);
    if (this.running.size === 0) return this.status.hide();
    this.status.text = `$(debug-stop) Profiling ${[...this.running.values()].join(", ")}`;
    this.status.show();
  }

  /** Ends what is being recorded, as Ctrl-C does, which keeps the recordings. */
  stop(): void {
    for (const pid of this.running.keys()) void this.interrupt(pid);
  }

  /** Ctrl-C for one process that is recorded. */
  async interrupt(pid: number): Promise<void> {
    if (process.platform !== "win32") {
      try {
        process.kill(pid, "SIGINT");
      } catch {
        // It has just ended.
      }
      return;
    }
    // Windows has no such signal: `kill` ends a process at once, and the
    // recording is lost. The terminal it runs in is given the key.
    for (const terminal of vscode.window.terminals) {
      if ((await terminal.processId) === pid) {
        terminal.sendText("\u0003", false);
        return;
      }
    }
    // Tests run without a terminal: they end, and what they started.
    cp.execFile("taskkill", ["/pid", String(pid), "/T", "/F"], () => undefined);
  }

  /**
   * Opens the recording that was made, and shows its times in the sources,
   * or says why there is none.
   */
  async show(name: string, file: string, of: Omit<LastRecording, "path">): Promise<string | undefined> {
    if (!fs.existsSync(file)) {
      throw new Refused(`${name} was not recorded: its output says why.`);
    }
    const nothing = nothingRecorded(await this.export(file, "json"));
    if (nothing !== undefined) {
      void vscode.window.showWarningMessage(`Nothing of ${name} was recorded: ${nothing}`);
      return undefined;
    }
    void this.notes.show({ path: file, ...of });
    await vscode.commands.executeCommand("vscode.openWith", vscode.Uri.file(file), VIEW);
    return file;
  }

  private async export(file: string, format: "html" | "json", against?: string): Promise<string> {
    const done = await this.run(exportArguments(file, format, against), path.dirname(file));
    if (done.status !== 0) throw new Refused(exportError(done.stderr));
    return done.stdout;
  }

  /** Runs `dovy` without a terminal, to its end or until `token` cancels it. */
  private run(args: string[], cwd: string, token?: vscode.CancellationToken): Promise<Ended> {
    return new Promise((resolve, reject) => {
      const child = cp.spawn(this.dovy(), args, {
        cwd,
        env: { ...process.env, ...this.env(), NO_COLOR: "1" },
        stdio: ["ignore", "pipe", "pipe"],
      });
      const ended: Ended = { status: null, stdout: "", stderr: "" };
      child.stdout.setEncoding("utf8").on("data", (s: string) => (ended.stdout += s));
      child.stderr.setEncoding("utf8").on("data", (s: string) => (ended.stderr += s));
      const cancel = token?.onCancellationRequested(() => child.kill());
      child.on("error", (e) => {
        cancel?.dispose();
        reject(
          new Refused(`Cannot start ${this.dovy()}: ${e.message}.`, "Select Toolchain…", () => {
            void vscode.commands.executeCommand("dovy.selectToolchain");
          }),
        );
      });
      child.on("close", (status) => {
        cancel?.dispose();
        resolve({ ...ended, status });
      });
    });
  }

  /** Has the source that `place` is in, such as `<prelude>:12`, written out by `dovy`, which has it inside. */
  private async librarySource(place: string): Promise<void> {
    const name = place.replace(/:\d+$/, "");
    const key = `${this.dovy()}\n${name}`;
    // The system may have cleared its temporary files since.
    if (fs.existsSync(this.sources.get(key) ?? "")) return;
    const done = await this.run(sourceArguments(name), os.tmpdir());
    const source = done.status === 0 ? done.stdout.trim() : "";
    this.sources.set(key, fs.existsSync(source) ? source : undefined);
  }

  /** The column where a source is shown: another than the recording's, which stays in sight. */
  private beside(panel: vscode.WebviewPanel): vscode.ViewColumn {
    const other = vscode.window.tabGroups.all.find((g) => g.viewColumn !== panel.viewColumn);
    return other?.viewColumn ?? vscode.ViewColumn.Beside;
  }

  openCustomDocument(uri: vscode.Uri): vscode.CustomDocument {
    return { uri, dispose: () => {} };
  }

  async resolveCustomEditor(document: vscode.CustomDocument, panel: vscode.WebviewPanel): Promise<void> {
    const file = document.uri.fsPath;
    panel.webview.options = { enableScripts: true, localResourceRoots: [] };
    let said: string | undefined;
    const say = (text: string) => {
      said = text;
      void panel.webview.postMessage({ type: "say", text });
    };
    // Of the rows one goes through, only the last is answered.
    let asked = 0;
    const open = async (row: Row): Promise<boolean> => {
      const turn = ++asked;
      if (row.place.startsWith("<")) await this.librarySource(row.place);
      if (turn !== asked) return false;
      const bases = [projectOf(file), ...(vscode.workspace.workspaceFolders ?? []).map((f) => f.uri.fsPath)];
      const found = findPlace(
        row.place,
        bases.filter((b) => b !== undefined),
        (name) => this.sources.get(`${this.dovy()}\n${name}`),
      );
      if (found === undefined) {
        say(
          row.origin === "project"
            ? `${row.place} is not on this machine.`
            : row.origin === "library"
              ? `This version of Dovy does not show the source of ${row.name}.`
              : `${row.name} has no Dovy source: it is the runtime's, C's or the system's.`,
        );
        return false;
      }
      const document = await vscode.workspace.openTextDocument(found.file);
      if (turn !== asked) return false;
      const line = row.line ? found.line : declarationOf(document.getText().split(/\r?\n/), row.name, found.line);
      say(row.line ? row.place : `${row.name}: ${row.place}`);
      const at = document.lineAt(Math.min(line, document.lineCount - 1)).range;
      const editor = await vscode.window.showTextDocument(document, {
        viewColumn: this.beside(panel),
        preserveFocus: !row.enter,
        preview: true,
        selection: new vscode.Range(at.start, at.start),
      });
      editor.revealRange(at, vscode.TextEditorRevealType.InCenterIfOutsideViewport);
      for (const e of vscode.window.visibleTextEditors) e.setDecorations(this.mark, e === editor ? [at] : []);
      return true;
    };
    const fill = async (against?: string) => {
      const html = await this.export(file, "html", against);
      panel.webview.html = html;
      this.shown = { file, html, open, said: () => said };
    };
    panel.webview.onDidReceiveMessage((m: { type: string } & Partial<Row>) => {
      if (m.type === "open") {
        const row = { name: m.name ?? "", place: m.place ?? "", origin: m.origin ?? "", line: m.line, enter: m.enter };
        void this.telling(() => open(row));
      } else if (m.type === "compare") {
        void this.telling(async () => {
          const chosen = await vscode.window.showOpenDialog({
            title: "The Recording to Compare With",
            defaultUri: vscode.Uri.file(path.dirname(file)),
            filters: { "Dovy recordings": ["dovyrec"] },
          });
          if (chosen?.[0] !== undefined) await fill(chosen[0].fsPath);
        });
      }
    });
    try {
      await fill();
      void this.notes.opened(file);
    } catch (e) {
      const why = e instanceof Error ? e.message : String(e);
      const text = `${path.basename(file)} cannot be read: ${why}`;
      panel.webview.html = `<!DOCTYPE html><html><body><p>${text.replace(/&/g, "&amp;").replace(/</g, "&lt;")}</p></body></html>`;
    }
  }
}
