// Copyright (c) 2026 Nassim MOUALEK
// SPDX-License-Identifier: MIT OR Apache-2.0

// Dovy-UI previews in VS Code (chapter 30.8): every function marked
// `@Preview` drawn by `dovy test --previews DIR` with the reference
// rasterizer, shown side by side in a panel beside the editor and drawn
// again each time a Dovy file of the project is saved.

import { execFile } from "node:child_process";
import * as fs from "node:fs";
import * as os from "node:os";
import * as path from "node:path";
import * as vscode from "vscode";

/** One preview drawn: its name and its image. */
export interface PreviewImage {
  name: string;
  file: string;
}

export class DovyPreviews implements vscode.Disposable {
  private panel: vscode.WebviewPanel | undefined;
  private root: string | undefined;
  private round = 0;
  private timer: NodeJS.Timeout | undefined;
  private readonly base = fs.mkdtempSync(path.join(os.tmpdir(), "dovy-previews-"));
  private readonly subscriptions: vscode.Disposable[] = [];
  private last: PreviewImage[] = [];

  constructor(
    private readonly dovy: () => string,
    private readonly env: () => Record<string, string>,
    private readonly log: vscode.LogOutputChannel,
  ) {
    this.subscriptions.push(
      vscode.workspace.onDidSaveTextDocument((doc) => {
        if (this.panel && this.root && doc.languageId === "dovy" && doc.uri.fsPath.startsWith(this.root)) {
          if (this.timer) clearTimeout(this.timer);
          this.timer = setTimeout(() => void this.refresh(), 300);
        }
      }),
    );
  }

  /** Opens the panel for the project of the active file and draws its previews. */
  async show(uri?: vscode.Uri): Promise<PreviewImage[]> {
    const file = uri?.fsPath ?? vscode.window.activeTextEditor?.document.uri.fsPath;
    const start = file ? path.dirname(file) : vscode.workspace.workspaceFolders?.[0]?.uri.fsPath;
    const root = start ? projectRoot(start) : undefined;
    if (!root) {
      void vscode.window.showErrorMessage("Dovy previews need a file inside a project with a dovy.toml.");
      return [];
    }
    this.root = root;
    if (!this.panel) {
      this.panel = vscode.window.createWebviewPanel(
        "dovy.previews",
        "Dovy Previews",
        { viewColumn: vscode.ViewColumn.Beside, preserveFocus: true },
        { localResourceRoots: [vscode.Uri.file(this.base)] },
      );
      this.panel.onDidDispose(() => (this.panel = undefined));
    }
    this.panel.reveal(vscode.ViewColumn.Beside, true);
    return this.refresh();
  }

  /** Draws the previews again; each round writes to a folder of its own. */
  async refresh(): Promise<PreviewImage[]> {
    const panel = this.panel;
    const root = this.root;
    if (!panel || !root) return [];
    this.round += 1;
    const dir = path.join(this.base, String(this.round));
    panel.webview.html = page(panel.webview, this.last, "Drawing…");
    const result = await run(this.dovy(), ["test", "--previews", dir], root, this.env());
    if (result.code !== 0) {
      this.log.warn(`dovy test --previews failed:\n${result.stderr}`);
      panel.webview.html = page(panel.webview, this.last, result.stderr.trim() || "dovy test --previews failed");
      return [];
    }
    const images = fs.existsSync(dir)
      ? fs
          .readdirSync(dir)
          .filter((f) => f.endsWith(".png"))
          .sort()
          .map((f) => ({ name: f.slice(0, -4), file: path.join(dir, f) }))
      : [];
    // The folders of earlier rounds are no longer shown.
    for (const old of fs.readdirSync(this.base)) {
      if (old !== String(this.round)) fs.rmSync(path.join(this.base, old), { recursive: true, force: true });
    }
    this.last = images;
    panel.webview.html = page(panel.webview, images, images.length === 0 ? "No previews." : "");
    return images;
  }

  dispose(): void {
    if (this.timer) clearTimeout(this.timer);
    this.panel?.dispose();
    for (const s of this.subscriptions) s.dispose();
    fs.rmSync(this.base, { recursive: true, force: true });
  }
}

/** The nearest folder at or above `dir` with a dovy.toml. */
export function projectRoot(dir: string): string | undefined {
  let at = dir;
  for (;;) {
    if (fs.existsSync(path.join(at, "dovy.toml"))) return at;
    const up = path.dirname(at);
    if (up === at) return undefined;
    at = up;
  }
}

function run(
  cmd: string,
  args: string[],
  cwd: string,
  env: Record<string, string>,
): Promise<{ code: number; stderr: string }> {
  return new Promise((resolve) => {
    execFile(cmd, args, { cwd, env: { ...process.env, ...env }, maxBuffer: 16 << 20 }, (err, _out, stderr) => {
      const code = err ? (typeof err.code === "number" ? err.code : 1) : 0;
      resolve({ code, stderr: String(stderr) + (err && typeof err.code !== "number" ? err.message : "") });
    });
  });
}

function escape(s: string): string {
  return s.replace(/&/g, "&amp;").replace(/</g, "&lt;").replace(/>/g, "&gt;").replace(/"/g, "&quot;");
}

/** The panel's page: the images side by side, a note above them. */
function page(webview: vscode.Webview, images: PreviewImage[], note: string): string {
  const figures = images
    .map(
      (i) =>
        `<figure><img src="${webview.asWebviewUri(vscode.Uri.file(i.file))}" alt="${escape(i.name)}">` +
        `<figcaption>${escape(i.name)}</figcaption></figure>`,
    )
    .join("");
  const csp = `default-src 'none'; img-src ${webview.cspSource}; style-src 'unsafe-inline';`;
  return `<!DOCTYPE html><html><head><meta charset="utf-8">
<meta http-equiv="Content-Security-Policy" content="${csp}">
<style>
body { font-family: var(--vscode-font-family); color: var(--vscode-foreground); padding: 12px; }
.note { white-space: pre-wrap; font-family: var(--vscode-editor-font-family); margin-bottom: 12px; }
.grid { display: flex; flex-wrap: wrap; gap: 16px; align-items: flex-start; }
figure { margin: 0; }
img { display: block; max-width: 100%; zoom: 0.5; border: 1px solid var(--vscode-panel-border); }
figcaption { margin-top: 4px; font-size: 12px; opacity: 0.8; }
</style></head><body>
${note ? `<div class="note">${escape(note)}</div>` : ""}<div class="grid">${figures}</div>
</body></html>`;
}
