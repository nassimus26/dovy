// Copyright (c) 2026 Nassim MOUALEK
// SPDX-License-Identifier: MIT OR Apache-2.0

// Opens the application of `app/` in a headless Chrome, driven over its
// debugging protocol, and uses it like a person and like a screen reader:
// `node page.mjs CHROME DIR [QUERY]`, where DIR may be the address of a
// server instead. Prints `KEY VALUE` lines.
// With `nopark` in the query the program runs as in an engine whose fibers
// cannot park.
import { createServer } from "node:http";
import { readFile, mkdtemp, rm } from "node:fs/promises";
import { spawn } from "node:child_process";
import { tmpdir } from "node:os";
import { join, extname } from "node:path";

const [chrome, dir, query = ""] = process.argv.slice(2);
const wait = (ms) => new Promise((go) => setTimeout(go, ms));

const types = { ".html": "text/html", ".js": "text/javascript", ".wasm": "application/wasm" };
const server = createServer(async (request, response) => {
  try {
    const { pathname } = new URL(request.url, "http://localhost");
    let body = await readFile(join(dir, pathname));
    if (query.includes("nopark") && pathname.endsWith(".html")) {
      body = String(body).replace("start()", "start({ parks: false })");
    }
    response.writeHead(200, { "content-type": types[extname(pathname)] ?? "application/octet-stream" }).end(body);
  } catch {
    response.writeHead(404).end();
  }
});
await new Promise((go) => server.listen(0, "127.0.0.1", go));

const profile = await mkdtemp(join(tmpdir(), "dovy-chrome-"));
const browser = spawn(
  chrome,
  ["--headless=new", "--remote-debugging-port=0", `--user-data-dir=${profile}`, "--no-first-run", "--no-sandbox", "about:blank"],
  { stdio: ["ignore", "ignore", "pipe"] },
);
const gone = new Promise((go) => browser.on("exit", go));

