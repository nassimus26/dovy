// Copyright (c) 2026 Nassim MOUALEK
// SPDX-License-Identifier: MIT OR Apache-2.0

// The Test Explorer (chapter 18.5): `test "name"` blocks are found in the
// sources, and a run is `dovy test --format teamcity`, whose service
// messages mark each test as it ends.

import * as cp from "node:child_process";
import * as fs from "node:fs";
import * as path from "node:path";
import * as vscode from "vscode";
import { DovyProfiling, builtAt } from "./profiling";
import { KINDS, projectOf, recordArguments, testBuildArguments, testLine } from "./recording";
import { findTests, TeamCityReader, TestEvent } from "./teamcity";

/** What the last run reported: test names by outcome. */
export interface TestSummary {
  passed: string[];
  failed: string[];
  skipped: string[];
}

const SKIP = /[\\/](target|\.dovy-build|node_modules|\.git)[\\/]/;

export class DovyTests implements vscode.Disposable {
  private readonly controller: vscode.TestController;
  private readonly disposables: vscode.Disposable[] = [];
  private last: TestSummary = { passed: [], failed: [], skipped: [] };

  constructor(
    private readonly dovy: () => string,
    private readonly env: () => Record<string, string>,
    private readonly profiling: DovyProfiling,
  ) {
    this.controller = vscode.tests.createTestController("dovy", "Dovy");
    this.controller.resolveHandler = async (item) => {
      if (!item) await this.discover();
    };
    this.controller.refreshHandler = () => this.discover();
    this.controller.createRunProfile(
      "Run",
      vscode.TestRunProfileKind.Run,
      (request, token) => this.run(request, token),
      true,
    );
    this.controller.createRunProfile("Run with Profiling", vscode.TestRunProfileKind.Run, (request, token) =>
      this.profile(request, token),
    );
    const watcher = vscode.workspace.createFileSystemWatcher("**/*.dovy");
    watcher.onDidCreate((uri) => this.update(uri));
    watcher.onDidChange((uri) => this.update(uri));
    watcher.onDidDelete((uri) => this.controller.items.delete(uri.toString()));
    this.disposables.push(
      this.controller,
      watcher,
      vscode.workspace.onDidChangeTextDocument((e) => {
        if (e.document.languageId === "dovy") this.fill(e.document.uri, e.document.getText());
      }),
    );
  }

  dispose(): void {
    for (const d of this.disposables) d.dispose();
  }

  /** What the last finished run reported. */
  summary(): TestSummary {
    return this.last;
  }

  /** Finds every `test` block in the workspace. */
  async discover(): Promise<void> {
    const files = await vscode.workspace.findFiles("**/*.dovy", "{**/target/**,**/.dovy-build/**,**/node_modules/**}");
    await Promise.all(files.map((uri) => this.update(uri)));
  }

  /** Runs every test in the workspace, for the extension's API. */
  async runAll(): Promise<TestSummary> {
    await this.discover();
    const request = new vscode.TestRunRequest();
    const source = new vscode.CancellationTokenSource();
    try {
      await this.run(request, source.token);
    } finally {
      source.dispose();
    }
    return this.last;
  }

  private async update(uri: vscode.Uri): Promise<void> {
    if (SKIP.test(uri.fsPath)) return;
    try {
      const bytes = await vscode.workspace.fs.readFile(uri);
      this.fill(uri, Buffer.from(bytes).toString("utf8"));
    } catch {
      this.controller.items.delete(uri.toString());
    }
  }

  /** The file's node, with one child per `test` block. */
  private fill(uri: vscode.Uri, text: string): void {
    const tests = findTests(text);
    if (tests.length === 0) {
      this.controller.items.delete(uri.toString());
      return;
    }
    let file = this.controller.items.get(uri.toString());
    if (!file) {
      file = this.controller.createTestItem(uri.toString(), vscode.workspace.asRelativePath(uri), uri);
      this.controller.items.add(file);
    }
    const children = tests.map((t) => {
      const item = this.controller.createTestItem(`${uri.toString()}::${t.name}`, t.name, uri);
      item.range = new vscode.Range(t.line, 0, t.line, 0);
      return item;
    });
    file.children.replace(children);
  }

