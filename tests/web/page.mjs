// Copyright (c) 2026 Nassim MOUALEK
// SPDX-License-Identifier: MIT OR Apache-2.0

// Opens the application of `app/` in a headless Chrome, driven over its
// debugging protocol, in Firefox, driven over WebDriver BiDi (in a window
// where there is a DISPLAY, since it draws with a GPU only there), or in a
// window of WebKit, the engine of Safari (`webkit.swift`, built as
// `webkit`), and uses it like a person and like a screen reader: `node page.mjs BROWSER DIR [QUERY]`, where DIR may be the
// address of a server instead. Prints `KEY VALUE` lines.
// A browser is a function that opens it and gives `load(url)`, `js(code)`,
// `click(x, y)`, `text(s)`, `compose(s)`, `backspace()`, `errors()`, `close()`.
// With `nopark` in the query the program runs as in an engine whose fibers
// cannot park.
import { createServer } from "node:http";
import { readFile, mkdtemp, rm, writeFile } from "node:fs/promises";
import { spawn } from "node:child_process";
import { tmpdir } from "node:os";
import { basename, join, extname } from "node:path";
import { createInterface } from "node:readline";

const [program, dir, query = ""] = process.argv.slice(2);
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

// A headless Chrome: what the test does with a browser, over its debugging
// protocol.
async function openChrome() {
  const profile = await mkdtemp(join(tmpdir(), "dovy-chrome-"));
  const browser = spawn(
    program,
    ["--headless=new", "--remote-debugging-port=0", `--user-data-dir=${profile}`, "--no-first-run", "--no-sandbox", "about:blank"],
    { stdio: ["ignore", "ignore", "pipe"] },
  );
  const gone = new Promise((go) => browser.on("exit", go));
  const close = async () => {
    browser.kill();
    await gone;
    await rm(profile, { recursive: true, force: true, maxRetries: 5 }).catch(() => {});
  };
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
    await send("Runtime.enable");
    await send("Emulation.setDeviceMetricsOverride", { width: 800, height: 600, deviceScaleFactor: 1, mobile: false });
    return {
      close,
      errors: async () => errors,
      load: (url) => send("Page.navigate", { url }),
      js: async (expression) => {
        const r = await send("Runtime.evaluate", { expression, awaitPromise: true, returnByValue: true });
        if (r.exceptionDetails) throw new Error(r.exceptionDetails.exception?.description ?? r.exceptionDetails.text);
        return r.result.value;
      },
      click: async (x, y) => {
        await send("Input.dispatchMouseEvent", { type: "mousePressed", x, y, button: "left", clickCount: 1 });
        await send("Input.dispatchMouseEvent", { type: "mouseReleased", x, y, button: "left", clickCount: 1 });
      },
      text: (text) => send("Input.insertText", { text }),
      compose: (text) => send("Input.imeSetComposition", { text, selectionStart: text.length, selectionEnd: text.length }),
      backspace: async () => {
        for (const type of ["keyDown", "keyUp"])
          await send("Input.dispatchKeyEvent", { type, key: "Backspace", code: "Backspace", windowsVirtualKeyCode: 8 });
      },
    };
  } catch (e) {
    await close();
    throw e;
  }
}

