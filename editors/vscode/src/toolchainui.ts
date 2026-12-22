// Copyright (c) 2026 Nassim MOUALEK
// SPDX-License-Identifier: MIT OR Apache-2.0

// Dovy: Select Toolchain, a status bar item with the version in use, and a
// notification when no dovy runs or its version does not fit the project's
// `[package] dovy`. The list is the one the IntelliJ plugin's Download Dovy
// dialog shows: every release (GitHub and the dovy.cc mirror), what is
// downloaded under ~/.dovy/toolchains, the dovy on the PATH and local builds.

import fs from "node:fs";
import path from "node:path";
import * as vscode from "vscode";
import {
  assetFor,
  checkouts,
  defaultHome,
  downloaded,
  fetchReleases,
  formatVersion,
  install,
  Release,
  removeToolchain,
  requirementIn,
  rows,
  Row,
  sizeLabel,
  Version,
  VersionReq,
  versionOf,
} from "./toolchain";

interface Item extends vscode.QuickPickItem {
  binary?: string;
  row?: Row;
  browse?: boolean;
}

/** What the extension knows of the toolchain in use. */
export interface ToolchainState {
  executable: string;
  version?: Version;
  requirement?: VersionReq;
}

export class DovyToolchains implements vscode.Disposable {
  private readonly status = vscode.window.createStatusBarItem("dovy.toolchain", vscode.StatusBarAlignment.Right, 100);
  private readonly disposables: vscode.Disposable[] = [];
  private releases: Release[] | undefined;
  private fetchErrors: string[] = [];
  private showPrereleases = false;
  state: ToolchainState;

  constructor(private readonly dovyPath: () => string) {
    this.state = { executable: dovyPath() };
    this.status.name = "Dovy Toolchain";
    this.status.command = "dovy.selectToolchain";
    this.disposables.push(
      this.status,
      vscode.commands.registerCommand("dovy.selectToolchain", () => this.pick()),
      vscode.workspace.onDidChangeConfiguration((e) => {
        if (e.affectsConfiguration("dovy.path")) void this.refresh();
      }),
    );
    const watcher = vscode.workspace.createFileSystemWatcher("**/dovy.toml");
    watcher.onDidChange(() => void this.refresh(), undefined, this.disposables);
    watcher.onDidCreate(() => void this.refresh(), undefined, this.disposables);
    this.disposables.push(watcher);
  }

  dispose(): void {
    this.disposables.forEach((d) => d.dispose());
  }

  /** `[package] dovy` of the first workspace folder's dovy.toml. */
  private requirement(): VersionReq | undefined {
    for (const f of vscode.workspace.workspaceFolders ?? []) {
      const manifest = path.join(f.uri.fsPath, "dovy.toml");
      if (fs.existsSync(manifest)) return requirementIn(fs.readFileSync(manifest, "utf8"));
    }
    return undefined;
  }

  private isDovyWorkspace(): boolean {
    return (vscode.workspace.workspaceFolders ?? []).some((f) => fs.existsSync(path.join(f.uri.fsPath, "dovy.toml")));
  }

  /** Asks the dovy in use for its version and updates the status bar. */
  async refresh(): Promise<ToolchainState> {
    const executable = this.dovyPath();
    const version = await versionOf(executable);
    const requirement = this.requirement();
    this.state = { executable, version, requirement };
    const fits = version !== undefined && (requirement === undefined || requirement.matches(version));
    this.status.text = version === undefined ? "$(warning) Dovy" : `${fits ? "" : "$(warning) "}Dovy ${formatVersion(version)}`;
    this.status.tooltip = version === undefined
      ? `\`${executable}\` does not run. Click to choose or download a Dovy toolchain.`
      : `${executable}${requirement ? `\ndovy.toml asks for ${requirement.text}${fits ? "" : " (this one does not fit)"}` : ""}\nClick to change the toolchain.`;
    this.status.backgroundColor = fits ? undefined : new vscode.ThemeColor("statusBarItem.warningBackground");
    if (this.isDovyWorkspace() || vscode.window.activeTextEditor?.document.languageId === "dovy") this.status.show();
    return this.state;
  }