  /** The item for a test the run reported, made if discovery missed it. */
  private itemFor(file: string | undefined, name: string, line: number | undefined): vscode.TestItem | undefined {
    if (!file) return undefined;
    const uri = vscode.Uri.file(file);
    let parent = this.controller.items.get(uri.toString());
    if (!parent) {
      parent = this.controller.createTestItem(uri.toString(), vscode.workspace.asRelativePath(uri), uri);
      this.controller.items.add(parent);
    }
    const id = `${uri.toString()}::${name}`;
    let item = parent.children.get(id);
    if (!item) {
      item = this.controller.createTestItem(id, name, uri);
      parent.children.add(item);
    }
    if (line !== undefined) item.range = new vscode.Range(line - 1, 0, line - 1, 0);
    return item;
  }

  /** The projects to run, each with the filter that selects the request. */
  private plan(request: vscode.TestRunRequest): Map<string, string | undefined> {
    const runs = new Map<string, string | undefined>();
    const add = (root: string | undefined, filter: string | undefined) => {
      if (!root) return;
      // A whole project wins over one test in it; two tests mean the whole project.
      if (runs.has(root) && runs.get(root) !== filter) runs.set(root, undefined);
      else runs.set(root, filter);
    };
    if (!request.include) {
      for (const folder of vscode.workspace.workspaceFolders ?? []) {
        for (const root of projects(folder.uri.fsPath)) add(root, undefined);
      }
      this.controller.items.forEach((file) => add(projectOf(file.uri?.fsPath), undefined));
      return runs;
    }
    for (const item of request.include) {
      const root = projectOf(item.uri?.fsPath);
      add(root, item.parent ? item.label : undefined);
    }
    return runs;
  }

  private async run(request: vscode.TestRunRequest, token: vscode.CancellationToken): Promise<void> {
    const run = this.controller.createTestRun(request);
    const summary: TestSummary = { passed: [], failed: [], skipped: [] };
    const excluded = new Set((request.exclude ?? []).map((i) => i.id));
    try {
      for (const [root, filter] of this.plan(request)) {
        if (token.isCancellationRequested) break;
        await this.runProject(root, filter, run, summary, excluded, token);
      }
    } finally {
      run.end();
      this.last = summary;
    }
  }

  /**
   * Records the tests of the request while they run, optimized, and shows
   * the recording. The runner does not name its tests, so a test is marked
   * when all of them passed, or when it ran alone.
   */
  private async profile(request: vscode.TestRunRequest, token: vscode.CancellationToken): Promise<void> {
    const kind = await this.profiling.chooseKind();
    if (kind === undefined) return;
    const run = this.controller.createTestRun(request);
    try {
      for (const [root, filter] of this.plan(request)) {
        if (token.isCancellationRequested) break;
        await this.profiling.telling(async () => {
          const name = filter ?? path.basename(root);
          const program = await this.profiling.build(name, root, (release) => testBuildArguments(release, filter));
          if (program === undefined) return undefined;
          const file = this.profiling.fileFor(root, name, kind);
          const built = builtAt(program);
          const status = await this.record(name, root, recordArguments(kind, file, program), run, token);
          const asked = (request.include ?? []).filter((i) => projectOf(i.uri?.fsPath) === root);
          for (const item of asked) {
            if (status === 0) run.passed(item);
            else if (asked.length === 1 && item.parent) run.failed(item, new vscode.TestMessage("its output says why"));
          }
          return this.profiling.show(name, file, { built, bases: [root] });
        });
      }
    } finally {
      run.end();
    }
  }