let failed = null;
try {
  const port = await new Promise((go, no) => {
    let text = "";
    browser.stderr.on("data", (d) => {
      text += d;
      const m = /ws:\/\/127\.0\.0\.1:(\d+)/.exec(text);
      if (m) go(m[1]);
    });
    gone.then(() => no(new Error("the browser ended: " + text)));
  });
  const tab = (await (await fetch(`http://127.0.0.1:${port}/json`)).json()).find((t) => t.type === "page");
  const socket = new WebSocket(tab.webSocketDebuggerUrl);
  await new Promise((go) => (socket.onopen = go));
  const asked = new Map();
  const errors = [];
  socket.onmessage = (e) => {
    const m = JSON.parse(e.data);
    if (m.id) {
      const [go, no] = asked.get(m.id);
      asked.delete(m.id);
      if (m.error) no(new Error(m.error.message));
      else go(m.result);
    } else if (m.method === "Runtime.exceptionThrown") {
      const d = m.params.exceptionDetails;
      errors.push(d.exception?.description ?? d.text);
    } else if (m.method === "Runtime.consoleAPICalled" && m.params.type === "error") {
      errors.push(m.params.args.map((a) => a.value ?? a.description).join(" "));
    }
  };
  let id = 0;
  const send = (method, params = {}) =>
    new Promise((go, no) => {
      asked.set(++id, [go, no]);
      socket.send(JSON.stringify({ id, method, params }));
    });
  const js = async (expression) => {
    const r = await send("Runtime.evaluate", { expression, awaitPromise: true, returnByValue: true });
    if (r.exceptionDetails) throw new Error(r.exceptionDetails.exception?.description ?? r.exceptionDetails.text);
    return r.result.value;
  };
  const until = async (expression) => {
    for (const end = Date.now() + 15000; ; await wait(20)) {
      const v = await js(`(() => { try { return ${expression}; } catch { return false; } })()`);
      if (v) return v;
      if (Date.now() > end) throw new Error(`never true: ${expression}\n${errors.join("\n")}`);
    }
  };
  const middle = (find) =>
    js(`(() => { const r = (${find}).getBoundingClientRect(); return [r.x + r.width / 2, r.y + r.height / 2]; })()`);
  const click = async (find) => {
    const [x, y] = await middle(find);
    await send("Input.dispatchMouseEvent", { type: "mousePressed", x, y, button: "left", clickCount: 1 });
    await send("Input.dispatchMouseEvent", { type: "mouseReleased", x, y, button: "left", clickCount: 1 });
  };
  const button = (name) =>
    `[...document.querySelectorAll("button")].find((b) => (b.getAttribute("aria-label") || b.textContent) === "${name}")`;
  const text = `document.querySelector(".dovy-dom").textContent`;

  await send("Runtime.enable");
  await send("Emulation.setDeviceMetricsOverride", { width: 800, height: 600, deviceScaleFactor: 1, mobile: false });
  await send("Page.navigate", { url: dir.startsWith("http:") ? dir + query : `http://127.0.0.1:${server.address().port}/webapp.html${query}` });
  await until(`dovyUi.frames > 0 && dovyUi.nodes.size > 0`);
  console.log("renderer", await js("dovyUi.renderer"));
  console.log("title", await js("document.title"));
  console.log("dom", await js(`[...document.querySelectorAll(".dovy-dom>*")].map((e) =>
    e.tagName.toLowerCase() + ":" + (e.getAttribute("role") ?? "") + ":" + (e.getAttribute("aria-label") ?? "")).join(",")`));
  if (query.includes("renderer=cpu")) {
    // FNV-1a over the canvas, as `uiweb.pixelHash`.
    console.log("pixels", await js(`(() => {
      const c = document.querySelector("canvas"), d = c.getContext("2d").getImageData(0, 0, c.width, c.height).data;
      let h = 2166136261;
      for (let i = 0; i < d.length; i++) h = Math.imul(h ^ d[i], 16777619);
      return h >>> 0;
    })()`));
  }
  await click(button("Click"));
  await until(`${text}.includes("Clicked 1 times")`);
  // A screen reader's activation has no pointer behind it.
  await js(`${button("Click")}.click()`);
  await until(`${text}.includes("Clicked 2 times")`);
  await click(`document.querySelector("input")`);
  await until(`document.activeElement.tagName === "INPUT"`);
  await send("Input.insertText", { text: "Zoé" });
  await until(`${text}.includes("Hello, Zoé!")`);
  // The field shows the program's text. A keyboard edits what is there: an
  // accent on the last letter, a word it corrects; then letters faster than
  // the program answers, and Backspace.
  const value = `document.activeElement.value`;
  await until(`${value} === "Zoé"`);
  const replace = (from, to, s) => js(`(() => { const i = document.activeElement;
    i.setRangeText(${JSON.stringify(s)}, ${from}, ${to}, "end");
    i.dispatchEvent(new InputEvent("input", { inputType: "insertReplacementText", bubbles: true })); })()`);
  await replace(2, 3, "ë");
  await until(`${text}.includes("Hello, Zoë!")`);
  await js(`(() => { const i = document.activeElement;
    for (const c of "abba") { i.setRangeText(c, i.selectionStart, i.selectionEnd, "end");
      i.dispatchEvent(new InputEvent("input", { data: c, inputType: "insertText", bubbles: true })); } })()`);
  await until(`${text}.includes("Hello, Zoëabba!") && ${value} === "Zoëabba"`);
  for (const type of ["keyDown", "keyUp"])
    await send("Input.dispatchKeyEvent", { type, key: "Backspace", code: "Backspace", windowsVirtualKeyCode: 8 });
  await until(`${text}.includes("Hello, Zoëabb!") && ${value} === "Zoëabb"`);
  // A composition, shown and then kept.
  await send("Input.imeSetComposition", { text: "に", selectionStart: 1, selectionEnd: 1 });
  await send("Input.insertText", { text: "日" });
  await until(`${text}.includes("Hello, Zoëabb日!") && ${value} === "Zoëabb日"`);
  console.log("used yes");
  if (!query.includes("nopark")) {
    // The handler waits in the middle of a call; the click made meanwhile
    // is handled after it.
    await click(button("Wait"));
    await click(button("Click"));
    await until(`${text}.includes("late news") && ${text}.includes("Clicked 3 times")`);
    console.log("waited yes");
  }
  console.log("errors", errors.length, errors.join(" | "));
  socket.close();
} catch (e) {
  failed = e;
}
browser.kill();
await gone;
await rm(profile, { recursive: true, force: true, maxRetries: 5 }).catch(() => {});
server.close();
if (failed) {
  console.error(String(failed.stack));
  process.exit(1);
}
process.exit(0);
