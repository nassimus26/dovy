// Copyright (c) 2026 Nassim MOUALEK
// SPDX-License-Identifier: MIT OR Apache-2.0

// The inspector's tree in VS Code (30.12). The extension names a file in
// `DOVY_UI_INSPECT` for the programs it runs and its terminals; a running
// Dovy-UI window writes its element tree there when it changes, and this
// view shows it. Choosing an element writes its key to the same name with
// `.select` added, and the window highlights it.

import * as fs from "node:fs";
import * as os from "node:os";
import * as path from "node:path";
import * as vscode from "vscode";
import { InspectNode, details, parseTree, title } from "./inspecttree";

export class DovyInspector implements vscode.TreeDataProvider<InspectNode>, vscode.Disposable {
  /** The file the programs write their tree to. */
  readonly file: string;
  private roots: InspectNode[] = [];
  private readonly changed = new vscode.EventEmitter<InspectNode | undefined>();
  readonly onDidChangeTreeData = this.changed.event;

  constructor(context: vscode.ExtensionContext) {
    this.file = path.join(os.tmpdir(), `dovy-ui-inspect-${process.pid}.json`);
    context.environmentVariableCollection.replace("DOVY_UI_INSPECT", this.file);
    fs.watchFile(this.file, { interval: 400 }, () => this.reload());
    this.reload();
  }

  /** The variables a program run from the extension gets. */
  env(): Record<string, string> {
    return { DOVY_UI_INSPECT: this.file };
  }

  /** The tree as it was last read. */
  nodes(): InspectNode[] {
    return this.roots;
  }

  reload(): void {
    let text = "";
    try {
      text = fs.readFileSync(this.file, "utf8");
    } catch {
      text = "[]";
    }
    this.roots = parseTree(text);
    this.changed.fire(undefined);
  }

  /** Highlights the element in the running window. */
  select(node: InspectNode): void {
    fs.writeFileSync(`${this.file}.select`, node.entry.key);
  }

  getTreeItem(node: InspectNode): vscode.TreeItem {
    const item = new vscode.TreeItem(
      title(node.entry),
      node.children.length === 0 ? vscode.TreeItemCollapsibleState.None : vscode.TreeItemCollapsibleState.Expanded,
    );
    item.description = details(node.entry);
    item.tooltip = `${title(node.entry)}\nrole ${node.entry.role}\n${details(node.entry)}`;
    item.id = node.entry.key;
    item.command = { command: "dovy.inspectorSelect", title: "Highlight", arguments: [node] };
    return item;
  }

  getChildren(node?: InspectNode): InspectNode[] {
    return node === undefined ? this.roots : node.children;
  }

  dispose(): void {
    fs.unwatchFile(this.file);
    this.changed.dispose();
  }
}
