// Dovy website: a benchmark of one Dovy product against the tools it competes with, drawn like the language
// benchmark of the home page (app.js): bars relative to Dovy on a log axis, a switch between the measures
// (time, peak memory), and three views. No framework and no build step.
//
// A page places   <div class="viz-root suite-viz" data-suite="suites/dovy-ai.json"></div>
// and loads this file; the controls and the chart are built here from the JSON, so every page that shows a
// suite shows the same thing. To add a product (a cache against Redis, say), add its JSON file and one such div.
"use strict";

(function () {
  const SVG = "http://www.w3.org/2000/svg";
  const el = (name, attrs, parent, text) => {
    const e = document.createElementNS(SVG, name);
    for (const [k, v] of Object.entries(attrs || {})) e.setAttribute(k, v);
    if (text !== undefined) e.textContent = text;
    if (parent) parent.appendChild(e);
    return e;
  };
  const html = (tag, cls, parent, text) => {
    const e = document.createElement(tag);
    if (cls) e.className = cls;
    if (text !== undefined) e.textContent = text;
    if (parent) parent.appendChild(e);
    return e;
  };
  const geomean = (xs) => Math.exp(xs.reduce((a, x) => a + Math.log(x), 0) / xs.length);
  const fmtRatio = (r) => (r < 10 ? r.toFixed(2) : r < 100 ? r.toFixed(1) : r.toFixed(0)) + "×";
  const fmtValue = (v, format) => format === "mb"
    ? (v >= 1000 ? (v / 1000).toFixed(2) + " GB" : v.toFixed(0) + " MB")
    : (v < 1 ? (v * 1000).toFixed(0) + " ms" : v.toFixed(2) + " s");
  const tickText = (t) => (t < 1 ? "1/" + Math.round(1 / t) : t) + "×";

  // A log axis through 1×, from powers of two around the values.
  function axis(values, x0, x1) {
    const steps = [1 / 8, 1 / 4, 1 / 2, 1, 2, 4, 8, 16, 32, 64, 128, 256, 512];
    const lo = Math.min(1, ...values), hi = Math.max(1, ...values);
    const a = Math.max(...steps.filter((t) => t <= lo * 1.0001).concat([steps[0]]));
    const b = Math.min(...steps.filter((t) => t >= hi * 0.9999).concat([steps[steps.length - 1]]));
    const ticks = steps.filter((t) => t >= a && t <= b);
    const scale = (v) => x0 + ((Math.log(Math.min(Math.max(v, a), b)) - Math.log(a)) / (Math.log(b) - Math.log(a))) * (x1 - x0);
    return { scale, ticks };
  }

  function mount(root, data) {
    const dark = () => document.documentElement.dataset.theme !== "light";
    const color = (o) => (dark() && o.colorDark) || o.color;
    const state = { metric: data.metrics[0], view: data.defaultView === "items" ? "items" : "overall" };
    const others = data.others, base = data.baseline;
    const word = data.itemWord || "program";

    root.innerHTML = "";
    const controls = html("div", "controls", root);
    controls.setAttribute("role", "group");
    controls.setAttribute("aria-label", "Chart options");
    const seg = (label, options, current, pick) => {
      const s = html("div", "seg", controls);
      s.setAttribute("role", "radiogroup");
      s.setAttribute("aria-label", label);
      const buttons = options.map(([value, text]) => {
        const b = html("button", "", s, text);
        b.type = "button";
        b.setAttribute("aria-pressed", String(value === current));
        b.addEventListener("click", () => {
          buttons.forEach((o) => o.setAttribute("aria-pressed", String(o === b)));
          pick(value);
          draw();
        });
        return b;
      });
    };
    seg("Measure", data.metrics.map((m) => [m, m.label]), state.metric, (m) => { state.metric = m; });
    seg("View", [["items", "Per " + word], ["overall", "Overall"], ["table", "Table"]], state.view, (v) => { state.view = v; });
    const legend = html("div", "versions suite-legend", controls);
    legend.innerHTML = others.map((o) =>
      `<span><i style="background:${color(o)}"></i><b>${o.name}</b>${o.note ? " " + o.note : ""}</span>`).join("")
      + `<span>against <b>${base}</b>${data.baselineNote ? " " + data.baselineNote : ""}</span>`;

    const card = html("div", "chart-card", root);
    const title = html("h3", "", card);
    const sub = html("p", "chart-sub", card);
    const chart = html("div", "chart", card);
    const tip = html("div", "tip", card);
    tip.setAttribute("role", "status");
    tip.hidden = true;
    const meta = html("p", "meta", root, data.meta || "");
    if (data.more && root.dataset.more !== "off") {
      meta.appendChild(document.createTextNode(" "));
      const a = html("a", "", meta, data.more.text);
      a.href = data.more.href;
    }

    const ratio = (item, other, key) => {
      const d = item.values[base], r = item.values[other];
      return d && r && d[key] && r[key] ? r[key] / d[key] : null;
    };
    function showTip(evt, content, mark) {
      tip.innerHTML = content;
      tip.hidden = false;
      const box = card.getBoundingClientRect();
      const p = evt.touches ? evt.touches[0] : evt;
      let x = (p.clientX ?? box.left + box.width / 2) - box.left + 14;
      const y = (p.clientY ?? box.top + 80) - box.top + 14;
      if (x + 230 > box.width) x -= 250;
      tip.style.left = Math.max(x, 4) + "px";
      tip.style.top = y + "px";
      chart.classList.add("hovering");
      chart.querySelectorAll(".mark.on").forEach((m) => m.classList.remove("on"));
      if (mark) mark.classList.add("on");
    }
    function hideTip() {
      tip.hidden = true;
      chart.classList.remove("hovering");
    }
    function hover(target, mark, content) {
      target.setAttribute("tabindex", "0");
      target.addEventListener("mousemove", (e) => showTip(e, content(), mark));
      target.addEventListener("mouseleave", hideTip);
      target.addEventListener("focus", () => {
        const r = target.getBoundingClientRect();
        showTip({ clientX: r.right, clientY: r.top }, content(), mark);
      });
      target.addEventListener("blur", hideTip);
      target.addEventListener("touchstart", (e) => showTip(e, content(), mark), { passive: true });
    }
    // A bar from the 1× line to x, its outer end rounded.
    function bar(g, from, to, y, h, fill) {
      const r = Math.min(4, h / 2, Math.abs(to - from) / 2);
      const [a, b] = to >= from ? [from, to] : [to, from];
      const d = to >= from
        ? `M${a},${y}H${b - r}Q${b},${y} ${b},${y + r}V${y + h - r}Q${b},${y + h} ${b - r},${y + h}H${a}Z`
        : `M${b},${y}H${a + r}Q${a},${y} ${a},${y + r}V${y + h - r}Q${a},${y + h} ${a + r},${y + h}H${b}Z`;
      return el("path", { d, fill, class: "mark" }, g);
    }
    function frame(width, height, label) {
      chart.innerHTML = "";
      return el("svg", { viewBox: `0 0 ${width} ${height}`, role: "img", "aria-label": label }, chart);
    }
    function drawAxis(svg, ax, top, bottom) {
      for (const t of ax.ticks) {
        const x = ax.scale(t);
        if (t !== 1) el("line", { x1: x, x2: x, y1: top, y2: bottom, class: "grid" }, svg);
        el("text", { x, y: bottom + 16, "text-anchor": "middle", class: "tick" }, svg, tickText(t));
      }
      const one = ax.scale(1), words = state.metric.words;
      el("text", { x: one - 6, y: bottom + 33, "text-anchor": "end", class: "tick" }, svg, "← " + words[0]);
      el("text", { x: one + 6, y: bottom + 33, class: "tick" }, svg, words[1] + " →");
      el("text", { x: one, y: top - 8, "text-anchor": "middle", class: "value", "font-weight": 600 }, svg, base + " = 1×");
      return () => el("line", { x1: one, x2: one, y1: top, y2: bottom, class: "base" }, svg);
    }
    const inWords = (r) => `${(r < 1 ? 1 / r : r).toFixed(2)}× ${r < 1 ? state.metric.better : state.metric.worse}`;

    function drawOverall() {
      const key = state.metric.key;
      const rows = others.map((o) => {
        const rs = data.items.map((it) => ratio(it, o.name, key)).filter((r) => r);
        return { o, r: rs.length ? geomean(rs) : null, n: rs.length };
      }).filter((row) => row.r).sort((a, b) => a.r - b.r);
      const width = Math.max(chart.clientWidth, 320), narrow = width < 560;
      const left = narrow ? 104 : 220, right = 64, top = 30, rowH = 36, barH = 16;
      const bottom = top + rowH * rows.length;
      const svg = frame(width, bottom + 46, title.textContent);
      const ax = axis(rows.map((r) => r.r), left, width - right);
      const line = drawAxis(svg, ax, top, bottom);
      rows.forEach((row, i) => {
        const y = top + i * rowH + (rowH - barH) / 2, cy = y + barH / 2 + 4;
        el("text", { x: 0, y: cy, class: "label" }, svg, row.o.name);
        if (!narrow && row.o.note) el("text", { x: 92, y: cy, class: "sublabel" }, svg, row.o.note);
        const x1 = ax.scale(1), x = ax.scale(row.r);
        const mark = bar(svg, x1, x, y, barH, color(row.o));
        el("text", { x: x >= x1 ? x + 6 : x - 6, y: cy, "text-anchor": x >= x1 ? "start" : "end", class: "value" }, svg, fmtRatio(row.r));
        const hit = el("rect", { x: 0, y: top + i * rowH, width, height: rowH, class: "hit" }, svg);
        hover(hit, mark, () => `<b>${row.o.name}</b>
          <div class="row"><span>Geometric mean vs ${base}</span><span>${fmtRatio(row.r)}</span></div>
          <div class="row"><span>In words</span><span>${inWords(row.r)}</span></div>
          <div class="row"><span>${word[0].toUpperCase() + word.slice(1)}s</span><span>${row.n}</span></div>`);
      });
      line();
    }

    function drawItems() {
      const key = state.metric.key, format = state.metric.format;
      const width = Math.max(chart.clientWidth, 320), narrow = width < 560;
      const left = narrow ? 112 : 170, right = 60, top = 30, barH = others.length > 1 ? 11 : 16, gap = 3, groupGap = 18;
      const groupH = others.length * (barH + gap) - gap;
      const bottom = top + data.items.length * (groupH + groupGap) - groupGap;
      const svg = frame(width, bottom + 46, title.textContent);
      const all = [];
      data.items.forEach((it) => others.forEach((o) => { const r = ratio(it, o.name, key); if (r) all.push(r); }));
      const ax = axis(all, left, width - right);
      const line = drawAxis(svg, ax, top, bottom);
      data.items.forEach((it, i) => {
        const gy = top + i * (groupH + groupGap);
        if (i) el("line", { x1: 0, x2: width, y1: gy - groupGap / 2, y2: gy - groupGap / 2, class: "grid" }, svg);
        el("text", { x: 0, y: gy + groupH / 2 + 4, class: "group" }, svg, it.name);
        others.forEach((o, j) => {
          const r = ratio(it, o.name, key);
          if (!r) return;
          const y = gy + j * (barH + gap);
          const x1 = ax.scale(1), x = ax.scale(r);
          const mark = bar(svg, x1, x, y, barH, color(o));
          el("text", { x: x >= x1 ? x + 5 : x - 5, y: y + barH / 2 + 4, "text-anchor": x >= x1 ? "start" : "end", class: "value" }, svg, fmtRatio(r));
          const hit = el("rect", { x: left - 4, y: y - gap / 2, width: width - left + 4, height: barH + gap, class: "hit" }, svg);
          hover(hit, mark, () => `<b>${it.name}: ${o.name}</b>
            <div class="row"><span>${o.name}</span><span>${fmtValue(it.values[o.name][key], format)}</span></div>
            <div class="row"><span>${base}</span><span>${fmtValue(it.values[base][key], format)}</span></div>
            <div class="row"><span>Relative to ${base}</span><span>${fmtRatio(r)}</span></div>
            <div class="row"><span>In words</span><span>${inWords(r)}</span></div>`);
        });
      });
      line();
    }

    function drawTable() {
      const key = state.metric.key, format = state.metric.format;
      const cols = [base].concat(others.map((o) => o.name));
      const notes = Object.fromEntries([[base, data.baselineNote || ""]].concat(others.map((o) => [o.name, o.note || ""])));
      let out = `<div class="table-wrap"><table class="data"><thead><tr><th scope="col">${word[0].toUpperCase() + word.slice(1)}</th>${cols.map((c) =>
        `<th scope="col">${c}<br><span style="font-weight:400">${notes[c]}</span></th>`).join("")}</tr></thead><tbody>`;
      for (const it of data.items) {
        out += `<tr><th scope="row" style="text-align:left">${it.name}</th>`;
        for (const c of cols) {
          const v = it.values[c];
          if (!v || !v[key]) { out += "<td></td>"; continue; }
          const rel = c === base ? "" : ` <span style="color:var(--ink-2)">(${fmtRatio(ratio(it, c, key))})</span>`;
          out += `<td>${fmtValue(v[key], format)}${rel}</td>`;
        }
        out += "</tr>";
      }
      chart.innerHTML = out + "</tbody></table></div>";
    }

    function draw() {
      hideTip();
      const m = state.metric;
      title.textContent = state.view === "overall" ? `${m.label} relative to ${base}, geometric mean of the ${data.items.length} ${word}s`
        : state.view === "items" ? `${m.label} relative to ${base}, per ${word}` : m.title;
      sub.textContent = state.view === "table" ? `In brackets: relative to ${base}. Above 1× took longer or used more.` : m.title + ".";
      if (state.view === "overall") drawOverall();
      else if (state.view === "items") drawItems();
      else drawTable();
    }
    draw();
    let pending = 0;
    window.addEventListener("resize", () => { cancelAnimationFrame(pending); pending = requestAnimationFrame(draw); });
    // A panel that was hidden when it was drawn has no width yet: draw again when it shows, and on a theme change.
    if ("ResizeObserver" in window) new ResizeObserver(() => { cancelAnimationFrame(pending); pending = requestAnimationFrame(draw); }).observe(chart);
    new MutationObserver(draw).observe(document.documentElement, { attributes: true, attributeFilter: ["data-theme"] });
  }

  document.querySelectorAll(".suite-viz[data-suite]").forEach((root) => {
    fetch(root.dataset.suite).then((r) => r.json()).then((data) => mount(root, data))
      .catch(() => { root.textContent = "The benchmark results could not be loaded."; });
  });

  // Tabs over several benchmarks (the language, then one a product): `?bench=ai` opens a tab, for links.
  document.querySelectorAll("[data-bench-tabs]").forEach((list) => {
    const tabs = [...list.querySelectorAll("[data-bench]")];
    const show = (id, remember) => {
      tabs.forEach((t) => {
        const on = t.dataset.bench === id;
        t.setAttribute("aria-selected", String(on));
        t.setAttribute("aria-pressed", String(on));
        document.getElementById(t.getAttribute("aria-controls")).hidden = !on;
      });
      if (remember) {
        const q = new URLSearchParams(location.search);
        if (id === tabs[0].dataset.bench) q.delete("bench"); else q.set("bench", id);
        const s = q.toString().replace(/%2C/g, ",");
        history.replaceState(null, "", location.pathname + (s ? "?" + s : "") + location.hash);
      }
      window.dispatchEvent(new Event("resize"));
    };
    tabs.forEach((t) => t.addEventListener("click", () => show(t.dataset.bench, true)));
    const want = new URLSearchParams(location.search).get("bench");
    if (tabs.some((t) => t.dataset.bench === want)) show(want, false);
  });
})();