// Firefox, over WebDriver BiDi. A composition has no command there: it is
// made in the browser's own process, by the interface its tests of input
// methods use.
async function openFirefox() {
  const profile = await mkdtemp(join(tmpdir(), "dovy-firefox-"));
  const prefs = {
    // WebGPU and WebGL on the drivers of a machine without a GPU.
    "dom.webgpu.enabled": true, "gfx.webgpu.ignore-blocklist": true, "webgl.force-enabled": true,
    "browser.shell.checkDefaultBrowser": false, "browser.startup.page": 0, "browser.aboutwelcome.enabled": false,
    "datareporting.policy.dataSubmissionEnabled": false, "app.update.disabledForTesting": true,
    "app.normandy.enabled": false, "services.settings.server": "data:,#remote-settings-dummy/v1",
  };
  await writeFile(join(profile, "user.js"),
    Object.entries(prefs).map(([k, v]) => `user_pref(${JSON.stringify(k)}, ${JSON.stringify(v)});\n`).join(""));
  const browser = spawn(
    program,
    [...(process.env.DISPLAY || process.platform === "darwin" ? [] : ["--headless"]), "--no-remote", "--remote-debugging-port=0",
      "--remote-allow-system-access", "--profile", profile, "--width", "900", "--height", "800", "about:blank"],
    { stdio: ["ignore", "ignore", "pipe"], env: { ...process.env, MOZ_REMOTE_ALLOW_SYSTEM_ACCESS: "1" } },
  );
  const gone = new Promise((go) => browser.on("exit", go));
  const close = async () => {
    browser.kill();
    await gone;
    await rm(profile, { recursive: true, force: true, maxRetries: 5 }).catch(() => {});
  };
  try {
    const address = await new Promise((go, no) => {
      let text = "";
      browser.stderr.on("data", (d) => {
        text += d;
        const m = /WebDriver BiDi listening on (ws:\S+)/.exec(text);
        if (m) go(m[1]);
      });
      gone.then(() => no(new Error("the browser ended: " + text)));
    });
    const socket = new WebSocket(address + "/session");
    await new Promise((go, no) => { socket.onopen = go; socket.onerror = no; });
    const asked = new Map();
    const errors = [];
    gone.then(() => asked.forEach(([, no]) => no(new Error("the browser ended"))));
    socket.onmessage = (e) => {
      const m = JSON.parse(e.data);
      if (m.type === "event") {
        if (m.method === "log.entryAdded" && m.params.level === "error") errors.push(m.params.text);
        return;
      }
      const [go, no] = asked.get(m.id);
      asked.delete(m.id);
      if (m.type === "error") no(new Error(m.message));
      else go(m.result);
    };
    let id = 0;
    const send = (method, params = {}) =>
      new Promise((go, no) => {
        asked.set(++id, [go, no]);
        socket.send(JSON.stringify({ id, method, params }));
      });
    await send("session.new", { capabilities: {} });
    const top = async (more) => (await send("browsingContext.getTree", { maxDepth: 0, ...more })).contexts[0].context;
    const page = await top();
    const chrome = await top({ "moz:scope": "chrome" });
    await send("session.subscribe", { events: ["log.entryAdded"], contexts: [page] });
    await send("browsingContext.setViewport", { context: page, viewport: { width: 800, height: 600 } });
    const value = (v) => (v.type === "array" ? v.value.map(value) : v.type === "undefined" ? undefined : v.type === "null" ? null : v.value);
    const run = async (context, expression) => {
      const r = await send("script.evaluate", { expression, target: { context }, awaitPromise: true });
      if (r.type === "exception") throw new Error(r.exceptionDetails.text);
      return value(r.result);
    };
    const act = (source) => send("input.performActions", { context: page, actions: [{ id: source.type, ...source }] });
    const press = (...keys) =>
      act({ type: "key", actions: keys.flatMap((value) => [{ type: "keyDown", value }, { type: "keyUp", value }]) });
    // The input method's side of a text: `does` with its processor `t`.
    const method = (does) => run(chrome, `(async () => {
      Services.focus.activeWindow = window;
      gBrowser.selectedBrowser.focus();
      const t = window.dovyInput ??= Cc["@mozilla.org/text-input-processor;1"].createInstance(Ci.nsITextInputProcessor);
      if (!t.hasComposition && !t.beginInputTransactionForTests(window, () => true)) throw new Error("no input transaction");
      ${does}
      return t.hasComposition;
    })()`);
    let composing = false;
    return {
      close,
      errors: async () => errors,
      load: (url) => send("browsingContext.navigate", { context: page, url, wait: "complete" }),
      js: (expression) => run(page, expression),
      click: (x, y) => act({ type: "pointer", actions: [
        { type: "pointerMove", x: Math.round(x), y: Math.round(y) }, { type: "pointerDown", button: 0 }, { type: "pointerUp", button: 0 },
      ] }),
      text: async (text) => {
        if (composing) await method(`t.commitCompositionWith(${JSON.stringify(text)});`);
        else await press(...text);
        composing = false;
      },
      compose: async (text) => {
        composing = await method(`t.setPendingCompositionString(${JSON.stringify(text)});
          t.appendClauseToPendingComposition(${text.length}, t.ATTR_RAW_CLAUSE);
          t.setCaretInPendingComposition(${text.length});
          t.flushPendingComposition();`);
        if (!composing) throw new Error("no composition");
      },
      backspace: () => press("\uE003"),
    };
  } catch (e) {
    await close();
    throw e;
  }
}

