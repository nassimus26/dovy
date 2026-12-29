// Copyright (c) 2026 Nassim MOUALEK
// SPDX-License-Identifier: MIT OR Apache-2.0

// Writes `std/dom/dom.dovy`, the typed package of a page's own API, from
// TypeScript's declarations of it (chapter 23.5):
//
//     npm pack typescript@5.9.3 && tar xzf typescript-5.9.3.tgz
//     node compiler/tools/dom.mjs package/lib/lib.dom.d.ts > std/dom/dom.dovy

import { execFileSync } from "node:child_process";
import path from "node:path";
import { fileURLToPath } from "node:url";

const here = path.dirname(fileURLToPath(import.meta.url));
const request = {
  do: "page",
  file: path.resolve(process.argv[2]),
  // The values and functions of the page; `browser` has `fetch`, and
  // `sleep` stands for its timers.
  values: "window document localStorage sessionStorage location history navigator screen performance customElements visualViewport alert confirm prompt requestAnimationFrame cancelAnimationFrame getComputedStyle getSelection matchMedia scrollTo scrollBy createImageBitmap".split(" "),
  // Of a style, its methods: each property is reached by its name.
  members: { CSSStyleDeclaration: ["cssText", "length", "getPropertyPriority", "getPropertyValue", "item", "removeProperty", "setProperty"] },
};
const jsbind = path.join(here, "../src/driver/jsbind.mjs");
const answer = JSON.parse(execFileSync("node", [jsbind], { input: JSON.stringify(request), encoding: "utf8", maxBuffer: 1 << 26 }));
process.stdout.write(`// Copyright (c) 2026 Nassim MOUALEK
// SPDX-License-Identifier: MIT OR Apache-2.0

// Written by \`compiler/tools/dom.mjs\` from the \`lib.dom.d.ts\` of
// TypeScript 5.9 (Apache-2.0): do not edit.

/// The page a program runs in, typed: its document and elements, events,
/// canvas, storage and the rest of the browser's API (chapter 23.5). What
/// is not here is reached through \`js()\` and the package \`browser\`.

import browser
import browser.{jsFunction, jsUndefined, Js, JsError, ToJs}
import jsbridge

lazy let module_: Js = browser.window()
${answer.text}`);
