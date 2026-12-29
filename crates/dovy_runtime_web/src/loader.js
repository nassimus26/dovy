// Copyright (c) 2026 Nassim MOUALEK
// SPDX-License-Identifier: MIT OR Apache-2.0

// Runs a Dovy program compiled to WebAssembly (chapter 23.5) in a page, or
// in Node, Deno and workers: `dovy build --target wasm32-web` writes this
// module beside the program. `start()` loads the program and runs its
// `main`; the program stays, and its exported functions can be called:
//
//   import { start } from "./app.js";
//   const program = await start();
//   await program.call("add", 1n, 2n);
//
// Options: `source`, the program (an address, bytes, a Response or a
// WebAssembly.Module) instead of the file beside this module; `imports`,
// the C functions the program declares with `@Foreign`, as an object or a
// function that gets the program; `write(fd, line)`, where output goes;
// `parks: false`, to run as an engine without JavaScript Promise
// Integration does.

const NAME = "__DOVY_NAME__";
// The modules the program names with `import js`, in the folder beside it.
const MODULES = [/* __DOVY_MODULES__ */];

/** What ends a program: a call into it is rejected with this. */
export class DovyExit extends Error {
  constructor(status) {
    super(`the Dovy program ended with status ${status}`);
    this.name = "DovyExit";
    this.status = status;
  }
}

async function compile(source) {
  if (source instanceof WebAssembly.Module) return source;
  if (source === undefined) source = new URL(`./${NAME}.wasm`, import.meta.url);
  if (typeof source === "string" || source instanceof URL) {
    if (String(source).startsWith("file:")) {
      const { readFile } = await import("node:fs/promises");
      return WebAssembly.compile(await readFile(new URL(source)));
    }
    source = await fetch(source);
  }
  if (typeof Response !== "undefined" && source instanceof Response) {
    if (!source.ok) throw new Error(`${source.url}: ${source.status} ${source.statusText}`);
    // A server that does not know the type of .wasm files is no reason to
    // fail: only compiling while it downloads needs it.
    if ((source.headers.get("content-type") || "").startsWith("application/wasm")) {
      return WebAssembly.compileStreaming(source);
    }
    source = await source.arrayBuffer();
  }
  return WebAssembly.compile(source);
}

// A worker of the package `workers`: this module again, which there loads
// the program and answers what it is sent (at the end of this file).
const WORKER = "dovy-worker";

function worker(module, print) {
  let running = null, last = 0;
  // How many workers were ended: what one of those still says is not heard.
  let gone = 0;
  const waiting = new Map();
  const ended = (why) => {
    running = null;
    gone++;
    for (const { fail } of waiting.values()) fail(new Error(why));
    waiting.clear();
  };
  async function open() {
    const threads = globalThis.Worker ? null : await import("node:worker_threads");
    const at = new URL(import.meta.url), before = gone;
    const w = threads
      ? new threads.Worker(at, { workerData: WORKER })
      : new Worker(at, { type: "module", name: WORKER });
    const hear = ({ id, value, error, fd, line, status }) => {
      if (gone !== before) return;
      if (fd) return print(fd, line);
      const asked = waiting.get(id);
      waiting.delete(id);
      if (value) asked?.done(value);
      else if (asked) asked.fail(new Error(error));
      if (threads && waiting.size === 0) w.unref();
      if (status === undefined) return;
      w.terminate();
      ended(`the worker ended with status ${status}`);
    };
    const broken = (e) => gone === before && ended(`the worker ended: ${e.message ?? "it could not be loaded"}`);
    if (threads) {
      w.on("message", hear).on("error", broken);
    } else {
      w.onmessage = (e) => hear(e.data);
      w.onerror = broken;
    }
    w.postMessage({ module });
    return w;
  }
  return {
    async run(work) {
      const id = ++last;
      const answer = new Promise((done, fail) => waiting.set(id, { done, fail }));
      const w = await (running ??= open());
      if (waiting.has(id)) w.postMessage({ id, work }, [work.buffer]);
      w.ref?.();
      return answer;
    },
    stop() {
      running?.then((w) => w.terminate());
      ended("the worker was stopped");
    },
  };
}

