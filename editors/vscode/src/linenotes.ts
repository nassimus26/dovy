// Copyright (c) 2026 Nassim MOUALEK
// SPDX-License-Identifier: MIT OR Apache-2.0

// The times of the last recording at the ends of the lines (chapter 20.9).
// `dovy lsp` works them out and shows them as inlay hints; the extension
// tells it which recording is the last, and when to show none.

import * as vscode from "vscode";
import type { LanguageClient } from "vscode-languageclient/node";

const ANNOTATE = "dovy.profile.annotate";
const CLEAR = "dovy.profile.clear";

/** A recording, and what is known of its program. */
export interface LastRecording {
  path: string;
  /** When the program was built, in milliseconds since 1970. */
  built?: number;
  /** Directories that the places of the recording may be relative to. */
  bases?: string[];
}

/** What the server found: the lines with a note, and the files that changed since the build. */
export interface Annotated {
  lines: number;
  changed: string[];
}

export class DovyLineNotes implements vscode.Disposable {
  private readonly disposables: vscode.Disposable[] = [];
  private recording: LastRecording | undefined;
  private found: Annotated | undefined;

  constructor(
    private readonly client: () => LanguageClient | undefined,
    private readonly output: vscode.LogOutputChannel,
  ) {
    this.disposables.push(
      vscode.commands.registerCommand("dovy.toggleLineTimes", () =>
        settings().update("profiling.lineTimes", !shown(), target()),
      ),
      vscode.workspace.onDidChangeConfiguration((e) => {
        if (e.affectsConfiguration("dovy.profiling.lineTimes")) void this.tell();
      }),
    );
  }

  dispose(): void {
    this.disposables.forEach((d) => d.dispose());
  }

  /** What is shown now, for the extension's tests. */
  last(): Annotated | undefined {
    return this.found;
  }

  /** Shows `recording` in the sources. */
  async show(recording: LastRecording): Promise<void> {
    this.recording = recording;
    await this.tell();
  }

  /** Shows a recording that was opened, unless its lines are shown already. */
  async opened(path: string): Promise<void> {
    if (this.recording?.path !== path) await this.show({ path });
  }

  /** Tells the server, also one that has just started. */
  async tell(): Promise<void> {
    const client = this.client();
    // A `dovy` up to 0.5.8 has no such command.
    const known = client?.initializeResult?.capabilities.executeCommandProvider?.commands ?? [];
    if (client === undefined || !known.includes(ANNOTATE)) return;
    const wanted = shown() ? this.recording : undefined;
    if (wanted === undefined && this.found === undefined) return;
    this.found = undefined;
    try {
      if (wanted === undefined) {
        await client.sendRequest("workspace/executeCommand", { command: CLEAR, arguments: [] });
        return;
      }
      const folders = (vscode.workspace.workspaceFolders ?? []).map((f) => f.uri.fsPath);
      const found = await client.sendRequest<Annotated>("workspace/executeCommand", {
        command: ANNOTATE,
        arguments: [{ path: wanted.path, built: wanted.built, bases: [...(wanted.bases ?? []), ...folders] }],
      });
      if (this.recording === wanted) this.found = found;
      for (const file of found.changed) {
        this.output.info(`${file} was changed after the program was built: its lines show nothing of ${wanted.path}`);
      }
    } catch (e) {
      // The recording itself is shown, or says why not.
      this.output.warn(`the times of ${wanted?.path ?? "the lines"} are not shown: ${e instanceof Error ? e.message : e}`);
    }
  }
}

function settings(): vscode.WorkspaceConfiguration {
  return vscode.workspace.getConfiguration("dovy");
}

function shown(): boolean {
  return settings().get<boolean>("profiling.lineTimes", true);
}

/** Where the setting is changed: where it is set already, else for the user. */
function target(): vscode.ConfigurationTarget {
  const at = settings().inspect("profiling.lineTimes");
  if (at?.workspaceFolderValue !== undefined) return vscode.ConfigurationTarget.WorkspaceFolder;
  return at?.workspaceValue !== undefined ? vscode.ConfigurationTarget.Workspace : vscode.ConfigurationTarget.Global;
}
