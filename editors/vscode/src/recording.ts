// Copyright (c) 2026 Nassim MOUALEK
// SPDX-License-Identifier: MIT OR Apache-2.0

// Run with Profiling without the editor: the `dovy profile` commands the
// extension runs, and what their answers mean. What a recording says is
// worked out by `dovy profile export`; nothing here reads the file itself.

import * as fs from "node:fs";
import * as path from "node:path";

/** What is recorded, as `dovy profile` names it. */
export interface ProfileKind {
  id: "cpu" | "wall" | "memory" | "locks";
  title: string;
  detail: string;
  options: string[];
}

/** The kinds, the one a plain Run with Profiling records first. */
export const KINDS: ProfileKind[] = [
  {
    id: "cpu",
    title: "Processor time",
    detail: "Where the program computes, 999 samples a second",
    options: ["--hz", "999"],
  },
  {
    id: "wall",
    title: "Wall time",
    detail: "Where every fiber is, also while it waits",
    options: [],
  },
  { id: "memory", title: "Memory", detail: "What allocates, and what is still live at the end", options: [] },
  {
    id: "locks",
    title: "Locks and waits",
    detail: "Waits for locks, channels, tasks and calls to C",
    options: [],
  },
];

/**
 * What the adapter's answer to `initialize` says it can record; undefined
 * for another message, and for an adapter that cannot (Dovy up to 0.5.8).
 */
export function debuggerKinds(message: unknown): string[] | undefined {
  const m = message as { type?: string; command?: string; body?: { dovyProfileKinds?: unknown } } | undefined;
  if (m?.type !== "response" || m.command !== "initialize") return undefined;
  const kinds = m.body?.dovyProfileKinds;
  return Array.isArray(kinds) && kinds.length > 0 ? kinds.map(String) : undefined;
}

/**
 * `kind` as the debugger records it: each sample passes through lldb, so
 * there are fewer, and a dev build is what is measured.
 */
export function kindInDebugger(kind: ProfileKind): ProfileKind {
  return kind.id === "cpu" ? { ...kind, detail: "Where the program computes, 99 samples a second", options: [] } : kind;
}

/** Said on Windows before anything is built, and when a recording is opened, with a Dovy that cannot. */
export const NOT_ON_WINDOWS =
  "On Windows, recording a program and reading a recording need a version of Dovy after 0.5.8.";

/**
 * Whether the toolchain whose `dovy profile` printed `output` records a
 * program from its start; else why not, for the user.
 */
export function problem(output: string, platform: string = process.platform): string | undefined {
  // `dovy` found `dovy-monitor`, and its usage has what is needed.
  if (output.includes("-- PROGRAM")) return undefined;
  // No release for Windows up to 0.5.8 has `dovy-monitor`.
  if (platform === "win32") return NOT_ON_WINDOWS;
  if (output.includes("dovy-monitor") && output.includes("which is not beside")) {
    return (
      "dovy-monitor is missing: it does the recording, and the release archives of Dovy have it beside dovy. " +
      "Choose a downloaded toolchain, or set DOVY_MONITOR to its path."
    );
  }
  return "This version of Dovy cannot record a program from its start: Run with Profiling needs Dovy 0.5.8 or later.";
}

/**
 * What to run, debug or profile for `file` of the project at `root`. One of
 * the project's sources may use its packages, which only a build of the
 * whole project knows: the project is run, which starts at
 * `src/main.dovy`. Another file with a `main` of its own runs alone, as
 * does a file outside `src`.
 */
export function runTarget(file: string, root: string | undefined): string {
  if (root === undefined || !file.startsWith(path.join(root, "src") + path.sep)) return file;
  return file !== path.join(root, "src", "main.dovy") && declaresMain(file) ? file : root;
}