// The page's side of the package `browser`: the values of the page that the
// program holds, each by a number that is never used again. What throws
// gives the number of the error, below zero.
function page(program, bytes, imported, openWorker) {
  const text = new TextDecoder(), utf8 = new TextEncoder();
  const values = new Map();
  let last = 0;
  const hold = (v) => (values.set(++last, v), last);
  const v = (at) => values.get(at);
  const attempt = (f) => {
    try {
      return hold(f());
    } catch (e) {
      if (e instanceof DovyExit) throw e;
      return -hold(e) - 1;
    }
  };
  // An end of the program in a call the page made is not the page's error.
  const enter = async (name, ...args) => {
    if (program.status !== null) return undefined;
    try {
      return await program.call(name, ...args);
    } catch (e) {
      if (!(e instanceof DovyExit)) throw e;
    }
  };
  const kinds = { undefined: 0, boolean: 2, number: 3, string: 4, function: 5 };
  const settle = (id, at) => enter("dovy_js_settled", id, at);
  const operations = [
    /* DROP */ (a) => (values.delete(a), 0),
    /* GLOBAL */ () => hold(globalThis),
    /* GET */ (a, b) => attempt(() => v(a)[v(b)]),
    /* SET */ (a, b, c) => attempt(() => void (v(a)[v(b)] = v(c))),
    /* CALL */ (f, self, args) => attempt(() => Reflect.apply(v(f), v(self), v(args))),
    /* NEW */ (f, args) => attempt(() => Reflect.construct(v(f), v(args))),
    /* KIND */ (a) => (v(a) === null ? 1 : kinds[typeof v(a)] ?? 6),
    /* ARRAY */ () => hold([]),
    /* PUSH */ (a, b) => (a < 0 ? hold(v(b)) : v(a).push(v(b))),
    /* ENCODE */ (a) => {
      const x = v(a);
      if (x instanceof ArrayBuffer) return hold(new Uint8Array(x));
      if (ArrayBuffer.isView(x)) return hold(new Uint8Array(x.buffer, x.byteOffset, x.byteLength));
      return hold(utf8.encode(String(x)));
    },
    /* SIZE */ (a) => v(a).length,
    /* SETTLE */ (a, id) => {
      Promise.resolve(v(a)).then((r) => settle(id, hold(r)), (e) => settle(id, -hold(e) - 1));
      return 0;
    },
    /* CALLBACK */ (id) => hold(async (...args) => {
      const at = await enter("dovy_js_called", id, hold(args));
      const result = v(at);
      values.delete(at);
      return result;
    }),
    /* SAME */ (a, b) => +(v(a) === v(b)),
    /* MODULE */ (a) => hold(import(new URL(v(a), globalThis.document?.baseURI ?? import.meta.url))),
    /* OBJECT */ () => hold({}),
    /* FLAG */ (a, b) => (a < 0 ? hold([false, true, null, undefined][b]) : +!!v(a)),
    /* IMPORTED */ (a) => hold(imported.get(v(a))),
    /* INSTANCE */ (a, b) => +(v(a) instanceof v(b)),
    /* WORKER */ () => hold(openWorker()),
  ];
  return {
    dovy_js: (op, a, b, c) => operations[op](a, b, c),
    dovy_js_number: (a) => Number(v(a)),
    dovy_js_of: (n) => hold(n),
    dovy_js_put(at, len, isText) {
      const b = bytes().slice(at, at + len);
      return hold(isText ? text.decode(b) : b);
    },
    dovy_js_take: (a, to) => bytes().set(v(a), to),
    /** How many values the program holds (tests). */
    dovy_js_held: () => values.size,
  };
}

