// Copyright (c) 2026 Nassim MOUALEK
// SPDX-License-Identifier: MIT OR Apache-2.0

// Run with Profiling (chapter 20.9): a file is built as Run does, but
// optimized, started in a terminal under `dovy profile KIND -- PROGRAM`,
// which records it until it ends or is stopped, and its recording opened.
// The view of a `.dovyrec` file is the page of `dovy profile export`; the
// extension opens the sources that it asks for.

import * as cp from "node:child_process";
import * as fs from "node:fs";
import * as path from "node:path";
import * as vscode from "vscode";
import {
  KINDS,
  ProfileKind,
  buildArguments,
  buildTarget,
  built,
  exportArguments,
  exportError,
  findPlace,
  lacksReleaseTools,
  nothingRecorded,
  problem,
  projectOf,
  recordArguments,
  recordingFile,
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
  /** What the page asks for when a row is opened. */
  open(place: string): Promise<boolean>;
}

const VIEW = "dovy.recording";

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

  constructor(
    private readonly dovy: () => string,
    private readonly env: () => Record<string, string>,
    private readonly storage: vscode.Uri,
    private readonly output: vscode.LogOutputChannel,
  ) {
    this.status.command = "dovy.stopProfiling";
    this.status.tooltip = "Stop the program and show what was recorded";
    this.disposables.push(
      this.status,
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
  async chooseKind(): Promise<ProfileKind | undefined> {
    const chosen = await vscode.window.showQuickPick(
      KINDS.map((records) => ({ label: records.title, detail: records.detail, records })),
      { title: "Run with Profiling", placeHolder: "What to record" },
    );
    return chosen?.records;
  }

  /** Builds, runs and records `uri`, and shows the recording; its file, or undefined when there is none. */
  async profileFile(uri: vscode.Uri, kind: ProfileKind): Promise<string | undefined> {
    const source = uri.fsPath;
    return this.telling(async () => {
      const root = projectOf(source);
      const target = buildTarget(source, root);
      const name = path.basename(target, ".dovy");
      const file = this.fileFor(root, name, kind);
      const script = root === undefined ? path.join(path.dirname(file), name) : undefined;
      const program = await this.build(name, path.dirname(source), (release) =>
        buildArguments(target, release, script),
      );
      if (program === undefined) return undefined;
      const scope = vscode.workspace.getWorkspaceFolder(uri) ?? vscode.TaskScope.Workspace;
      await this.record(name, scope, path.dirname(source), recordArguments(kind, file, program));
      return this.show(name, file);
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
    if (process.platform === "win32") {
      throw new Refused("dovy profile runs on macOS and Linux, not on Windows yet.");
    }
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
    for (const pid of this.running.keys()) {
      try {
        process.kill(pid, "SIGINT");
      } catch {
        // It has just ended.
      }
    }
  }

  /** Opens the recording that was made, or says why there is none. */
  async show(name: string, file: string): Promise<string | undefined> {
    if (!fs.existsSync(file)) {
      throw new Refused(`${name} was not recorded: its output says why.`);
    }
    const nothing = nothingRecorded(await this.export(file, "json"));
    if (nothing !== undefined) {
      void vscode.window.showWarningMessage(`Nothing of ${name} was recorded: ${nothing}`);
      return undefined;
    }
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

  openCustomDocument(uri: vscode.Uri): vscode.CustomDocument {
    return { uri, dispose: () => {} };
  }

  async resolveCustomEditor(document: vscode.CustomDocument, panel: vscode.WebviewPanel): Promise<void> {
    const file = document.uri.fsPath;
    panel.webview.options = { enableScripts: true, localResourceRoots: [] };
    const say = (text: string) => void panel.webview.postMessage({ type: "say", text });
    const open = async (name: string, place: string, project: boolean): Promise<boolean> => {
      const bases = [projectOf(file), ...(vscode.workspace.workspaceFolders ?? []).map((f) => f.uri.fsPath)];
      const found = findPlace(
        place,
        bases.filter((b) => b !== undefined),
      );
      if (found === undefined) {
        say(
          project
            ? `${place} is not on this machine.`
            : `${name} is not in your code: its callers, above it in the tree, are.`,
        );
        return false;
      }
      const at = new vscode.Range(found.line, 0, found.line, 0);
      await vscode.window.showTextDocument(vscode.Uri.file(found.file), { selection: at, viewColumn: panel.viewColumn });
      return true;
    };
    const fill = async (against?: string) => {
      const html = await this.export(file, "html", against);
      panel.webview.html = html;
      this.shown = { file, html, open: (place) => open(place, place, true) };
    };
    panel.webview.onDidReceiveMessage((m: { type: string; name?: string; place?: string; origin?: string }) => {
      if (m.type === "open") {
        void this.telling(() => open(m.name ?? "", m.place ?? "", m.origin === "project"));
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
    } catch (e) {
      const why = e instanceof Error ? e.message : String(e);
      const text = `${path.basename(file)} cannot be read: ${why}`;
      panel.webview.html = `<!DOCTYPE html><html><body><p>${text.replace(/&/g, "&amp;").replace(/</g, "&lt;")}</p></body></html>`;
    }
  }
}
