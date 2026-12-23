// Copyright (c) 2026 Nassim MOUALEK
// SPDX-License-Identifier: MIT OR Apache-2.0

// The inspector's tree as a running Dovy-UI window writes it (30.12):
// `Window.inspectJson()`, a flat list in tree order, each element with its
// depth, turned back into a tree. No VS Code here, so it is tested with
// plain Node.

/** One element as the window writes it. */
export interface InspectEntry {
  key: string;
  depth: number;
  type: string;
  component: string;
  role: string;
  label: string | null;
  text: string | null;
  bounds: [number, number, number, number];
  enabled: boolean;
  focused: boolean;
  visible: boolean;
  /** For a component's root: how many times its body ran. */
  runs?: number;
  /** Frames painted while the element was shown. */
  redraws?: number;
  /** For a component's root: its states' values, as JSON. */
  states?: string[];
}

/** An element with the elements under it. */
export interface InspectNode {
  entry: InspectEntry;
  children: InspectNode[];
}

/** The roots of the tree in `json`, or none when it does not parse. */
export function parseTree(json: string): InspectNode[] {
  let entries: InspectEntry[];
  try {
    const parsed = JSON.parse(json);
    if (!Array.isArray(parsed)) {
      return [];
    }
    entries = parsed as InspectEntry[];
  } catch {
    return [];
  }
  const roots: InspectNode[] = [];
  const open: InspectNode[] = [];
  for (const entry of entries) {
    const node: InspectNode = { entry, children: [] };
    while (open.length > 0 && open[open.length - 1].entry.depth >= entry.depth) {
      open.pop();
    }
    if (open.length === 0) {
      roots.push(node);
    } else {
      open[open.length - 1].children.push(node);
    }
    open.push(node);
  }
  return roots;
}

/** The node's name: its type, and the component it is the root of. */
export function title(e: InspectEntry): string {
  return e.component === "" ? e.type : `${e.type} <${e.component}>`;
}

/** What follows the name: its words, its box in dp and its state. */
export function details(e: InspectEntry): string {
  const parts: string[] = [];
  const words = e.label ?? e.text;
  if (words !== null && words !== "") {
    parts.push(JSON.stringify(words));
  }
  const [x, y, w, h] = e.bounds;
  parts.push(`${x},${y} ${w}x${h}`);
  if (!e.enabled) {
    parts.push("disabled");
  }
  if (e.focused) {
    parts.push("focused");
  }
  if (!e.visible) {
    parts.push("hidden");
  }
  if (e.runs) {
    parts.push(`runs ${e.runs}`);
  }
  if (e.states && e.states.length > 0) {
    parts.push(`states ${e.states.join(", ")}`);
  }
  if (e.redraws) {
    parts.push(`redraws ${e.redraws}`);
  }
  return parts.join("  ");
}
