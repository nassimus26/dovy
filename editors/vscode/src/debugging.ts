// Copyright (c) 2026 Nassim MOUALEK
// SPDX-License-Identifier: MIT OR Apache-2.0

// What Debug Test and the Run | Debug links read: how each test ended, from
// the words the debugged tests print, and where a file's `main` is.

export interface TestResult {
  name: string;
  passed: boolean;
  /** How long it took, the time it was stopped at included. */
  durationMs: number;
  /** Why it failed. */
  details: string;
}

const ENDED = /^test `(.*)` (passed|failed) \((\d+) ms\)$/;

/**
 * The results in the output of a program that `dovy dap` built from tests:
 * a line says how a test ended, and after a failure why. `push` takes the
 * output as it comes, in pieces that end anywhere.
 */
export class TestResults {
  private rest = "";
  private failed: TestResult | undefined;

  push(chunk: string): TestResult[] {
    const lines = (this.rest + chunk).split("\n");
    this.rest = lines.pop() ?? "";
    const ended: TestResult[] = [];
    for (const line of lines) {
      const text = line.replace(/\r+$/, "");
      const m = ENDED.exec(text);
      if (m) {
        ended.push(...this.close());
        const result = { name: m[1], passed: m[2] === "passed", durationMs: Number(m[3]), details: "" };
        if (result.passed) ended.push(result);
        else this.failed = result;
      } else if (this.failed) {
        this.failed.details += `${text}\n`;
      }
    }
    return ended;
  }

  /** What is left once the program ended. */
  end(): TestResult[] {
    const ended = this.push(this.rest === "" ? "" : "\n");
    return [...ended, ...this.close()];
  }

  private close(): TestResult[] {
    const result = this.failed;
    this.failed = undefined;
    return result ? [{ ...result, details: result.details.trimEnd() }] : [];
  }
}

/** The line, from 0, of the `main` that a source starts at. */
export function mainLine(text: string): number | undefined {
  const at = text.split(/\r?\n/).findIndex((l) => /^(pub\s+|internal\s+)?fun\s+main\s*\(/.test(l));
  return at < 0 ? undefined : at;
}
