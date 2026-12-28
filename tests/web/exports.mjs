// Copyright (c) 2026 Nassim MOUALEK
// SPDX-License-Identifier: MIT OR Apache-2.0

// Calls the functions `exports.dovy` exports.
import { pathToFileURL } from "node:url";

const { start } = await import(pathToFileURL(process.argv[2]));
const program = await start({ imports: { page_double: (x) => 2 * x }, write: (fd, line) => console.log(line) });
const order = [];
const nap = async (ms) => {
  const r = await program.call("nap", ms);
  order.push(ms);
  return r;
};
// Two calls wait at once, and one that does not goes between them.
console.log(await Promise.all([nap(60), nap(5), program.call("add", 40n, 2n)]), order);
await program.callText("greet", "Zoé");
console.log("leaked", await program.end());
// A failure ends the program, and every call after it says so.
await program.call("add", 2n ** 62n, 2n ** 62n).catch((e) => console.log(e.name, e.status));
await program.call("add", 1n, 2n).catch((e) => console.log(e.name, e.status));
