// Copyright (c) 2026 Nassim MOUALEK
// SPDX-License-Identifier: MIT OR Apache-2.0

// Reads the service messages `dovy test --format teamcity` prints (chapter
// 19), one line at a time, for the Test Explorer. No VS Code here, so the
// parser is tested with plain node.

/** One `##teamcity[name key='value' ...]` line. */
export interface ServiceMessage {
  name: string;
  attrs: Record<string, string>;
}

/** What a test run reports, in the order it happens. */
export type TestEvent =
  | { kind: "started"; id: string; name: string; file?: string; line?: number }
  | { kind: "failed"; id: string; message: string; details: string }
  | { kind: "ignored"; id: string; message: string }
  | { kind: "finished"; id: string; durationMs?: number }
  | { kind: "output"; text: string };

/** A value from a service message, with its `|` escapes undone. */
export function unescape(value: string): string {
  let out = "";
  for (let i = 0; i < value.length; i++) {
    const c = value[i];
    if (c !== "|" || i + 1 === value.length) {
      out += c;
      continue;
    }
    const next = value[++i];
    switch (next) {
      case "n":
        out += "\n";
        break;
      case "r":
        out += "\r";
        break;
      case "0":
        if (value.slice(i, i + 5) === "0x85") {
          out += "\u0085";
          i += 4;
          break;
        }
        out += next;
        break;
      case "u": {
        const hex = value.slice(i + 1, i + 5);
        if (/^[0-9a-fA-F]{4}$/.test(hex)) {
          out += String.fromCharCode(parseInt(hex, 16));
          i += 4;
          break;
        }
        out += next;
        break;
      }
      default:
        // `||`, `|'`, `|[`, `|]`
        out += next;
    }
  }
  return out;
}

/** The service message on `line`, or `undefined` for ordinary output. */
export function parseLine(line: string): ServiceMessage | undefined {
  const m = /^##teamcity\[([A-Za-z]+)(.*)\]\s*$/.exec(line.trimEnd());
  if (!m) return undefined;
  const attrs: Record<string, string> = {};
  const re = /\s*([A-Za-z]+)='((?:[^'|]|\|.)*)'/g;
  let a: RegExpExecArray | null;
  while ((a = re.exec(m[2])) !== null) {
    attrs[a[1]] = unescape(a[2]);
  }
  return { name: m[1], attrs };
}

/** `dovy://FILE:LINE` (or `dovy://FILE`) as a file and a 1-based line. */
export function location(hint: string | undefined): { file?: string; line?: number } {
  if (!hint || !hint.startsWith("dovy://")) return {};
  const rest = hint.slice("dovy://".length);
  const m = /^(.*):(\d+)$/.exec(rest);
  // A Windows drive letter (`C:\...`) has no digits after its colon.
  if (m) return { file: m[1], line: Number(m[2]) };
  return { file: rest };
}

/** Turns the lines of a run into test events. */
export class TeamCityReader {
  private pending = "";

  /** Feed a chunk of standard output; returns the events it completes. */
  push(chunk: string): TestEvent[] {
    this.pending += chunk;
    const events: TestEvent[] = [];
    let nl: number;
    while ((nl = this.pending.indexOf("\n")) >= 0) {
      const line = this.pending.slice(0, nl + 1);
      this.pending = this.pending.slice(nl + 1);
      this.line(line, events);
    }
    return events;
  }

  /** The events of a last line without a newline. */
  end(): TestEvent[] {
    const events: TestEvent[] = [];
    if (this.pending.length > 0) this.line(this.pending, events);
    this.pending = "";
    return events;
  }

  private line(line: string, events: TestEvent[]): void {
    const msg = parseLine(line);
    if (!msg) {
      events.push({ kind: "output", text: line });
      return;
    }
    const id = msg.attrs.nodeId ?? msg.attrs.name ?? "";
    switch (msg.name) {
      case "testStarted":
        events.push({ kind: "started", id, name: msg.attrs.name ?? id, ...location(msg.attrs.locationHint) });
        break;
      case "testFailed":
        events.push({ kind: "failed", id, message: msg.attrs.message ?? "", details: msg.attrs.details ?? "" });
        break;
      case "testIgnored":
        events.push({ kind: "ignored", id, message: msg.attrs.message ?? "" });
        break;
      case "testFinished": {
        const d = msg.attrs.duration;
        events.push({ kind: "finished", id, durationMs: d === undefined ? undefined : Number(d) });
        break;
      }
      default:
        // Suites and the run's start and end carry nothing the explorer needs.
        break;
    }
  }
}

/** The `test "name"` blocks of a Dovy source, with 0-based lines. */
export function findTests(text: string): { name: string; line: number }[] {
  const out: { name: string; line: number }[] = [];
  const lines = text.split(/\r?\n/);
  const re = /^\s*test\s+"((?:[^"\\]|\\.)*)"\s*\{/;
  for (let i = 0; i < lines.length; i++) {
    const m = re.exec(lines[i]);
    if (m) out.push({ name: m[1].replace(/\\(.)/g, "$1"), line: i });
  }
  return out;
}
