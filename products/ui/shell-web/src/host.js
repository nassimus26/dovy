// Copyright (c) 2026 Nassim MOUALEK
// SPDX-License-Identifier: MIT OR Apache-2.0

// Dovy-UI's web host (chapter 30.7): one canvas showing the frames the
// toolkit draws, and over it the semantic DOM layer, one transparent
// element per element a person reads or uses (buttons, fields, headings,
// text), placed on it, with its role and label, so that screen readers,
// the browser's find, text input methods and on-screen keyboards work as
// on any page. Input goes back as the toolkit's events. The frames and
// the DOM changes come from the program: over a WebSocket when it runs on
// a server (`uiweb.serve`), or by calls when it runs in the page as
// WebAssembly (`uiweb.run`), which runs this script with itself as
// `program`.
(function (program) {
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
    ".dovy-group{position:absolute;overflow:clip}.dovy-group>div{position:absolute;left:0;top:0}" +
    ".dovy-dom [data-id]{position:absolute;margin:0;padding:0;border:0;background:transparent;" +
    "color:transparent;caret-color:transparent;outline:none;font:inherit;box-sizing:border-box;" +
    "white-space:pre;overflow:hidden;appearance:none;-webkit-appearance:none}" +
    ".dovy-dom input::selection,.dovy-dom textarea::selection{background:transparent;color:transparent}";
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
  // The scrolling containers: an element that clips, and in it the one
  // that holds their elements and is moved, whole, by a scroll.
  const groups = new Map();
  let ws = null;
  let scale = 1;
  let ownFocus = false;
  let composing = false;
  // A text field holds the program's text and caret, since what types into
  // it edits what it finds there: the accents, corrections and suggestions
  // of an on-screen keyboard. `told` is what both sides know of a field.
  // What changes a field is numbered (`edits`), so that an answer from
  // before the last one leaves the field alone.
  const told = new WeakMap();
  let edits = 0;
  // The Backspace or Delete whose effect the field is about to show.
  let erasing = "";
  const host = (window.dovyUi = { frames: 0, nodes, send: null, connected: false });

  function send(m) {
    if (ws && ws.readyState === 1) ws.send(JSON.stringify(m));
  }
  function edit(m) {
    send(Object.assign(m, { n: ++edits }));
  }

  // The field `el` shows what the program holds.
  function show(el, text, from, to) {
    told.set(el, { text, from, to });
    if (el.value !== text) el.value = text;
    if (document.activeElement === el && (el.selectionStart !== from || el.selectionEnd !== to)) {
      el.setSelectionRange(from, to);
    }
  }

  // What was done to the field since both sides knew it, as one edit:
  // `from` to `to` of the old text became `s`. The caret says which of
  // several equal letters was typed.
  function changed(el) {
    const old = told.get(el).text, now = el.value;
    if (old === now) return null;
    const low = (s, i) => (s.charCodeAt(i) & 0xfc00) === 0xdc00;
    const caret = el.selectionEnd ?? now.length;
    let end = 0;
    while (end < Math.min(now.length - caret, old.length) && old[old.length - 1 - end] === now[now.length - 1 - end]) end++;
    while (end > 0 && (low(old, old.length - end) || low(now, now.length - end))) end--;
    const most = Math.min(old.length, now.length) - end;
    let from = 0;
    while (from < most && old[from] === now[from]) from++;
    while (from > 0 && (low(old, from) || low(now, from))) from--;
    return { from, to: old.length - end, s: now.slice(from, now.length - end) };
  }

  function sync(el, key) {
    const was = told.get(el), c = changed(el);
    if (!c) return;
    // At the caret, where the program's own caret may be ahead of what the
    // field shows: said without a place.
    // (A key held down may take whole words: those are edits.)
    if (key && c.s === "" && (c.to - c.from <= 2 || was.from !== was.to)) edit({ t: "key", key });
    else if (c.from === was.from && c.to === was.to) edit({ t: "text", s: c.s });
    else edit({ t: "edit", from: c.from, to: c.to, s: c.s });
    const at = c.from + c.s.length;
    told.set(el, { text: el.value, from: at, to: at });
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
    // Pixel frames on a page whose GPU holds the canvas (the program
    // draws its own pixels): the GPU's frames are over.
    if (gpu) lostGpu("the program sends its pixels");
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
  // front end builds them (products/ui/core gpuframe.dovy), drawn into a texture
  // that keeps the last frame (a frame draws only what changed, a scroll
  // moves its pixels) and is copied to the canvas: by WebGPU with the
  // Vulkan shaders in WGSL (gpu.wgsl), else by WebGL 2 with them in GLSL
  // ES (gl.vert, gl.frag). `?renderer=cpu` keeps the program's pixels,
  // `?renderer=webgl` skips WebGPU.
  const WGSL = __DOVY_WGSL__;
  const GL_VERT = __DOVY_GL_VERT__;
  const GL_FRAG = __DOVY_GL_FRAG__;
  const ATLAS = 1024, PICTURES = 2048, INSTANCE_BYTES = 64;
  const asked = new URLSearchParams(location.search).get("renderer");

  async function openGpu() {
    if (asked === "cpu") return null;
    if (asked !== "webgl") {
      const g = await openWebGpu();
      if (g) return g;
    }
    return openWebGl();
  }

  async function openWebGpu() {
    if (!navigator.gpu) return null;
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
      // The canvas takes the format its browser shows: another one costs a
      // conversion, or in Firefox may end the browser. Where it is not the
      // kept frame's, a pass writes the frame there instead of a copy.
      const shows = navigator.gpu.getPreferredCanvasFormat();
      let present = null;
      if (shows !== "rgba8unorm" && !readback) {
        const code = "@group(0) @binding(0) var t: texture_2d<f32>;" +
          "@vertex fn vs(@builtin(vertex_index) i: u32) -> @builtin(position) vec4f {" +
          " return vec4f(f32(i & 1u) * 4.0 - 1.0, f32(i >> 1u) * 4.0 - 1.0, 0.0, 1.0); }" +
          "@fragment fn ps(@builtin(position) p: vec4f) -> @location(0) vec4f { return textureLoad(t, vec2u(p.xy), 0); }";
        const copy = device.createShaderModule({ code });
        present = device.createRenderPipeline({
          layout: "auto",
          vertex: { module: copy, entryPoint: "vs" },
          fragment: { module: copy, entryPoint: "ps", targets: [{ format: shows }] },
          primitive: { topology: "triangle-list" },
        });
      }
      const tex = (w, h, format, usage) => device.createTexture({ size: [w, h], format, usage });
      const T = GPUTextureUsage, B = GPUBufferUsage;
      const g = {
        kind: "webgpu", device, pipeline, target: null, scratch: null, bind: null, lineBuffer: null, vertices: null,
        uniform: device.createBuffer({ size: 16, usage: B.UNIFORM | B.COPY_DST }),
        atlas: tex(ATLAS, ATLAS, "r8unorm", T.TEXTURE_BINDING | T.COPY_DST),
        pictures: tex(PICTURES, PICTURES, "rgba8unorm", T.TEXTURE_BINDING | T.COPY_DST),
        context: null, width: 0, height: 0, frames: 0,
      };
      // A buffer of at least `bytes`, `had` when it is big enough.
      const grown = (had, bytes, usage) => {
        if (had && had.size >= bytes) return had;
        if (had) had.destroy();
        return device.createBuffer({ size: Math.max(65536, bytes * 2), usage });
      };
      g.draw = (f) => {
        const W = f.W, H = f.H, q = device.queue;
        if (!ctx) {
          ctx = canvas.getContext(readback ? "2d" : "webgpu");
          if (!readback) g.context = ctx;
        }
        if (g.width !== W || g.height !== H || !g.target) {
          if (g.context) g.context.configure({ device, format: shows, usage: T.RENDER_ATTACHMENT | T.COPY_DST, alphaMode: "opaque" });
          if (g.target) g.target.destroy();
          g.target = tex(W, H, "rgba8unorm", T.RENDER_ATTACHMENT | T.COPY_SRC | T.COPY_DST | T.TEXTURE_BINDING);
          g.kept = present && device.createBindGroup({
            layout: present.getBindGroupLayout(0), entries: [{ binding: 0, resource: g.target.createView() }],
          });
          g.width = W;
          g.height = H;
        }
        if (f.atlas) q.writeTexture({ texture: g.atlas, origin: [0, f.atlas.y] }, f.atlas.data, { bytesPerRow: ATLAS }, [ATLAS, f.atlas.rows]);
        for (const p of f.pictures) {
          q.writeTexture({ texture: g.pictures, origin: [p.at % 4096, Math.floor(p.at / 4096)] }, p.data, { bytesPerRow: p.w * 4 }, [p.w, p.h]);
        }
        g.vertices = grown(g.vertices, Math.max(f.instances.byteLength, 64), B.VERTEX | B.COPY_DST);
        if (f.instances.length > 0) q.writeBuffer(g.vertices, 0, f.instances);
        const hadLines = g.lineBuffer;
        g.lineBuffer = grown(g.lineBuffer, Math.max(f.lines.byteLength, 16), B.STORAGE | B.COPY_DST);
        if (f.lines.length > 0) q.writeBuffer(g.lineBuffer, 0, f.lines);
        q.writeBuffer(g.uniform, 0, new Float32Array([W, H, 0, 0]));
        if (!g.bind || hadLines !== g.lineBuffer) {
          g.bind = device.createBindGroup({ layout: pipeline.getBindGroupLayout(0), entries: [
            { binding: 0, resource: { buffer: g.uniform } },
            { binding: 1, resource: { buffer: g.lineBuffer } },
            { binding: 2, resource: g.atlas.createView() },
            { binding: 3, resource: g.pictures.createView() },
          ] });
        }
        const enc = device.createCommandEncoder();
        // Scrolled pixels moved, through a scratch texture.
        const m = f.move;
        if (m) {
          if (!g.scratch || g.scratch.width !== W || g.scratch.height !== H) {
            if (g.scratch) g.scratch.destroy();
            g.scratch = tex(W, H, "rgba8unorm", T.COPY_SRC | T.COPY_DST);
          }
          const size = [m.x1 - m.x0, m.y1 - m.y0];
          enc.copyTextureToTexture({ texture: g.target, origin: [m.x0, m.y0] }, { texture: g.scratch, origin: [m.x0, m.y0] }, size);
          enc.copyTextureToTexture({ texture: g.scratch, origin: [m.x0, m.y0] }, { texture: g.target, origin: [m.x0 + m.dx, m.y0 + m.dy] }, size);
        }
        const pass = enc.beginRenderPass({ colorAttachments: [{
          view: g.target.createView(), loadOp: f.whole ? "clear" : "load", storeOp: "store", clearValue: { r: 1, g: 1, b: 1, a: 1 },
        }] });
        pass.setPipeline(pipeline);
        pass.setBindGroup(0, g.bind);
        pass.setVertexBuffer(0, g.vertices);
        for (const b of f.batches) {
          pass.setScissorRect(b.x0, b.y0, b.x1 - b.x0, b.y1 - b.y0);
          pass.draw(6, b.count, 0, b.first);
        }
        pass.end();
        if (g.context) {
          const to = g.context.getCurrentTexture();
          if (present) {
            const pass = enc.beginRenderPass({ colorAttachments: [{ view: to.createView(), loadOp: "clear", storeOp: "store" }] });
            pass.setPipeline(present);
            pass.setBindGroup(0, g.kept);
            pass.draw(3);
            pass.end();
          } else enc.copyTextureToTexture({ texture: g.target }, { texture: to }, [W, H]);
          q.submit([enc.finish()]);
          shown();
          return;
        }
        q.submit([enc.finish()]);
        // Read back in order, each frame put on the canvas once it is drawn.
        presenting = presenting.then(async () => {
          const px = await g.read();
          if (px && gpu === g && g.width === W && g.height === H) {
            canvas.width = W;
            canvas.height = H;
            ctx.putImageData(new ImageData(new Uint8ClampedArray(px.buffer), W, H), 0, 0);
          }
          shown();
        }).catch((e) => lostGpu(String(e)));
      };
      // The kept frame's pixels, RGBA rows.
      g.read = async () => {
        if (!g.target) return null;
        const row = Math.ceil(g.width * 4 / 256) * 256;
        const buf = device.createBuffer({ size: row * g.height, usage: B.COPY_DST | B.MAP_READ });
        const enc = device.createCommandEncoder();
        enc.copyTextureToBuffer({ texture: g.target }, { buffer: buf, bytesPerRow: row }, [g.width, g.height]);
        device.queue.submit([enc.finish()]);
        await buf.mapAsync(GPUMapMode.READ);
        const src = new Uint8Array(buf.getMappedRange());
        const out = new Uint8Array(g.width * g.height * 4);
        for (let y = 0; y < g.height; y++) out.set(src.subarray(y * row, y * row + g.width * 4), y * g.width * 4);
        buf.destroy();
        return out;
      };
      return g;
    } catch (e) {
      console.warn("dovy-ui: no WebGPU here", e);
      return null;
    }
  }

  // WebGL 2: the same shaders in GLSL ES, the lines in a float texture
  // 4096 wide. The clip space is Vulkan's, so row 0 of the target is the
  // top row and scissors and moves take the frame's own coordinates; the
  // canvas gets the target flipped.
  function openWebGl() {
    const gl = canvas.getContext("webgl2", { alpha: false, antialias: false, depth: false, stencil: false, premultipliedAlpha: false });
    if (!gl) return null;
    const shader = (type, text) => {
      const sh = gl.createShader(type);
      gl.shaderSource(sh, text);
      gl.compileShader(sh);
      if (!gl.getShaderParameter(sh, gl.COMPILE_STATUS)) throw new Error(gl.getShaderInfoLog(sh));
      return sh;
    };
    try {
      const prog = gl.createProgram();
      gl.attachShader(prog, shader(gl.VERTEX_SHADER, GL_VERT));
      gl.attachShader(prog, shader(gl.FRAGMENT_SHADER, GL_FRAG));
      gl.linkProgram(prog);
      if (!gl.getProgramParameter(prog, gl.LINK_STATUS)) throw new Error(gl.getProgramInfoLog(prog));
      gl.useProgram(prog);
      const texture = (unit, internal, format, type, w, h) => {
        const t = gl.createTexture();
        gl.activeTexture(gl.TEXTURE0 + unit);
        gl.bindTexture(gl.TEXTURE_2D, t);
        gl.texParameteri(gl.TEXTURE_2D, gl.TEXTURE_MIN_FILTER, gl.NEAREST);
        gl.texParameteri(gl.TEXTURE_2D, gl.TEXTURE_MAG_FILTER, gl.NEAREST);
        gl.texParameteri(gl.TEXTURE_2D, gl.TEXTURE_WRAP_S, gl.CLAMP_TO_EDGE);
        gl.texParameteri(gl.TEXTURE_2D, gl.TEXTURE_WRAP_T, gl.CLAMP_TO_EDGE);
        if (w > 0) gl.texStorage2D(gl.TEXTURE_2D, 1, internal, w, h);
        return t;
      };
      const g = {
        kind: "webgl", gl, width: 0, height: 0, frames: 0, lineRows: 0,
        lines: texture(0, gl.RGBA32F, gl.RGBA, gl.FLOAT, 0, 0),
        atlas: texture(1, gl.R8, gl.RED, gl.UNSIGNED_BYTE, ATLAS, ATLAS),
        pictures: texture(2, gl.RGBA8, gl.RGBA, gl.UNSIGNED_BYTE, PICTURES, PICTURES),
        target: null, fbo: gl.createFramebuffer(), scratch: null, scratchFbo: gl.createFramebuffer(),
        vertices: gl.createBuffer(), vao: gl.createVertexArray(),
      };
      gl.uniform1i(gl.getUniformLocation(prog, "linesTex"), 0);
      gl.uniform1i(gl.getUniformLocation(prog, "atlas"), 1);
      gl.uniform1i(gl.getUniformLocation(prog, "pictures"), 2);
      const sizeAt = gl.getUniformLocation(prog, "size");
      gl.bindVertexArray(g.vao);
      gl.bindBuffer(gl.ARRAY_BUFFER, g.vertices);
      for (let i = 0; i < 4; i++) {
        gl.enableVertexAttribArray(i);
        gl.vertexAttribDivisor(i, 1);
      }
      gl.pixelStorei(gl.UNPACK_ALIGNMENT, 1);
      gl.pixelStorei(gl.PACK_ALIGNMENT, 1);
      gl.blendFuncSeparate(gl.SRC_ALPHA, gl.ONE_MINUS_SRC_ALPHA, gl.ONE, gl.ONE_MINUS_SRC_ALPHA);
      canvas.addEventListener("webglcontextlost", (e) => { e.preventDefault(); lostGpu("the WebGL context was lost"); });
      const target = (w, h) => {
        const t = gl.createTexture();
        gl.activeTexture(gl.TEXTURE3);
        gl.bindTexture(gl.TEXTURE_2D, t);
        gl.texStorage2D(gl.TEXTURE_2D, 1, gl.RGBA8, w, h);
        return t;
      };
      g.draw = (f) => {
        const W = f.W, H = f.H;
        ctx = gl;
        if (g.width !== W || g.height !== H || !g.target) {
          if (g.target) gl.deleteTexture(g.target);
          if (g.scratch) gl.deleteTexture(g.scratch);
          g.target = target(W, H);
          g.scratch = target(W, H);
          gl.bindFramebuffer(gl.FRAMEBUFFER, g.fbo);
          gl.framebufferTexture2D(gl.FRAMEBUFFER, gl.COLOR_ATTACHMENT0, gl.TEXTURE_2D, g.target, 0);
          gl.bindFramebuffer(gl.FRAMEBUFFER, g.scratchFbo);
          gl.framebufferTexture2D(gl.FRAMEBUFFER, gl.COLOR_ATTACHMENT0, gl.TEXTURE_2D, g.scratch, 0);
          g.width = W;
          g.height = H;
        }
        if (f.atlas) {
          gl.activeTexture(gl.TEXTURE1);
          gl.texSubImage2D(gl.TEXTURE_2D, 0, 0, f.atlas.y, ATLAS, f.atlas.rows, gl.RED, gl.UNSIGNED_BYTE, f.atlas.data);
        }
        gl.activeTexture(gl.TEXTURE2);
        for (const p of f.pictures) {
          gl.texSubImage2D(gl.TEXTURE_2D, 0, p.at % 4096, Math.floor(p.at / 4096), p.w, p.h, gl.RGBA, gl.UNSIGNED_BYTE, p.data);
        }
        // The lines, 4096 to a row of the texture, the last row padded.
        const n = f.lines.length / 4, rows = Math.max(1, Math.ceil(n / 4096));
        gl.activeTexture(gl.TEXTURE0);
        if (rows > g.lineRows) {
          gl.deleteTexture(g.lines);
          g.lines = texture(0, gl.RGBA32F, gl.RGBA, gl.FLOAT, 4096, rows * 2);
          g.lineRows = rows * 2;
        }
        if (n > 0) {
          const padded = new Float32Array(rows * 4096 * 4);
          padded.set(f.lines);
          gl.texSubImage2D(gl.TEXTURE_2D, 0, 0, 0, 4096, rows, gl.RGBA, gl.FLOAT, padded);
        }
        gl.bindBuffer(gl.ARRAY_BUFFER, g.vertices);
        gl.bufferData(gl.ARRAY_BUFFER, f.instances, gl.STREAM_DRAW);
        gl.bindFramebuffer(gl.FRAMEBUFFER, g.fbo);
        gl.viewport(0, 0, W, H);
        gl.disable(gl.SCISSOR_TEST);
        gl.disable(gl.BLEND);
        // Scrolled pixels moved, through the scratch texture.
        const m = f.move;
        if (m) {
          gl.bindFramebuffer(gl.READ_FRAMEBUFFER, g.fbo);
          gl.bindFramebuffer(gl.DRAW_FRAMEBUFFER, g.scratchFbo);
          gl.blitFramebuffer(m.x0, m.y0, m.x1, m.y1, m.x0, m.y0, m.x1, m.y1, gl.COLOR_BUFFER_BIT, gl.NEAREST);
          gl.bindFramebuffer(gl.READ_FRAMEBUFFER, g.scratchFbo);
          gl.bindFramebuffer(gl.DRAW_FRAMEBUFFER, g.fbo);
          gl.blitFramebuffer(m.x0, m.y0, m.x1, m.y1, m.x0 + m.dx, m.y0 + m.dy, m.x1 + m.dx, m.y1 + m.dy, gl.COLOR_BUFFER_BIT, gl.NEAREST);
          gl.bindFramebuffer(gl.FRAMEBUFFER, g.fbo);
        }
        if (f.whole) {
          gl.clearColor(1, 1, 1, 1);
          gl.clear(gl.COLOR_BUFFER_BIT);
        }
        gl.useProgram(prog);
        gl.uniform2f(sizeAt, W, H);
        gl.bindVertexArray(g.vao);
        gl.enable(gl.BLEND);
        gl.enable(gl.SCISSOR_TEST);
        for (const b of f.batches) {
          // WebGL 2 has no first instance: the attributes start there.
          for (let i = 0; i < 4; i++) gl.vertexAttribPointer(i, 4, gl.FLOAT, false, INSTANCE_BYTES, b.first * INSTANCE_BYTES + i * 16);
          gl.scissor(b.x0, b.y0, b.x1 - b.x0, b.y1 - b.y0);
          gl.drawArraysInstanced(gl.TRIANGLES, 0, 6, b.count);
        }
        gl.disable(gl.SCISSOR_TEST);
        gl.disable(gl.BLEND);
        // To the canvas, flipped (its first row is at the bottom).
        if (canvas.width !== W || canvas.height !== H) {
          canvas.width = W;
          canvas.height = H;
        }
        gl.bindFramebuffer(gl.READ_FRAMEBUFFER, g.fbo);
        gl.bindFramebuffer(gl.DRAW_FRAMEBUFFER, null);
        gl.blitFramebuffer(0, 0, W, H, 0, H, W, 0, gl.COLOR_BUFFER_BIT, gl.NEAREST);
        gl.bindFramebuffer(gl.FRAMEBUFFER, null);
        shown();
      };
      g.read = async () => {
        if (!g.target) return null;
        const out = new Uint8Array(g.width * g.height * 4);
        gl.bindFramebuffer(gl.FRAMEBUFFER, g.fbo);
        gl.readPixels(0, 0, g.width, g.height, gl.RGBA, gl.UNSIGNED_BYTE, out);
        gl.bindFramebuffer(gl.FRAMEBUFFER, null);
        return out;
      };
      return g;
    } catch (e) {
      console.warn("dovy-ui: no WebGL 2 renderer here", e);
      return null;
    }
  }

  // `?present=readback`: the kept frame is read back and put on a 2D
  // canvas, where a WebGPU canvas cannot be shown (headless browsers).
  const readback = new URLSearchParams(location.search).get("present") === "readback";
  let presenting = Promise.resolve();

  // The GPU went away (a lost device or context, a browser that cannot
  // show a WebGPU canvas): a fresh canvas, and the program's pixel frames
  // from now on.
  function lostGpu(why) {
    if (!gpu) return;
    console.warn("dovy-ui: the GPU was lost (" + why + "), drawing the program's pixels");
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

  // A GPU frame: an 80-byte header (kind 2, width, height, pixels per dp
  // times 100, whole, instance floats, line floats, batches, atlas rows
  // sent, pictures, moved, the moved box x0 y0 x1 y1, dx, dy, the first
  // atlas row sent), then the instances, the lines, the batches (first,
  // count, x0, y0, x1, y1), the atlas rows (1024 bytes each), and the
  // pictures (at, width, height, RGBA padded to 4 bytes).
  function gpuFrame(buf) {
    const v = new DataView(buf);
    const h32 = (i) => v.getInt32(i * 4, true);
    const W = h32(1), H = h32(2);
    scale = h32(3) / 100;
    const nInst = h32(5), nLines = h32(6), nBatches = h32(7), nPictures = h32(9);
    const f = { W, H, whole: h32(4) === 1, atlas: null, pictures: [], batches: [], move: null };
    let at = 80;
    f.instances = new Float32Array(buf, at, nInst); at += nInst * 4;
    f.lines = new Float32Array(buf, at, nLines); at += nLines * 4;
    const batches = new Int32Array(buf, at, nBatches * 6); at += nBatches * 24;
    for (let b = 0; b < nBatches; b++) {
      const first = batches[b * 6], count = batches[b * 6 + 1];
      const x0 = Math.max(0, batches[b * 6 + 2]), y0 = Math.max(0, batches[b * 6 + 3]);
      const x1 = Math.min(W, batches[b * 6 + 4]), y1 = Math.min(H, batches[b * 6 + 5]);
      if (count > 0 && x1 > x0 && y1 > y0) f.batches.push({ first, count, x0, y0, x1, y1 });
    }
    if (h32(8) > 0) {
      f.atlas = { y: h32(17), rows: h32(8), data: new Uint8Array(buf, at, h32(8) * ATLAS) };
      at += h32(8) * ATLAS;
    }
    for (let k = 0; k < nPictures; k++) {
      const pat = v.getInt32(at, true), pw = v.getInt32(at + 4, true), ph = v.getInt32(at + 8, true);
      at += 12;
      f.pictures.push({ at: pat, w: pw, h: ph, data: new Uint8Array(buf, at, pw * ph * 4) });
      at += (pw * ph * 4 + 3) & ~3;
    }
    if (h32(10) === 1) f.move = { x0: h32(11), y0: h32(12), x1: h32(13), y1: h32(14), dx: h32(15), dy: h32(16) };
    canvas.style.width = W / scale + "px";
    canvas.style.height = H / scale + "px";
    if (canvas.width !== W || canvas.height !== H) {
      canvas.width = W;
      canvas.height = H;
    }
    gpu.draw(f);
  }

  function shown() {
    if (gpu) gpu.frames++;
    if (first) first.remove();
    host.frames++;
  }

  // The kept frame's pixels, RGBA rows, for tests.
  host.readGpu = async () => (gpu ? gpu.read() : null);

  function make(op) {
    const el = document.createElement(op.tag);
    if (op.type) el.type = op.type;
    el.dataset.id = op.id;
    if (op.tag === "input" || op.tag === "textarea") {
      el.autocomplete = "off";
      el.spellcheck = false;
      // The program does not give a password: that field is empty, and
      // carries what is typed.
      const secret = op.type === "password";
      told.set(el, { text: "", from: 0, to: 0 });
      let shown = false;
      el.addEventListener("compositionstart", (e) => {
        composing = true;
        // A keyboard may compose again a word that is there, before the
        // caret: the program gets that as edits (`input`).
        const { text, from, to } = told.get(el);
        shown = secret || (el.selectionStart === from && el.selectionEnd === to && (e.data || "") === text.slice(from, to));
      });
      el.addEventListener("compositionupdate", (e) => {
        if (shown) edit({ t: "compose", s: e.data || "" });
      });
      el.addEventListener("compositionend", (e) => {
        composing = false;
        const s = e.data || "", was = told.get(el);
        if (shown) {
          edit(s ? { t: "text", s } : { t: "compose", s });
          const at = was.from + s.length;
          if (s) told.set(el, { text: was.text.slice(0, was.from) + s + was.text.slice(was.to), from: at, to: at });
        }
        shown = false;
        if (secret) {
          el.value = "";
          told.set(el, { text: "", from: 0, to: 0 });
        } else sync(el);
      });
      el.addEventListener("input", (e) => {
        const key = erasing;
        erasing = "";
        if (composing || e.isComposing) {
          if (!shown) sync(el);
        } else if (secret) {
          if (e.data) edit({ t: "text", s: e.data });
          el.value = "";
        } else sync(el, key);
      });
      // The browser puts its own caret where a pointer goes down, in text
      // it lays out its own way; the program's stays.
      el.addEventListener("click", () => {
        const t = told.get(el);
        if (!secret && !composing) show(el, t.text, t.from, t.to);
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

  function place(el, box) {
    el.style.left = box[0] + "px";
    el.style.top = box[1] + "px";
    el.style.width = box[2] + "px";
    el.style.height = box[3] + "px";
  }

  function apply(el, op) {
    place(el, op.box);
    for (const [k, v] of Object.entries(op.attrs || {})) {
      if (v === null || v === false) el.removeAttribute(k);
      else el.setAttribute(k, v === true ? "" : v);
    }
    if (op.tag !== "input" && op.tag !== "textarea") {
      if (el.textContent !== (op.text || "")) el.textContent = op.text || "";
    } else {
      // The focused field's text comes with its caret (`field`).
      if (document.activeElement !== el) show(el, op.text || "", 0, 0);
      el.setAttribute("aria-valuetext", op.text || "");
    }
    if (op.focusable) el.tabIndex = 0;
    else el.removeAttribute("tabindex");
  }

  function dom(m) {
    if (staticLayer) { staticLayer.remove(); staticLayer = null; }
    if (m.title !== undefined) document.title = m.title;
    for (const g of m.groups || []) {
      let el = groups.get(g.id);
      if (!el) {
        el = document.createElement("div");
        el.className = "dovy-group";
        el.append(document.createElement("div"));
        groups.set(g.id, el);
        layer.appendChild(el);
      }
      place(el, g.box);
      el.firstChild.style.transform = `translate(${g.at[0]}px,${g.at[1]}px)`;
    }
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
      }
      const holder = op.in === undefined ? layer : groups.get(op.in).firstChild;
      if (el.parentNode !== holder) holder.appendChild(el);
      apply(el, op);
    }
    for (const id of m.gone || []) {
      groups.get(id)?.remove();
      groups.delete(id);
    }
    // Tree order is reading order.
    if (m.order) {
      const active = document.activeElement;
      const next = new Map();
      // `el` comes after what was put in its parent before it.
      const put = (el) => {
        const parent = el.parentNode;
        const at = next.has(parent) ? next.get(parent) : parent.firstChild;
        if (at === el) next.set(parent, el.nextSibling);
        else {
          parent.insertBefore(el, at);
          next.set(parent, at);
        }
      };
      const placed = new Set();
      for (const id of m.order) {
        const el = nodes.get(id);
        if (!el) continue;
        const group = el.parentNode === layer ? null : el.parentNode.parentNode;
        if (group && !placed.has(group)) {
          placed.add(group);
          put(group);
        }
        put(el);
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
    if (m.field) {
      const el = nodes.get(m.field.id);
      if (el && !composing && m.field.n === edits) show(el, m.field.s, m.field.from, m.field.to);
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
    // The field erases a letter by itself, as its keyboard expects, and says
    // so once it did (`input`).
    erasing = "";
    if (field && told.get(e.target)?.text && !primary && !e.shiftKey && !e.altKey &&
      (key === "Backspace" && e.target.selectionEnd > 0 || key === "Delete" && e.target.selectionStart < e.target.value.length)) {
      erasing = key;
      return;
    }
    if (key) {
      e.preventDefault();
      edit({ t: "key", key, primary, shift: e.shiftKey, alt: e.altKey });
    } else if (!field && !primary && e.key.length === 1) {
      e.preventDefault();
      edit({ t: "text", s: e.key });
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

  // One message of the program's: the DOM layer's changes, or a frame.
  function receive(data) {
    if (typeof data === "string") dom(JSON.parse(data));
    else if (new DataView(data).getInt32(0, true) === 2) gpuFrame(data);
    else frame(data);
  }

  // The program in this page. It takes one call at a time: a handler may
  // wait in the middle of one, and the next event then waits for it. A
  // frame is drawn when the browser draws, soon after an event or while
  // something moves, and looked for now and then otherwise (the caret, a
  // task that changed the state).
  // The other shells keep motion going while the program's code is busy,
  // from a second fiber (products/ui/core/src/busy.dovy). A page cannot: the
  // program, this script and every draw on the canvas share the page's one
  // thread, and the browser shows a canvas only once that thread is free.
  // A worker drawing on an OffscreenCanvas would have to own the canvas for
  // good, with the renderer and its memory apart from the program's.
  function connectProgram() {
    let calls = Promise.resolve();
    let timer = 0, asked = 0;
    const failed = (e) => {
      host.connected = false;
      console.error(e);
    };
    const call = (f) => (calls = calls.then(() => host.connected && f()).catch(failed));
    const soon = () => {
      clearTimeout(timer);
      if (!asked) asked = requestAnimationFrame(step);
    };
    const step = () => {
      call(async () => {
        const wait = await program.call("dovy_ui_frame");
        asked = 0;
        if (wait > 0) timer = setTimeout(soon, wait);
        else soon();
      });
    };
    program.onmessage = receive;
    ws = {
      readyState: 1,
      send(m) {
        call(() => program.callText("dovy_ui_message", m));
        soon();
      },
    };
    host.connected = true;
    resize();
  }

  function connect() {
    const url = (location.protocol === "https:" ? "wss://" : "ws://") + location.host + root.dataset.socket;
    ws = new WebSocket(url);
    ws.binaryType = "arraybuffer";
    ws.onopen = () => { host.connected = true; resize(); };
    ws.onclose = () => { host.connected = false; };
    ws.onmessage = (e) => receive(e.data);
  }
  // The GPU, when there is one, is ready before the first frame is asked.
  openGpu().then((g) => {
    gpu = g;
    host.renderer = g ? g.kind : "cpu";
    if (program) connectProgram();
    else if (root.dataset.socket) connect();
  });
})(typeof program === "undefined" ? null : program);