  /** On activation: the status bar, and a notification when no dovy runs or it does not fit dovy.toml. */
  async check(): Promise<void> {
    const s = await this.refresh();
    if (!this.isDovyWorkspace()) return;
    const choose = "Select Toolchain…";
    if (s.version === undefined) {
      const answer = await vscode.window.showWarningMessage(
        `Dovy needs the dovy command, and \`${s.executable}\` does not run.`,
        "Download Dovy…",
        "Open Settings",
      );
      if (answer === "Download Dovy…") await this.pick();
      else if (answer === "Open Settings") await vscode.commands.executeCommand("workbench.action.openSettings", "dovy.path");
      return;
    }
    const req = s.requirement;
    if (req !== undefined && !req.matches(s.version)) {
      const have = downloaded().find((d) => req.matches(d.version));
      const use = have ? `Use dovy ${formatVersion(have.version)}` : undefined;
      const answer = await vscode.window.showWarningMessage(
        `This project builds with dovy ${req.text} (dovy.toml), and VS Code uses dovy ${formatVersion(s.version)} (${s.executable}).`,
        ...(use ? [use] : []),
        choose,
      );
      if (answer === use && have) await this.use(have.path);
      else if (answer === choose) await this.pick();
    }
  }

  /** Sets `dovy.path` where it is set now (the workspace's if it has one), else for the user. */
  async use(binary: string): Promise<void> {
    const config = vscode.workspace.getConfiguration("dovy");
    const target = config.inspect<string>("path")?.workspaceValue !== undefined
      ? vscode.ConfigurationTarget.Workspace
      : vscode.ConfigurationTarget.Global;
    await config.update("path", binary, target);
    await this.refresh();
  }

  /** The local entries: downloaded, on the PATH, local builds, the configured path. */
  private async localItems(req: VersionReq | undefined, current: string): Promise<Item[]> {
    const items: Item[] = [];
    const seen = new Set<string>();
    const add = async (binary: string, kind: string, version?: Version) => {
      const key = (() => {
        try {
          return fs.realpathSync(binary);
        } catch {
          return binary;
        }
      })();
      if (seen.has(key)) return;
      seen.add(key);
      const v = version ?? (await versionOf(binary));
      const fit = req && v ? (req.matches(v) ? `fits dovy.toml (${req.text})` : `dovy.toml asks for ${req.text}`) : undefined;
      items.push({
        label: `${binary === current ? "$(check) " : ""}dovy ${v ? formatVersion(v) : "?"}`,
        description: [kind, v ? undefined : "does not run", fit].filter(Boolean).join(" · "),
        detail: binary,
        binary,
        buttons: kind === "Downloaded" ? [{ iconPath: new vscode.ThemeIcon("trash"), tooltip: "Delete this toolchain" }] : undefined,
      });
    };
    for (const d of downloaded()) await add(d.path, "Downloaded", d.version);
    if ((await versionOf("dovy")) !== undefined) await add(await which("dovy"), "On the PATH");
    for (const f of vscode.workspace.workspaceFolders ?? []) {
      for (const c of checkouts(f.uri.fsPath)) await add(c, "Local checkout");
    }
    if (current !== "dovy" && fs.existsSync(current)) await add(current, "Custom");
    return items;
  }

  private remoteItems(req: VersionReq | undefined, current: string): Item[] {
    const all = rows(this.releases ?? [], downloaded(), req, assetFor(), this.showPrereleases);
    return all
      .filter((r) => r.installed === undefined && r.release.sources.length > 0)
      .map((r) => ({
        label: `${r.matches ? "$(star-full) " : ""}dovy ${formatVersion(r.release.version)}`,
        description: [
          r.release.channel === "stable" ? undefined : r.release.channel === "nightly" ? "Nightly" : "Pre-release",
          r.release.date,
          sizeLabel(r.asset?.size ?? 0),
          r.release.sources.join(" + "),
          r.asset ? undefined : "no build for this machine",
        ].filter(Boolean).join(" · "),
        detail: r.matches === undefined ? undefined : r.matches ? `Fits dovy.toml (${req?.text})` : `dovy.toml asks for ${req?.text}`,
        row: r,
        alwaysShow: true,
      }));
  }