/** Load the program without running its `main`. */
export async function load(options = {}) {
  const module = await compile(options.source);
  const parks = options.parks !== false && "Suspending" in WebAssembly && "promising" in WebAssembly;
  const imported = new Map();
  for (const file of MODULES) imported.set(file, await import(new URL(`./${NAME}.modules/${file}`, import.meta.url)));
  const text = new TextDecoder(), utf8 = new TextEncoder();
  let x, sp, top, timer;
  let depth = 0;
  // The parked fibers: what lets each go on.
  const parked = new Map();

  let memory = new Uint8Array(0);
  // The memory's bytes; growing it makes a new buffer.
  const bytes = () => (memory.buffer === x.memory.buffer ? memory : (memory = new Uint8Array(x.memory.buffer)));

  const print = options.write || ((fd, line) => (fd === 2 ? console.error(line) : console.log(line)));
  const lines = ["", "", ""];
  const decoders = [null, new TextDecoder(), new TextDecoder()];
  function write(fd, at, len) {
    const parts = (lines[fd] + decoders[fd].decode(bytes().subarray(at, at + len), { stream: true })).split("\n");
    lines[fd] = parts.pop();
    for (const line of parts) print(fd, line);
  }

  const program = {
    /** The status it ended with (`exit`, or a failure: 70), or null. */
    status: null,
    /** What the page does with `dovy_page_send`: set by its script. */
    onmessage: null,
    /** Whether tasks can wait in this engine. */
    parks,
    get exports() { return x; },
    get memory() { return bytes(); },
    /** The text at `at`, which ends in a zero byte. */
    text(at) {
      const m = bytes();
      return text.decode(m.subarray(at, m.indexOf(0, at)));
    },
    /** Call an exported function, which may wait: a promise of its result. */
    async call(name, ...args) {
      return enter(name, args);
    },
    /** Call `name` with a text, as a C string that lasts for the call. */
    async callText(name, s) {
      const b = utf8.encode(s);
      const at = outside(() => x.dovy_web_alloc(b.length + 1));
      bytes().set(b, at);
      bytes()[at + b.length] = 0;
      const r = await enter(name, [at]);
      outside(() => x.dovy_web_free(at));
      return r;
    },
    /** End it, once the tasks of its root scope have ended: the number of blocks it leaked (tests). */
    end: () => (flush(), enter("dovy_web_end")),
  };

  function exit(status) {
    if (program.status === null) {
      flush();
      program.status = status;
      clearTimeout(timer);
      for (const fd of [1, 2]) if (lines[fd]) print(fd, lines[fd]);
      lines.fill("");
      program.onexit?.(status);
    }
    throw new DovyExit(status);
  }

  // Output that C holds back, such as a line with no end.
  function flush() {
    try {
      x?.fflush?.(0);
    } catch {
      // The program is ending, in whatever state it is.
    }
  }

  // What went wrong in a call, as the program's own end where it is one.
  function fault(e) {
    if (program.status !== null || !(e instanceof WebAssembly.RuntimeError || e instanceof RangeError)) return e;
    print(2, e instanceof RangeError ? "failure: stack overflow" : `fatal error: ${e.message}`);
    if (!(e instanceof RangeError)) console.error(e);
    try {
      exit(70);
    } catch (ended) {
      return ended;
    }
  }

  // Run `f`, which enters the program, and put back what it moved: the
  // stack pointer and the running fiber. The program may be in the middle
  // of a call to the page.
  function moved(f) {
    if (program.status !== null) throw new DovyExit(program.status);
    const before = sp.value;
    if (depth === 0) sp.value = top;
    const fiber = x.dovy_web_current();
    depth++;
    try {
      return f();
    } catch (e) {
      throw fault(e);
    } finally {
      depth--;
      if (program.status === null) {
        x.dovy_web_enter(fiber);
        sp.value = before;
      }
    }
  }
  // Runtime functions, which run in no fiber.
  const outside = (f) => moved(() => (x.dovy_web_enter(0), f()));

  // Without JavaScript Promise Integration everything runs on this stack.
  const promising = new Map();
  function function_(name) {
    if (!parks) return x[name];
    let f = promising.get(name);
    if (!f) promising.set(name, (f = WebAssembly.promising(x[name])));
    return f;
  }

  // Call an export on a fiber of its own. Where fibers can park the result
  // is a promise even when nothing waited; elsewhere it is the result.
  function enter(name, args = []) {
    if (typeof x[name] !== "function") throw new Error(`the program exports no function \`${name}\``);
    if (!parks) {
      const r = moved(() => x[name](...args));
      if (depth === 0) outside(() => x.dovy_web_leave(0));
      return r;
    }
    const fiber = outside(() => x.dovy_web_fiber());
    const leave = () => program.status === null && outside(() => x.dovy_web_leave(fiber));
    const run = moved(() => {
      sp.value = x.dovy_web_enter(fiber);
      return function_(name)(...args);
    });
    return run.then(
      (r) => (leave(), r),
      (e) => {
        throw fault(e);
      },
    );
  }

  // Run the task `fiber`, unless its `await` did.
  function task(fiber) {
    if (program.status !== null) return;
    moved(() => {
      const at = x.dovy_web_begin(fiber);
      if (at === 0) return;
      sp.value = at;
      const run = function_("dovy_web_run")(fiber);
      if (run) run.catch((e) => crash(fault(e)));
    });
  }
  // An end outside any call the page made.
  function crash(e) {
    if (!(e instanceof DovyExit)) throw e;
  }
  const event = (f) => () => {
    if (program.status !== null) return;
    try {
      f();
    } catch (e) {
      crash(e);
    }
  };

  // After the page's other events: a message, which no timer slows down.
  const later = typeof setImmediate === "function" ? setImmediate : (() => {
    const { port1, port2 } = new MessageChannel();
    const queue = [];
    port1.onmessage = () => queue.shift()();
    return (f) => { queue.push(f); port2.postMessage(0); };
  })();

  const park = (fiber) => new Promise((go) => parked.set(fiber, go));
  const wake = (fiber) => {
    if (program.status !== null) return;
    const go = parked.get(fiber);
    parked.delete(fiber);
    go?.();
  };
  const dovy = {
    write,
    exit,
    now: () => performance.now(),
    wall: () => performance.timeOrigin + performance.now(),
    random(at, len) {
      // A page gives at most 65,536 at a time.
      for (const end = at + len; at < end; at += 65536) {
        crypto.getRandomValues(bytes().subarray(at, Math.min(at + 65536, end)));
      }
    },
    can_park: () => +parks,
    park: parks ? new WebAssembly.Suspending(park) : () => {},
    wake: (fiber, soon) => (soon ? later(() => wake(fiber)) : wake(fiber)),
    start: (fiber) => queueMicrotask(event(() => task(fiber))),
    alarm(ms) {
      clearTimeout(timer);
      if (ms >= 0) timer = setTimeout(event(() => outside(() => x.dovy_web_tick())), Math.min(ms, 2 ** 31 - 1));
    },
    stack_get: () => sp.value,
    stack_set: (to) => { sp.value = to; },
  };

  // The C functions the program declares. Two are here, for a library that
  // brings its page with it (Dovy-UI): a script to run, which gets the
  // program, and bytes or a text for that script's `onmessage`.
  const env = {
    dovy_page_script: (at) => new Function("program", program.text(at))(program),
    dovy_page_send(at, len, isText) {
      const b = bytes().slice(at, at + Number(len));
      program.onmessage?.(isText ? text.decode(b) : b.buffer);
    },
    ...page(program, bytes, imported, () => worker(module, print)),
    ...(typeof options.imports === "function" ? options.imports(program) : options.imports),
  };
  // C's library, for a program with C code: what it writes, the time and
  // chance. It has no files here, and no other part of a system.
  const SUCCESS = 0, BADF = 8, NOSYS = 52, SPIPE = 70;
  const view = () => new DataView(bytes().buffer);
  const wasi = {
    fd_write(fd, vectors, count, written) {
      if (fd !== 1 && fd !== 2) return BADF;
      let n = 0;
      for (let i = 0; i < count; i++) {
        const at = view().getUint32(vectors + 8 * i, true), len = view().getUint32(vectors + 8 * i + 4, true);
        write(fd, at, len);
        n += len;
      }
      view().setUint32(written, n, true);
      return SUCCESS;
    },
    // A terminal, whose lines C writes as they end.
    fd_fdstat_get(fd, at) {
      if (fd > 2) return BADF;
      bytes().fill(0, at, at + 24);
      bytes()[at] = 2;
      return SUCCESS;
    },
    fd_read(fd, vectors, count, read) {
      if (fd !== 0) return BADF;
      view().setUint32(read, 0, true);
      return SUCCESS;
    },
    fd_seek: () => SPIPE,
    fd_close: () => SUCCESS,
    fd_prestat_get: () => BADF,
    clock_time_get(clock, precision, at) {
      const ms = clock === 0 ? performance.timeOrigin + performance.now() : performance.now();
      view().setBigUint64(at, BigInt(Math.round(ms * 1e6)), true);
      return SUCCESS;
    },
    clock_res_get: (clock, at) => (view().setBigUint64(at, 1000n, true), SUCCESS),
    random_get: (at, len) => (dovy.random(at, len), SUCCESS),
    environ_sizes_get: (count, size) => (view().setUint32(count, 0, true), view().setUint32(size, 0, true), SUCCESS),
    environ_get: () => SUCCESS,
    args_sizes_get: (count, size) => (view().setUint32(count, 0, true), view().setUint32(size, 0, true), SUCCESS),
    args_get: () => SUCCESS,
    proc_exit: (status) => exit(status),
  };
  const wasi_snapshot_preview1 = {};

  for (const { module: from, name, kind } of WebAssembly.Module.imports(module)) {
    if (from === "env" && kind === "function" && !(name in env)) {
      env[name] = () => {
        print(2, `failure: the program calls \`${name}\`, which this page does not have (give it in \`imports\`)`);
        exit(70);
      };
    }
    if (from === "wasi_snapshot_preview1") wasi_snapshot_preview1[name] = wasi[name] ?? (() => NOSYS);
  }

  x = (await WebAssembly.instantiate(module, { dovy, env, wasi_snapshot_preview1 })).exports;
  sp = x.__stack_pointer;
  top = sp.value;
  outside(() => x.dovy_web_init());
  if (x.__wasm_call_ctors) outside(() => x.__wasm_call_ctors());
  return program;
}

/** Load the program and run its `main`. Its status is `program.status`
 * once it ended by `exit` or a failure, which reject this. */
export async function start(options = {}) {
  const program = await load(options);
  program.result = await program.call("main", 0, 0);
  return program;
}

// In a worker that `worker` opened: the program without its `main`.
function serve(port, hear) {
  let program;
  const answer = async ({ id, work, module }) => {
    if (module) {
      const write = (fd, line) => port.postMessage({ fd, line });
      program = load({ source: module, write }).then(async (p) => (await p.call("dovy_worker"), p));
      return program.catch((e) => port.postMessage({ error: e.message, status: 70 }));
    }
    const p = await program;
    const value = await globalThis.dovyWorker(work);
    if (p.status !== null) port.postMessage({ id, error: "the worker's program ended", status: p.status });
    else port.postMessage({ id, value }, [value.buffer]);
  };
  hear(answer);
}
const threads = globalThis.process?.getBuiltinModule?.("node:worker_threads");
if (threads?.workerData === WORKER) {
  serve(threads.parentPort, (answer) => threads.parentPort.on("message", answer));
} else if (globalThis.name === WORKER && !globalThis.document) {
  serve(globalThis, (answer) => { globalThis.onmessage = (e) => answer(e.data); });
}