function declaresMain(file: string): boolean {
  try {
    return /^\s*(?:pub\s+|internal\s+)?fun\s+main\s*\(/m.test(fs.readFileSync(file, "utf8"));
  } catch {
    return false;
  }
}

/** The directory `target` runs in: the project's, or the file's. */
export function runDirectory(target: string): string {
  return target.endsWith(".dovy") ? path.dirname(target) : target;
}

/** `dovy build` of `target`, a file or a project; a file of no project is built to `script`. */
export function buildArguments(target: string, release: boolean, script?: string): string[] {
  return ["build", ...(release ? ["--release"] : []), target, ...(script === undefined ? [] : ["-o", script])];
}

/** `dovy test --no-run`: the runner of a project's tests, of those `filter` names when it is given. */
export function testBuildArguments(release: boolean, filter?: string): string[] {
  return ["test", ...(release ? ["--release"] : []), "--no-run", ...(filter === undefined ? [] : [filter])];
}

/** The programs that `dovy build` or `dovy test --no-run` says it built. */
export function built(output: string): string[] {
  return output
    .split(/\r?\n/)
    .filter((l) => l.startsWith("Built "))
    .map((l) => l.slice("Built ".length).trim());
}

/** A release build needs LLVM's tools, which a dev build does without. */
export function lacksReleaseTools(output: string): boolean {
  return /\b(clang|llvm)\b/i.test(output) && /not found|could not be run|cannot run|needs|install/i.test(output);
}

export function recordArguments(kind: ProfileKind, file: string, program: string): string[] {
  return ["profile", kind.id, "--quiet", ...kind.options, "-o", file, "--", program];
}

/** `format` of the recording in `file`, with the change since `against`. */
export function exportArguments(file: string, format: "html" | "json", against?: string): string[] {
  const change = against === undefined ? [] : ["--against", against];
  return ["profile", "export", file, "--format", format, ...change, "-o", "-"];
}

/**
 * Where a recording goes: `target/profile` of the project at `root`, which
 * version control leaves out with the rest of the build, or `elsewhere` for
 * a file of no project.
 */
export function recordingFile(
  root: string | undefined,
  elsewhere: string,
  name: string,
  kind: ProfileKind,
  at: Date,
): string {
  const dir = root === undefined ? elsewhere : path.join(root, "target", "profile");
  const safe = name.replace(/[^A-Za-z0-9._-]+/g, "-").replace(/^-+|-+$/g, "") || "program";
  const two = (n: number) => String(n).padStart(2, "0");
  const day = `${at.getFullYear()}${two(at.getMonth() + 1)}${two(at.getDate())}`;
  const time = `${two(at.getHours())}${two(at.getMinutes())}${two(at.getSeconds())}`;
  return path.join(dir, `${safe}-${kind.id}-${day}-${time}.dovyrec`);
}

/** Why `dovy profile export` failed, from what it printed. */
export function exportError(output: string, platform: string = process.platform): string {
  if (output.includes("unknown format") || output.includes("which is not beside")) {
    return problem(output, platform) ?? output;
  }
  return output.trim().replace(/^error: /, "") || "dovy profile export failed";
}

/** Why there is nothing in the recording that `json` is the export of; undefined when there is something. */
export function nothingRecorded(json: string): string | undefined {
  const r = JSON.parse(json) as { kind: string; empty: boolean; nanos: number };
  if (!r.empty) return undefined;
  if (r.kind === "locks") return "no fiber waited for a lock, a channel, a task or a call to C.";
  if (r.kind === "memory") return "it allocated less than the 512 KiB between two samples.";
  return `it ended after ${(r.nanos / 1e6).toFixed(1)} ms, before the first sample: give it more to do.`;
}

/** A line of the test runner for `dovy test`: what to show of it, undefined for nothing. */
export function testLine(line: string): string | undefined {
  if (!line.startsWith("\u0001")) return line;
  const [what, , ms] = line.slice(1).trim().split(" ");
  return what === "pass" || what === "fail" ? `test ${what}ed (${ms ?? 0} ms)` : undefined;
}

/**
 * The file and line (from 0) of a place such as `src/main.dovy:12`, which
 * is from one of `bases`; undefined for what is not on this machine. The
 * file of one of the library's sources is asked of `library`.
 */
export function findPlace(
  place: string,
  bases: string[],
  library: (name: string) => string | undefined = () => undefined,
): { file: string; line: number } | undefined {
  if (place === "") return undefined;
  const at = /^(.*):(\d+)$/.exec(place);
  const name = at ? at[1] : place;
  const line = at ? Math.max(0, Number(at[2]) - 1) : 0;
  if (name.startsWith("<")) {
    const source = library(name);
    return source === undefined ? undefined : { file: source, line };
  }
  const all = path.isAbsolute(name) ? [name] : bases.map((b) => path.join(b, name));
  const file = all.find((f) => fs.statSync(f, { throwIfNoEntry: false })?.isFile());
  return file === undefined ? undefined : { file, line };
}

/**
 * The line (from 0) where the function `name` of a recording is declared,
 * whose line `ran` of `lines` ran; `ran` when there is none. A name is as
 * the compiler writes it: `Totals.add`, `List.sort<Int>`, `test "adds"`,
 * `main.<lambda:12>`. `Declaration.kt` of the plugin for IntelliJ has the
 * same rules.
 */
export function declarationOf(lines: string[], name: string, ran: number): number {
  const lambda = /<lambda:(\d+)>$/.exec(name);
  if (lambda) return lines[Number(lambda[1]) - 1] === undefined ? ran : Number(lambda[1]) - 1;
  const or = (found: number | undefined) => (found === undefined || found < 0 ? undefined : found);
  if (/^test ".*"$/.test(name)) return or(lines.findIndex((l) => l.trimStart().startsWith(name))) ?? ran;
  const parts = withoutTypes(name).split(".");
  const last = parts[parts.length - 1];
  const near = (kind: string, what: string): number | undefined => {
    // An extension names its type first: `fun List<Int>.total()`.
    const declares = new RegExp(
      `(?:^|\\s)(?:${kind})\\s+(?:[\\w.]+(?:<.*>)?\\??\\.)?${what.replace(/[^\w]/g, "\\$&")}(?!\\w)`,
    );
    const is = (l: string) => !l.trimStart().startsWith("//") && declares.test(l);
    for (let i = Math.min(ran, lines.length - 1); i >= 0; i--) if (is(lines[i])) return i;
    // The source changed since it was recorded.
    return or(lines.findIndex(is));
  };
  return (
    // What computes a `lazy let` is named as its own `init`.
    (last === "init" && parts.length > 1 ? near("let|const", parts[parts.length - 2]) : undefined) ??
    near("fun|get|set", last) ??
    near("class|value|enum|trait", last) ??
    near("let|const", last) ??
    ran
  );
}

/** `Map.get<Int, List<Int>>` as `Map.get`. */
function withoutTypes(name: string): string {
  let out = "";
  let depth = 0;
  for (let i = 0; i < name.length; i++) {
    if (name[i] === "<") depth++;
    // Not the arrow of a function's type.
    else if (name[i] === ">" && name[i - 1] !== "-") depth--;
    else if (depth === 0) out += name[i];
  }
  return out;
}

/** `dovy lsp --source`: prints the file where a source of the library is shown. */
export function sourceArguments(name: string): string[] {
  return ["lsp", "--source", name];
}

/**
 * The directory of the nearest `dovy.toml` above `file` that describes a
 * package: that of a workspace alone, without `[package]`, is no project.
 */
export function projectOf(file: string | undefined): string | undefined {
  if (!file) return undefined;
  let dir = fs.statSync(file, { throwIfNoEntry: false })?.isDirectory() ? file : path.dirname(file);
  for (;;) {
    if (describesPackage(path.join(dir, "dovy.toml"))) return dir;
    const up = path.dirname(dir);
    if (up === dir) return undefined;
    dir = up;
  }
}

function describesPackage(manifest: string): boolean {
  try {
    return /^\s*\[\s*package\s*\]/m.test(fs.readFileSync(manifest, "utf8"));
  } catch {
    return false;
  }
}