  /** Dovy: Select Toolchain. */
  async pick(): Promise<string | undefined> {
    const req = this.requirement();
    const current = this.dovyPath();
    const qp = vscode.window.createQuickPick<Item>();
    qp.title = req ? `Dovy toolchain (dovy.toml asks for ${req.text})` : "Dovy toolchain";
    qp.placeholder = `Choose a dovy, or a release to download into ${defaultHome()}`;
    qp.matchOnDescription = true;
    qp.matchOnDetail = true;
    const prereleaseButton = (): vscode.QuickInputButton => ({
      iconPath: new vscode.ThemeIcon(this.showPrereleases ? "eye" : "eye-closed"),
      tooltip: this.showPrereleases ? "Hide pre-releases and nightly builds" : "Show pre-releases and nightly builds",
    });
    const refreshButton: vscode.QuickInputButton = { iconPath: new vscode.ThemeIcon("refresh"), tooltip: "List the releases again" };
    let local: Item[] = [];
    const render = () => {
      const remote = this.releases === undefined ? [] : this.remoteItems(req, current);
      const note: Item[] = this.fetchErrors.length > 0
        ? [{ label: "$(warning) Some sources could not be read", detail: this.fetchErrors.join("; "), alwaysShow: true }]
        : [];
      qp.items = [
        { label: "On this machine", kind: vscode.QuickPickItemKind.Separator },
        ...local,
        { label: "$(folder-opened) Browse for a dovy binary…", browse: true, alwaysShow: true },
        { label: this.releases === undefined ? "Available (loading…)" : "Available to download", kind: vscode.QuickPickItemKind.Separator },
        ...remote,
        ...note,
      ];
      qp.buttons = [prereleaseButton(), refreshButton];
      const preferred = remote.find((i) => i.row?.matches && i.row.asset);
      const active = local.find((i) => i.binary === current) ?? preferred;
      if (active) qp.activeItems = [active];
    };
    const load = async (force: boolean) => {
      if (this.releases !== undefined && !force) return;
      qp.busy = true;
      const fetched = await fetchReleases();
      this.releases = fetched.releases;
      this.fetchErrors = fetched.errors;
      qp.busy = false;
      render();
    };
    qp.busy = true;
    qp.show();
    local = await this.localItems(req, current);
    render();
    void load(false);

    return new Promise<string | undefined>((resolve) => {
      qp.onDidTriggerButton(async (b) => {
        if (b === refreshButton) {
          await load(true);
        } else {
          this.showPrereleases = !this.showPrereleases;
          render();
        }
      });
      qp.onDidTriggerItemButton(async (e) => {
        const item = e.item;
        const v = item.binary ? downloaded().find((d) => d.path === item.binary)?.version : undefined;
        if (v === undefined) return;
        const answer = await vscode.window.showWarningMessage(`Delete dovy ${formatVersion(v)} from ${defaultHome()}?`, { modal: true }, "Delete");
        if (answer !== "Delete") return;
        removeToolchain(v);
        if (current === item.binary) await vscode.workspace.getConfiguration("dovy").update("path", undefined, vscode.ConfigurationTarget.Global);
        local = await this.localItems(req, current);
        render();
      });
      qp.onDidHide(() => {
        qp.dispose();
        resolve(undefined);
      });
      qp.onDidAccept(async () => {
        const item = qp.selectedItems[0];
        if (item === undefined) return;
        if (item.browse) {
          qp.hide();
          const picked = await vscode.window.showOpenDialog({ canSelectMany: false, title: "The dovy binary", openLabel: "Use this dovy" });
          if (picked?.[0]) {
            await this.use(picked[0].fsPath);
            resolve(picked[0].fsPath);
          }
          return;
        }
        if (item.binary) {
          qp.hide();
          await this.use(item.binary);
          resolve(item.binary);
          return;
        }
        const row = item.row;
        if (row === undefined) return;
        if (row.asset === undefined) {
          void vscode.window.showWarningMessage(`dovy ${formatVersion(row.release.version)} has no build for ${process.platform} ${process.arch}.`);
          return;
        }
        qp.hide();
        const binary = await this.download(row.release);
        if (binary) await this.use(binary);
        resolve(binary);
      });
    });
  }

  /** Downloads [release] with a progress notification; the binary, or undefined when it failed or was cancelled. */
  async download(release: Release): Promise<string | undefined> {
    const version = formatVersion(release.version);
    try {
      const binary = await vscode.window.withProgress(
        { location: vscode.ProgressLocation.Notification, title: `Dovy ${version}`, cancellable: true },
        async (progress, token) => {
          const abort = new AbortController();
          token.onCancellationRequested(() => abort.abort());
          let last = 0;
          return install(release, {
            signal: abort.signal,
            progress: (message, fraction) => {
              const now = fraction === undefined ? last : Math.round(fraction * 100);
              progress.report({ message, increment: now - last });
              last = now;
            },
          });
        },
      );
      void vscode.window.showInformationMessage(`Dovy ${version} is ready: ${binary}`);
      return binary;
    } catch (e) {
      const msg = (e as Error).message ?? String(e);
      if (!/abort/i.test(msg)) {
        const again = await vscode.window.showErrorMessage(`Could not download dovy ${version}: ${msg}`, "Choose another…");
        if (again) void this.pick();
      }
      return undefined;
    }
  }
}

/** The full path of [cmd] on the PATH, or [cmd] itself. */
function which(cmd: string): Promise<string> {
  const exts = process.platform === "win32" ? (process.env.PATHEXT ?? ".EXE").split(";") : [""];
  for (const dir of (process.env.PATH ?? "").split(path.delimiter)) {
    for (const ext of exts) {
      const p = path.join(dir, cmd + ext.toLowerCase());
      if (dir && fs.existsSync(p) && fs.statSync(p).isFile()) return Promise.resolve(p);
    }
  }
  return Promise.resolve(cmd);
}
