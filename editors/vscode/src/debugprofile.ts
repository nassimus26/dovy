// Copyright (c) 2026 Nassim MOUALEK
// SPDX-License-Identifier: MIT OR Apache-2.0

// Profiling in the debugger (chapter 20.9): while a program is debugged, a
// button of the debug toolbar records it through `dovy dap`, and another
// stops the recording and opens it where Run with Profiling does. Only an
// adapter that says it can record is asked: another gives the request to
// lldb-dap, which ends at one it does not know.

import * as path from "node:path";
import * as vscode from "vscode";
import type { DovyProfiling } from "./profiling";
import { KINDS, ProfileKind, debuggerKinds, kindInDebugger } from "./recording";

/** A debug session whose adapter records. */
interface Recorded {
  session: vscode.DebugSession;
  kinds: ProfileKind[];
  state: "idle" | "starting" | "recording" | "stopping";
}

/** The answer to `dovy/stopProfile`. */
interface Stopped {
  path: string;
  built?: number;
}

export class DovyDebugProfiling implements vscode.Disposable {
  private readonly disposables: vscode.Disposable[] = [];
  private readonly sessions = new Map<string, Recorded>();

  constructor(private readonly profiling: DovyProfiling) {
    this.disposables.push(
      vscode.commands.registerCommand("dovy.startDebugProfiling", () => this.choose()),
      vscode.commands.registerCommand("dovy.stopDebugProfiling", () => this.stop()),
      vscode.debug.registerDebugAdapterTrackerFactory("dovy", {
        createDebugAdapterTracker: (session) => ({
          onDidSendMessage: (m: unknown) => {
            const ids = debuggerKinds(m);
            if (ids === undefined) return;
            const kinds = KINDS.filter((k) => ids.includes(k.id)).map(kindInDebugger);
            this.sessions.set(session.id, { session, kinds, state: "idle" });
            this.update();
          },
        }),
      }),
      vscode.debug.onDidReceiveDebugSessionCustomEvent((e) => {
        if (e.event === "dovy/profile") this.told(e.session, e.body);
      }),
      vscode.debug.onDidChangeActiveDebugSession(() => this.update()),
      vscode.debug.onDidTerminateDebugSession((s) => {
        this.sessions.delete(s.id);
        this.update();
      }),
    );
  }

  dispose(): void {
    this.disposables.forEach((d) => d.dispose());
  }

  /** The session in front, when its adapter records. */
  private current(): Recorded | undefined {
    return this.sessions.get(vscode.debug.activeDebugSession?.id ?? "");
  }

  /** Whether the session in front can record, and whether it does. */
  state(): Recorded["state"] | undefined {
    return this.current()?.state;
  }

  private update(): void {
    const state = this.state();
    void vscode.commands.executeCommand("setContext", "dovy.debugProfiling", state ?? "none");
  }

  private set(r: Recorded, state: Recorded["state"]): void {
    r.state = state;
    this.update();
  }

  private async choose(): Promise<void> {
    const r = this.current();
    if (r === undefined) return this.refuse();
    const kind = await this.profiling.chooseKind("Record the Debugged Program", r.kinds);
    if (kind !== undefined) await this.start(kind.id);
  }

  private refuse(): void {
    void vscode.window.showWarningMessage(
      vscode.debug.activeDebugSession?.type === "dovy"
        ? "This version of Dovy does not record a program in the debugger: it needs a version after 0.5.8."
        : "Debug a Dovy program first.",
    );
  }

  /** Starts to record the debugged program; whether it did. */
  async start(kind: ProfileKind["id"]): Promise<boolean> {
    const r = this.current();
    if (r === undefined) {
      this.refuse();
      return false;
    }
    if (r.state !== "idle") return false;
    this.set(r, "starting");
    try {
      await r.session.customRequest("dovy/startProfile", { kind });
      this.set(r, "recording");
      return true;
    } catch (e) {
      this.set(r, "idle");
      void this.profiling.telling(() => Promise.reject(e));
      return false;
    }
  }

  /** Stops the recording and shows it; its file. */
  async stop(): Promise<string | undefined> {
    const r = this.current();
    if (r === undefined || r.state !== "recording") return undefined;
    this.set(r, "stopping");
    return this.take(r);
  }

  private async take(r: Recorded): Promise<string | undefined> {
    let done: Stopped;
    try {
      done = await r.session.customRequest("dovy/stopProfile");
    } catch (e) {
      // Refused while the program is stopped: the recording goes on. One
      // that is lost is told by an event.
      if (r.state === "stopping") this.set(r, "recording");
      void this.profiling.telling(() => Promise.reject(e));
      return undefined;
    }
    this.set(r, "idle");
    const { program, cwd } = r.session.configuration;
    const name = typeof program === "string" && program !== "" ? path.basename(program, ".dovy") : r.session.name;
    return this.profiling.telling(() =>
      this.profiling.show(name, done.path, {
        built: done.built,
        bases: [cwd].filter((d): d is string => typeof d === "string"),
      }),
    );
  }

  /** What the adapter says by itself. */
  private told(session: vscode.DebugSession, body: { state?: string; message?: string }): void {
    const r = this.sessions.get(session.id);
    if (r === undefined) return;
    if (body.state === "lost") {
      this.set(r, "idle");
      void vscode.window.showWarningMessage(`Nothing was kept of the recording: ${body.message ?? "it was lost"}.`);
    } else if (body.state === "ended" && r.state === "recording") {
      // Asked to stop while the program was stopped: it was read once the
      // program went on.
      this.set(r, "stopping");
      void this.take(r);
    }
  }
}