  /** Runs `dovy profile`, whose program is a test runner, which speaks in marked lines; its exit status. */
  private record(
    name: string,
    cwd: string,
    args: string[],
    run: vscode.TestRun,
    token: vscode.CancellationToken,
  ): Promise<number | null> {
    run.appendOutput(`> dovy ${args.join(" ")}\r\n`);
    return new Promise((resolve, reject) => {
      const child = cp.spawn(this.dovy(), args, {
        cwd,
        env: { ...process.env, ...this.env() },
        stdio: ["ignore", "pipe", "pipe"],
      });
      this.profiling.follow(child.pid, name);
      let rest = "";
      const say = (lines: string[]) => {
        for (const line of lines) {
          const text = testLine(line.replace(/\r$/, ""));
          if (text !== undefined) run.appendOutput(`${text}\r\n`);
        }
      };
      child.stdout.setEncoding("utf8").on("data", (chunk: string) => {
        const lines = (rest + chunk).split("\n");
        rest = lines.pop() ?? "";
        say(lines);
      });
      child.stderr
        .setEncoding("utf8")
        .on("data", (chunk: string) => run.appendOutput(chunk.replace(/\r?\n/g, "\r\n")));
      const cancel = token.onCancellationRequested(() => {
        if (child.pid !== undefined) void this.profiling.interrupt(child.pid);
      });
      const end = () => {
        cancel.dispose();
        this.profiling.unfollow(child.pid);
      };
      child.on("error", (e) => {
        end();
        reject(e);
      });
      child.on("close", (status) => {
        if (rest !== "") say([rest]);
        end();
        resolve(status);
      });
    });
  }

  private runProject(
    root: string,
    filter: string | undefined,
    run: vscode.TestRun,
    summary: TestSummary,
    excluded: Set<string>,
    token: vscode.CancellationToken,
  ): Promise<void> {
    const args = ["test", "--format", "teamcity"];
    if (filter !== undefined) args.push(filter);
    run.appendOutput(`> dovy ${args.join(" ")}\r\n`);
    return new Promise((resolve) => {
      const child = cp.spawn(this.dovy(), args, {
        cwd: root,
        env: { ...process.env, ...this.env(), NO_COLOR: "1" },
      });
      const reader = new TeamCityReader();
      const started = new Map<string, { item: vscode.TestItem; failed: boolean }>();
      const handle = (events: TestEvent[]) => {
        for (const e of events) {
          if (e.kind === "output") {
            run.appendOutput(e.text.replace(/\r?\n/g, "\r\n"));
            continue;
          }
          if (e.kind === "started") {
            const item = this.itemFor(e.file, e.name, e.line);
            if (item && !excluded.has(item.id)) {
              started.set(e.id, { item, failed: false });
              run.started(item);
            }
            continue;
          }
          const s = started.get(e.id);
          if (!s) continue;
          if (e.kind === "failed") {
            s.failed = true;
            const message = new vscode.TestMessage(e.details || e.message);
            if (s.item.uri && s.item.range) message.location = new vscode.Location(s.item.uri, s.item.range);
            run.failed(s.item, message);
            summary.failed.push(s.item.label);
          } else if (e.kind === "ignored") {
            s.failed = true;
            run.skipped(s.item);
            summary.skipped.push(s.item.label);
          } else if (e.kind === "finished") {
            if (!s.failed) {
              run.passed(s.item, e.durationMs);
              summary.passed.push(s.item.label);
            }
            started.delete(e.id);
          }
        }
      };
      child.stdout.setEncoding("utf8");
      child.stdout.on("data", (chunk: string) => handle(reader.push(chunk)));
      child.stderr.setEncoding("utf8");
      child.stderr.on("data", (chunk: string) => run.appendOutput(chunk.replace(/\r?\n/g, "\r\n")));
      const cancel = token.onCancellationRequested(() => child.kill());
      let finished = false;
      const done = (error?: Error) => {
        if (finished) return;
        finished = true;
        handle(reader.end());
        // A test that started and never finished: the run stopped in it.
        for (const s of started.values()) {
          run.errored(s.item, new vscode.TestMessage(error ? error.message : "the test run stopped"));
          summary.failed.push(s.item.label);
        }
        cancel.dispose();
        resolve();
      };
      child.on("error", (error) => {
        run.appendOutput(`cannot start ${this.dovy()}: ${error.message}\r\n`);
        done(error);
      });
      child.on("close", () => done());
    });
  }
}

/** The projects at the top of a workspace folder. */
function projects(folder: string): string[] {
  return fs.existsSync(path.join(folder, "dovy.toml")) ? [folder] : [];
}
