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
  const canvas = document.createElement("canvas");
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
  const ctx = canvas.getContext("2d");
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
    if (w > 0 && h > 0) {
      ctx.putImageData(new ImageData(new Uint8ClampedArray(buf, 32, w * h * 4), w, h), x, y);
    }
    if (first) first.remove();
    host.frames++;
  }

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
      touch, hover: matchMedia("(hover: hover)").matches, kb: keyboard(touch),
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
      else frame(e.data);
    };
  }
  if (root.dataset.socket) connect();
})();