// A window of WebKit, by the lines `webkit.swift` reads.
async function openWebKit() {
  const browser = spawn(program, ["800", "600"], { stdio: ["pipe", "pipe", "inherit"] });
  const asked = new Map();
  const gone = new Promise((go) => browser.on("exit", go));
  gone.then(() => asked.forEach(([, no]) => no(new Error("the browser ended"))));
  createInterface({ input: browser.stdout }).on("line", (line) => {
    const m = JSON.parse(line);
    const [go, no] = asked.get(m.id);
    asked.delete(m.id);
    if ("error" in m) no(new Error(m.error));
    else go(m.value);
  });
  let id = 0;
  const send = (what, more = {}) =>
    new Promise((go, no) => {
      asked.set(++id, [go, no]);
      browser.stdin.write(JSON.stringify({ id, do: what, ...more }) + "\n");
    });
  const js = (code) => send("js", { code });
  return {
    close: () => (browser.stdin.end(), gone),
    errors: () => js("window.wrong"),
    load: (url) => send("load", { url }),
    js,
    click: (x, y) => send("click", { x, y }),
    text: (text) => send("text", { text }),
    compose: (text) => send("compose", { text }),
    backspace: () => send("key", { text: "\x7f", code: 51 }),
  };
}

let browser = null;
let failed = null;
try {
  browser = await (basename(program) === "webkit" ? openWebKit() : /firefox/i.test(basename(program)) ? openFirefox() : openChrome());
  const { js } = browser;
  const until = async (expression) => {
    for (const end = Date.now() + 15000; ; await wait(20)) {
      const v = await js(`(() => { try { return ${expression}; } catch { return false; } })()`);
      if (v) return v;
      if (Date.now() > end) throw new Error(`never true: ${expression}\n${(await browser.errors()).join("\n")}`);
    }
  };
  const middle = (find) =>
    js(`(() => { const r = (${find}).getBoundingClientRect(); return [r.x + r.width / 2, r.y + r.height / 2]; })()`);
  const click = async (find) => {
    const [x, y] = await middle(find);
    await browser.click(x, y);
  };
  const button = (name) =>
    `[...document.querySelectorAll("button")].find((b) => (b.getAttribute("aria-label") || b.textContent) === "${name}")`;
  const text = `document.querySelector(".dovy-dom").textContent`;

  await browser.load(dir.startsWith("http:") ? dir + query : `http://127.0.0.1:${server.address().port}/webapp.html${query}`);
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
  await browser.text("Zoé");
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
  await browser.backspace();
  await until(`${text}.includes("Hello, Zoëabb!") && ${value} === "Zoëabb"`);
  // A composition, shown and then kept.
  await browser.compose("に");
  await browser.text("日");
  await until(`${text}.includes("Hello, Zoëabb日!") && ${value} === "Zoëabb日"`);
  console.log("used yes");
  // Safari has JavaScript Promise Integration, a WebKit window may not; a
  // program on a server does not need it.
  if (!query.includes("nopark") && (dir.startsWith("http:") || (await js(`"Suspending" in WebAssembly`)))) {
    // The handler waits in the middle of a call; the click made meanwhile
    // is handled after it.
    await click(button("Wait"));
    await click(button("Click"));
    await until(`${text}.includes("late news") && ${text}.includes("Clicked 3 times")`);
    console.log("waited yes");
  }
  const errors = await browser.errors();
  console.log("errors", errors.length, errors.join(" | "));
} catch (e) {
  failed = e;
}
await browser?.close();
server.close();
if (failed) {
  console.error(String(failed.stack));
  process.exit(1);
}
process.exit(0);
