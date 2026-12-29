// Copyright (c) 2026 Nassim MOUALEK
// SPDX-License-Identifier: MIT OR Apache-2.0

// Runs a program built for `wasm32-web` in Node: `node run.mjs app.js`.
// Its output goes to the output and the errors, its status is this
// process's, and `leaked N` ends the errors: the blocks nothing freed.
// `NOPARK=1` runs it as an engine whose fibers cannot park does.
import { pathToFileURL } from "node:url";

const { load } = await import(pathToFileURL(process.argv[2]));
let out = "";
const program = await load({
  parks: !process.env.NOPARK,
  write: (fd, line) => (fd === 2 ? process.stderr.write(line + "\n") : (out += line + "\n")),
});
let status;
try {
  status = await program.call("main", 0, 0);
  // What woke up as `main` ended.
  await new Promise((go) => setTimeout(go, 3));
  if (program.status === null) process.stderr.write(`leaked ${await program.end()}\n`);
} catch (e) {
  if (e.name !== "DovyExit") throw e;
  status = e.status;
}
process.stdout.write(out, () => process.exit(status));
