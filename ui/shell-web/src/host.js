// Copyright (c) 2026 Nassim MOUALEK
// SPDX-License-Identifier: MIT OR Apache-2.0

// Dovy-UI's web host (chapter 30.7): one canvas showing the frames the
// toolkit draws, and over it the semantic DOM layer, one transparent
// element per element a person reads or uses (buttons, fields, headings,
// text), placed on it, with its role and label, so that screen readers,
// the browser's find, text input methods and on-screen keyboards work as
// on any page. Input goes back as the toolkit's events. The frames and
// the DOM changes come from the program: over a WebSocket when it runs on
// a server (`uiweb.serve`), from the same messages when it runs in the
// page as WebAssembly.
(function () {
  "use strict";
  const root = document.getElementById("dovy-ui");
  root.style.position = "relative";
  root.style.overflow = "hidden";
  root.style.touchAction = "none";
  let canvas = document.createElement("canvas");
  canvas.style.cssText = "position:absolute;left:0;top:0;display:block";
  canvas.setAttribute("aria-hidden", "true");
  const layer = document.createElement("div");
  layer.className = "dovy-dom";
  layer.style.cssText = "position:absolute;left:0;top:0;right:0;bottom:0";
  const style = document.createElement("style");
  style.textContent =
    ".dovy-dom>*{position:absolute;margin:0;padding:0;border:0;background:transparent;" +
    "color:transparent;caret-color:transparent;outline:none;font:inherit;box-sizing:border-box;" +
    "white-space:pre;overflow:hidden;appearance:none;-webkit-appearance:none}";
  document.head.appendChild(style);
  // A prerendered first frame and its static DOM layer, shown until the
  // live ones arrive.
  const first = root.querySelector(".dovy-prerendered");
  let staticLayer = root.querySelector(".dovy-static");
  root.append(canvas, layer);
  // The canvas's context: WebGPU when the page has it (`gpu`), else 2D,
  // made with the first frame.
  let ctx = null;
  let gpu = null;
  const nodes = new Map();
  let ws = null;
  let scale = 1;
  let ownFocus = false;
  let composing = false;
  const host = (window.dovyUi = { frames: 0, nodes, send: null, connected: false });

  function send(m) {
    if (ws && ws.readyState === 1) ws.send(JSON.stringify(m));
  }
  host.send = send;

  // A frame: 32 bytes of header (kind, width and height of the whole
  // frame, the box drawn, pixels per dp times 100), then the box's RGBA.
  function frame(buf) {
    const v = new DataView(buf);
    const W = v.getInt32(4, true), H = v.getInt32(8, true);
    const x = v.getInt32(12, true), y = v.getInt32(16, true);
    const w = v.getInt32(20, true), h = v.getInt32(24, true);
    scale = v.getInt32(28, true) / 100;
    if (canvas.width !== W || canvas.height !== H) {
      canvas.width = W;
      canvas.height = H;
      canvas.style.width = W / scale + "px";
      canvas.style.height = H / scale + "px";
    }
    if (!ctx) ctx = canvas.getContext("2d");
    if (w > 0 && h > 0) {
      ctx.putImageData(new ImageData(new Uint8ClampedArray(buf, 32, w * h * 4), w, h), x, y);
    }
    if (first) first.remove();
    host.frames++;
  }


  // The GPU renderer (30.3, 30.7): the program's frames as the shared
  // front end builds them (ui/core gpuframe.dovy), drawn by WebGPU with
  // the Vulkan shaders in WGSL (gpu.wgsl), into a texture that keeps the
  // last frame (a frame draws only what changed, a scroll moves its
  // pixels) and is copied to the canvas. `?renderer=cpu` keeps the
  // program's pixels.
  const WGSL = __DOVY_WGSL__;
  const ATLAS = 1024, PICTURES = 2048, INSTANCE_BYTES = 64;
  async function openGpu() {
    if (!navigator.gpu || new URLSearchParams(location.search).get("renderer") === "cpu") return null;
    try {
      const adapter = await navigator.gpu.requestAdapter();
      if (!adapter) return null;
      const device = await adapter.requestDevice();
      device.lost.then((i) => lostGpu(i.message));
      device.addEventListener("uncapturederror", (e) => console.warn("dovy-ui: WebGPU: " + e.error.message));
      const module = device.createShaderModule({ code: WGSL });
      const info = await module.getCompilationInfo();
      if (info.messages.some((m) => m.type === "error")) {
        console.warn("dovy-ui: the WebGPU shaders failed", info.messages.map((m) => m.message).join("; "));
        return null;
      }
      const blend = {
        color: { srcFactor: "src-alpha", dstFactor: "one-minus-src-alpha", operation: "add" },
        alpha: { srcFactor: "one", dstFactor: "one-minus-src-alpha", operation: "add" },
      };
      const attributes = [0, 1, 2, 3].map((i) => ({ shaderLocation: i, offset: i * 16, format: "float32x4" }));
      const pipeline = device.createRenderPipeline({
        layout: "auto",
        vertex: { module, entryPoint: "vs", buffers: [{ arrayStride: INSTANCE_BYTES, stepMode: "instance", attributes }] },
        fragment: { module, entryPoint: "ps", targets: [{ format: "rgba8unorm", blend }] },
        primitive: { topology: "triangle-list" },
      });
      const tex = (w, h, format, usage) => device.createTexture({ size: [w, h], format, usage });
      const T = GPUTextureUsage, B = GPUBufferUsage;
      const g = {
        device, pipeline, target: null, scratch: null, bind: null, lineBuffer: null, vertices: null,
        uniform: device.createBuffer({ size: 16, usage: B.UNIFORM | B.COPY_DST }),
        atlas: tex(ATLAS, ATLAS, "r8unorm", T.TEXTURE_BINDING | T.COPY_DST),
        pictures: tex(PICTURES, PICTURES, "rgba8unorm", T.TEXTURE_BINDING | T.COPY_DST),
        context: null, width: 0, height: 0, tex, frames: 0,
      };
      return g;
    } catch (e) {
      console.warn("dovy-ui: no WebGPU here", e);
      return null;
    }
  }

  // `?present=readback`: the kept frame is read back and put on a 2D
  // canvas, where a WebGPU canvas cannot be shown (headless browsers).
  const readback = new URLSearchParams(location.search).get("present") === "readback";
  let presenting = Promise.resolve();

  // The device went away (a lost GPU, a browser that cannot show a WebGPU
  // canvas): a fresh canvas, and the program's pixel frames from now on.
  function lostGpu(why) {
    if (!gpu) return;
    console.warn("dovy-ui: the WebGPU device was lost (" + why + "), drawing the program's pixels");
    gpu = null;
    host.renderer = "cpu";
    const fresh = document.createElement("canvas");
    fresh.style.cssText = canvas.style.cssText;
    fresh.setAttribute("aria-hidden", "true");
    canvas.replaceWith(fresh);
    canvas = fresh;
    ctx = null;
    send({ t: "gpu", on: false });
  }

  // A buffer of at least `bytes`, `had` when it is big enough.
  function grown(g, had, bytes, usage) {
    if (had && had.size >= bytes) return had;
    if (had) had.destroy();
    return g.device.createBuffer({ size: Math.max(65536, bytes * 2), usage });
  }

  // A GPU frame: an 80-byte header (kind 2, width, height, pixels per dp
  // times 100, whole, instance floats, line floats, batches, atlas sent,
  // pictures, moved, the moved box x0 y0 x1 y1, dx, dy), then the
  // instances, the lines, the batches (first, count, x0, y0, x1, y1), the
  // atlas, and the pictures (at, width, height, RGBA padded to 4 bytes).
  function gpuFrame(buf) {
    const g = gpu;
    const T = GPUTextureUsage, B = GPUBufferUsage;
    const v = new DataView(buf);
    const h32 = (i) => v.getInt32(i * 4, true);
    const W = h32(1), H = h32(2);
    scale = h32(3) / 100;
    const whole = h32(4) === 1, nInst = h32(5), nLines = h32(6), nBatches = h32(7);
    const atlasSent = h32(8) === 1, nPictures = h32(9), moved = h32(10) === 1;
    if (!ctx) {
      ctx = canvas.getContext(readback ? "2d" : "webgpu");
      if (!readback) g.context = ctx;
    }
    if (canvas.width !== W || canvas.height !== H || !g.target) {
      canvas.width = W;
      canvas.height = H;
      canvas.style.width = W / scale + "px";
      canvas.style.height = H / scale + "px";
      if (g.context) g.context.configure({ device: g.device, format: "rgba8unorm", usage: T.RENDER_ATTACHMENT | T.COPY_DST, alphaMode: "opaque" });
      if (g.target) g.target.destroy();
      g.target = g.tex(W, H, "rgba8unorm", T.RENDER_ATTACHMENT | T.COPY_SRC | T.COPY_DST);
      g.width = W;
      g.height = H;
    }
    let at = 80;
    const instances = new Float32Array(buf, at, nInst); at += nInst * 4;
    const lines = new Float32Array(buf, at, nLines); at += nLines * 4;
    const batches = new Int32Array(buf, at, nBatches * 6); at += nBatches * 24;
    const q = g.device.queue;
    if (atlasSent) {
      q.writeTexture({ texture: g.atlas }, new Uint8Array(buf, at, ATLAS * ATLAS), { bytesPerRow: ATLAS }, [ATLAS, ATLAS]);
      at += ATLAS * ATLAS;
    }
    for (let k = 0; k < nPictures; k++) {
      const pat = v.getInt32(at, true), pw = v.getInt32(at + 4, true), ph = v.getInt32(at + 8, true);
      at += 12;
      q.writeTexture({ texture: g.pictures, origin: [pat % 4096, Math.floor(pat / 4096)] },
        new Uint8Array(buf, at, pw * ph * 4), { bytesPerRow: pw * 4 }, [pw, ph]);
      at += (pw * ph * 4 + 3) & ~3;
    }
    g.vertices = grown(g, g.vertices, Math.max(nInst * 4, 64), B.VERTEX | B.COPY_DST);
    if (nInst > 0) q.writeBuffer(g.vertices, 0, instances);
    const hadLines = g.lineBuffer;
    g.lineBuffer = grown(g, g.lineBuffer, Math.max(nLines * 4, 16), B.STORAGE | B.COPY_DST);
    if (nLines > 0) q.writeBuffer(g.lineBuffer, 0, lines);
    q.writeBuffer(g.uniform, 0, new Float32Array([W, H, 0, 0]));
    if (!g.bind || hadLines !== g.lineBuffer) {
      g.bind = g.device.createBindGroup({ layout: g.pipeline.getBindGroupLayout(0), entries: [
        { binding: 0, resource: { buffer: g.uniform } },
        { binding: 1, resource: { buffer: g.lineBuffer } },
        { binding: 2, resource: g.atlas.createView() },
        { binding: 3, resource: g.pictures.createView() },
      ] });
    }
    const enc = g.device.createCommandEncoder();
    // Scrolled pixels moved, through a scratch texture.
    if (moved) {
      const x0 = h32(11), y0 = h32(12), x1 = h32(13), y1 = h32(14), dx = h32(15), dy = h32(16);
      if (!g.scratch || g.scratch.width !== W || g.scratch.height !== H) {
        if (g.scratch) g.scratch.destroy();
        g.scratch = g.tex(W, H, "rgba8unorm", T.COPY_SRC | T.COPY_DST);
      }
      const size = [x1 - x0, y1 - y0];
      enc.copyTextureToTexture({ texture: g.target, origin: [x0, y0] }, { texture: g.scratch, origin: [x0, y0] }, size);
      enc.copyTextureToTexture({ texture: g.scratch, origin: [x0, y0] }, { texture: g.target, origin: [x0 + dx, y0 + dy] }, size);
    }
    const pass = enc.beginRenderPass({ colorAttachments: [{
      view: g.target.createView(), loadOp: whole ? "clear" : "load", storeOp: "store", clearValue: { r: 1, g: 1, b: 1, a: 1 },
    }] });
    pass.setPipeline(g.pipeline);
    pass.setBindGroup(0, g.bind);
    pass.setVertexBuffer(0, g.vertices);
    for (let b = 0; b < nBatches; b++) {
      const first = batches[b * 6], count = batches[b * 6 + 1];
      const x0 = Math.max(0, batches[b * 6 + 2]), y0 = Math.max(0, batches[b * 6 + 3]);
      const x1 = Math.min(W, batches[b * 6 + 4]), y1 = Math.min(H, batches[b * 6 + 5]);
      if (count <= 0 || x1 <= x0 || y1 <= y0) continue;
      pass.setScissorRect(x0, y0, x1 - x0, y1 - y0);
      pass.draw(6, count, 0, first);
    }
    pass.end();
    if (g.context) {
      enc.copyTextureToTexture({ texture: g.target }, { texture: g.context.getCurrentTexture() }, [W, H]);
      q.submit([enc.finish()]);
      shown();
      return;
    }
    q.submit([enc.finish()]);
    // Read back in order, each frame put on the canvas once it is drawn.
    presenting = presenting.then(async () => {
      const px = await host.readGpu();
      if (px && gpu === g && canvas.width === W && canvas.height === H) {
        ctx.putImageData(new ImageData(new Uint8ClampedArray(px.buffer), W, H), 0, 0);
      }
      shown();
    }).catch((e) => lostGpu(String(e)));
  }

  function shown() {
    if (gpu) gpu.frames++;
    if (first) first.remove();
    host.frames++;
  }

  // The kept frame's pixels, RGBA rows, for tests.
  host.readGpu = async () => {
    const g = gpu;
    if (!g || !g.target) return null;
    const row = Math.ceil(g.width * 4 / 256) * 256;
    const buf = g.device.createBuffer({ size: row * g.height, usage: GPUBufferUsage.COPY_DST | GPUBufferUsage.MAP_READ });
    const enc = g.device.createCommandEncoder();
    enc.copyTextureToBuffer({ texture: g.target }, { buffer: buf, bytesPerRow: row }, [g.width, g.height]);
    g.device.queue.submit([enc.finish()]);
    await buf.mapAsync(GPUMapMode.READ);
    const src = new Uint8Array(buf.getMappedRange());
    const out = new Uint8Array(g.width * g.height * 4);
    for (let y = 0; y < g.height; y++) out.set(src.subarray(y * row, y * row + g.width * 4), y * g.width * 4);
    buf.destroy();
    return out;
  };

  function make(op) {
    const el = document.createElement(op.tag);
    if (op.type) el.type = op.type;
    el.dataset.id = op.id;
    if (op.tag === "input" || op.tag === "textarea") {
      el.autocomplete = "off";
      el.spellcheck = false;
      el.addEventListener("compositionstart", () => { composing = true; });
      el.addEventListener("compositionupdate", (e) => send({ t: "compose", s: e.data || "" }));
      el.addEventListener("compositionend", (e) => {
        composing = false;
        send({ t: "text", s: e.data || "" });
        el.value = "";
      });
      el.addEventListener("input", (e) => {
        if (composing || e.isComposing) return;
        if (e.data) send({ t: "text", s: e.data });
        el.value = "";
      });
    }
    // A click with no pointer behind it (a screen reader, Enter on the
    // element) is the element's action.
    el.addEventListener("click", (e) => {
      if (e.detail === 0) {
        e.preventDefault();
        send({ t: "activate", id: op.id });
      }
    });
    el.addEventListener("focus", () => {
      if (!ownFocus) send({ t: "focus", id: op.id });
    });
    return el;
  }

  function apply(el, op) {
    el.style.left = op.box[0] + "px";
    el.style.top = op.box[1] + "px";
    el.style.width = op.box[2] + "px";
    el.style.height = op.box[3] + "px";
    for (const [k, v] of Object.entries(op.attrs || {})) {
      if (v === null || v === false) el.removeAttribute(k);
      else el.setAttribute(k, v === true ? "" : v);
    }
    if (op.tag !== "input" && op.tag !== "textarea") {
      if (el.textContent !== (op.text || "")) el.textContent = op.text || "";
    } else {
      // The text is the program's; the element only carries what is typed.
      if (document.activeElement !== el) el.value = "";
      el.setAttribute("aria-valuetext", op.text || "");
    }
    if (op.focusable) el.tabIndex = 0;
    else el.removeAttribute("tabindex");
  }

  function dom(m) {
    if (staticLayer) { staticLayer.remove(); staticLayer = null; }
    if (m.title !== undefined) document.title = m.title;
    for (const op of m.ops || []) {
      let el = nodes.get(op.id);
      if (op.op === "del") {
        if (el) { el.remove(); nodes.delete(op.id); }
        continue;
      }
      if (!el || el.tagName.toLowerCase() !== op.tag || (op.type || "") !== (el.getAttribute("type") || "")) {
        if (el) el.remove();
        el = make(op);
        nodes.set(op.id, el);
        layer.appendChild(el);
      }
      apply(el, op);
    }
    // Tree order is reading order.
    if (m.order) {
      const active = document.activeElement;
      let i = 0;
      for (const id of m.order) {
        const el = nodes.get(id);
        if (!el) continue;
        if (layer.children[i] !== el) layer.insertBefore(el, layer.children[i] || null);
        i++;
      }
      // Moving an element takes its focus away: give it back.
      if (active && active !== document.activeElement && layer.contains(active)) {
        ownFocus = true;
        active.focus({ preventScroll: true });
        ownFocus = false;
      }
    }
    if (m.focus !== undefined) {
      const el = m.focus === null ? null : nodes.get(m.focus);
      if (el && document.activeElement !== el) {
        ownFocus = true;
        el.focus({ preventScroll: true });
        ownFocus = false;
      }
    }
  }

  function at(e) {
    const r = root.getBoundingClientRect();
    return { x: e.clientX - r.left, y: e.clientY - r.top };
  }
  root.addEventListener("pointerdown", (e) => {
    if (e.button !== 0) return;
    const p = at(e);
    send({ t: "down", x: p.x, y: p.y });
  });
  root.addEventListener("pointermove", (e) => {
    const p = at(e);
    send({ t: "move", x: p.x, y: p.y });
  });
  root.addEventListener("pointerup", (e) => {
    if (e.button !== 0) return;
    const p = at(e);
    send({ t: "up", x: p.x, y: p.y });
  });
  // A secondary click or a long press asks for the toolkit's own context
  // menu, not the browser's.
  root.addEventListener("contextmenu", (e) => {
    e.preventDefault();
    const p = at(e);
    send({ t: "context", x: p.x, y: p.y });
  });
  // Drops from other applications: text, and the names of files (a page
  // is not given their paths).
  root.addEventListener("dragover", (e) => {
    e.preventDefault();
    const p = at(e);
    send({ t: "dragover", x: p.x, y: p.y });
  });
  root.addEventListener("dragleave", () => send({ t: "dragleave" }));
  root.addEventListener("drop", (e) => {
    e.preventDefault();
    const p = at(e);
    const files = Array.from(e.dataTransfer.files || []).map((f) => f.name);
    send({ t: "drop", x: p.x, y: p.y, files: files.join("\n"), s: e.dataTransfer.getData("text/plain") || "" });
  });
  root.addEventListener("wheel", (e) => {
    e.preventDefault();
    const p = at(e);
    send({ t: "wheel", x: p.x, y: p.y, dy: e.deltaY });
  }, { passive: false });

  const named = {
    Tab: "Tab", Enter: "Enter", " ": "Space", Escape: "Escape", ArrowLeft: "Left",
    ArrowRight: "Right", ArrowUp: "Up", ArrowDown: "Down", Home: "Home", End: "End",
    PageUp: "PageUp", PageDown: "PageDown", Delete: "Delete", Backspace: "Backspace",
    F1: "F1", F2: "F2", F3: "F3", F4: "F4", F5: "F5", F6: "F6", F7: "F7", F8: "F8", F9: "F9",
    F10: "F10", F11: "F11", F12: "F12", ContextMenu: "ContextMenu",
  };
  document.addEventListener("keydown", (e) => {
    if (composing || e.isComposing) return;
    const primary = e.ctrlKey || e.metaKey;
    let key = named[e.key];
    if (!key && primary && /^[a-zA-Z]$/.test(e.key)) key = e.key.toUpperCase();
    const field = e.target && (e.target.tagName === "INPUT" || e.target.tagName === "TEXTAREA");
    if (key === "Space" && field && !primary) key = undefined;
    if (key) {
      e.preventDefault();
      send({ t: "key", key, primary, shift: e.shiftKey, alt: e.altKey });
    } else if (!field && !primary && e.key.length === 1) {
      e.preventDefault();
      send({ t: "text", s: e.key });
    }
  });

  // The safe area (notches, rounded corners) as CSS gives it, read from
  // an element padded by env(safe-area-inset-*).
  const probe = document.createElement("div");
  probe.style.cssText = "position:fixed;visibility:hidden;pointer-events:none;inset:0;" +
    "padding:env(safe-area-inset-top) env(safe-area-inset-right) env(safe-area-inset-bottom) env(safe-area-inset-left)";
  document.body.appendChild(probe);
  function insets() {
    const s = getComputedStyle(probe);
    return { st: parseFloat(s.paddingTop) || 0, sr: parseFloat(s.paddingRight) || 0,
      sb: parseFloat(s.paddingBottom) || 0, sl: parseFloat(s.paddingLeft) || 0 };
  }
  // The on-screen keyboard: what it hides of the layout viewport, under touch.
  function keyboard(touch) {
    const v = window.visualViewport;
    if (!touch || !v) return 0;
    return Math.max(0, Math.round(window.innerHeight - v.height - v.offsetTop));
  }
  function resize() {
    const touch = matchMedia("(pointer: coarse)").matches;
    send(Object.assign({
      t: "resize", w: root.clientWidth, h: root.clientHeight, dpr: window.devicePixelRatio || 1,
      touch, hover: matchMedia("(hover: hover)").matches, kb: keyboard(touch), gpu: !!gpu,
    }, insets()));
  }
  new ResizeObserver(resize).observe(root);
  if (window.visualViewport) window.visualViewport.addEventListener("resize", resize);

  function connect() {
    const url = (location.protocol === "https:" ? "wss://" : "ws://") + location.host + root.dataset.socket;
    ws = new WebSocket(url);
    ws.binaryType = "arraybuffer";
    ws.onopen = () => { host.connected = true; resize(); };
    ws.onclose = () => { host.connected = false; };
    ws.onmessage = (e) => {
      if (typeof e.data === "string") dom(JSON.parse(e.data));
      else if (new DataView(e.data).getInt32(0, true) === 2) gpuFrame(e.data);
      else frame(e.data);
    };
  }
  // The GPU, when there is one, is ready before the first frame is asked.
  openGpu().then((g) => {
    gpu = g;
    host.renderer = g ? "webgpu" : "cpu";
    if (root.dataset.socket) connect();
  });
})();
