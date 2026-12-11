// Dovy website: code highlighting and the interactive benchmark charts.
// No framework and no build step. The charts read data/bench.json, the
// JSON that `bench/compare.py --json` writes, copied there by deploy.sh.
"use strict";

// ------------------------------------------------------------ highlighting

const KEYWORDS = new Set(("fun let var if else match for in while return enum value class trait " +
  "shared async await import pub internal extend where true false null not and or is as any some " +
  "unsafe use break continue then").split(" "));

function highlight(el) {
  const src = el.textContent;
  const lang = el.className;
  let out = "";
  let i = 0;
  const esc = (s) => s.replace(/&/g, "&amp;").replace(/</g, "&lt;").replace(/>/g, "&gt;");
  const span = (cls, s) => `<span class="tok-${cls}">${esc(s)}</span>`;
  while (i < src.length) {
    const rest = src.slice(i);
    let m;
    if ((m = rest.match(lang === "sh" ? /^#[^\n]*/ : /^\/\/[^\n]*/))) {
      out += span("com", m[0]);
    } else if ((m = rest.match(/^"(?:[^"\\\n]|\\.)*"/))) {
      out += span("str", m[0]);
    } else if (lang === "dovy" && (m = rest.match(/^@[A-Za-z]+/))) {
      out += span("ann", m[0]);
    } else if ((m = rest.match(/^\d+(?:\.\d+)?[a-z]?/))) {
      out += span("num", m[0]);
    } else if ((m = rest.match(/^[A-Za-z_]\w*/))) {
      const w = m[0];
      if (lang === "dovy" && KEYWORDS.has(w)) out += span("kw", w);
      else if (lang === "dovy" && /^[A-Z]/.test(w)) out += span("ty", w);
      else if (lang === "sh" && /^(git|cd|cargo|export|dovy)$/.test(w)) out += span("kw", w);
      else out += esc(w);
    } else {
      m = [rest[0]];
      out += esc(m[0]);
    }
    i += m[0].length;
  }
  el.innerHTML = out;
}

document.querySelectorAll("pre code").forEach(highlight);

// A copy button on every code block.
const COPY_ICON = '<svg viewBox="0 0 24 24" aria-hidden="true"><rect x="8" y="8" width="12" height="12" rx="2" fill="none" stroke="currentColor" stroke-width="2"/><path d="M16 8V6a2 2 0 0 0-2-2H6a2 2 0 0 0-2 2v8a2 2 0 0 0 2 2h2" fill="none" stroke="currentColor" stroke-width="2"/></svg>';
document.querySelectorAll(".code-card").forEach((card) => {
  const code = card.querySelector("pre code");
  if (!code) return;
  const b = document.createElement("button");
  b.type = "button";
  b.className = "copy";
  b.setAttribute("aria-label", "Copy the code");
  b.innerHTML = COPY_ICON + "<span>Copy</span>";
  b.addEventListener("click", async () => {
    const text = code.textContent;
    try {
      await navigator.clipboard.writeText(text);
    } catch {
      const area = document.createElement("textarea");
      area.value = text;
      document.body.appendChild(area);
      area.select();
      document.execCommand("copy");
      area.remove();
    }
    b.querySelector("span").textContent = "Copied";
    setTimeout(() => { b.querySelector("span").textContent = "Copy"; }, 1500);
  });
  card.appendChild(b);
});

// ------------------------------------------------------------ theme

const themeButton = document.getElementById("theme");
function showTheme() {
  const dark = document.documentElement.dataset.theme !== "light";
  themeButton.textContent = dark ? "☀ Light" : "☾ Dark";
  themeButton.setAttribute("aria-pressed", String(!dark));
}
themeButton.addEventListener("click", () => {
  const next = document.documentElement.dataset.theme === "light" ? "dark" : "light";
  document.documentElement.dataset.theme = next;
  localStorage.setItem("dovy-theme", next);
  showTheme();
});
showTheme();

// ------------------------------------------------------------ benchmarks

const LANGS = ["C", "Rust", "Go", "Java", "JavaScript", "PHP", "Python"];
const CLOSE = new Set(["C", "Rust", "Go", "Java"]);
const SVG = "http://www.w3.org/2000/svg";

const state = { metric: "seconds", view: "overall", shown: new Set(CLOSE), data: null };
const chart = document.getElementById("chart");
const tip = document.getElementById("tip");

function el(name, attrs, parent, text) {
  const e = document.createElementNS(SVG, name);
  for (const [k, v] of Object.entries(attrs || {})) e.setAttribute(k, v);
  if (text !== undefined) e.textContent = text;
  if (parent) parent.appendChild(e);
  return e;
}

const color = (lang) => `var(--s-${lang})`;
const geomean = (xs) => Math.exp(xs.reduce((a, x) => a + Math.log(x), 0) / xs.length);
const fmtRatio = (r) => (r < 10 ? r.toFixed(2) : r < 100 ? r.toFixed(1) : r.toFixed(0)) + "×";
const fmtValue = (v, metric) => metric === "seconds"
  ? (v < 1 ? (v * 1000).toFixed(0) + " ms" : v.toFixed(2) + " s")
  : v.toFixed(1) + " MiB";
const version = (lang) => (state.data.versions[lang] || {}).version || "";

function results(bench) {
  const by = {};
  for (const r of bench.results) by[r.language] = r;
  return by;
}

// The ratio of `lang` to Dovy on `bench`, or null.
function ratio(bench, lang, metric) {
  const by = results(bench);
  const d = by.Dovy, r = by[lang];
  if (!d || !r || !d[metric] || !r[metric]) return null;
  return r[metric] / d[metric];
}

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

const tickText = (t) => (t < 1 ? "1/" + Math.round(1 / t) : t) + "×";

// A bar from the 1× line to x, its outer end rounded.
function bar(g, from, to, y, h, lang) {
  const r = Math.min(4, h / 2, Math.abs(to - from) / 2);
  const [a, b] = to >= from ? [from, to] : [to, from];
  const d = to >= from
    ? `M${a},${y}H${b - r}Q${b},${y} ${b},${y + r}V${y + h - r}Q${b},${y + h} ${b - r},${y + h}H${a}Z`
    : `M${b},${y}H${a + r}Q${a},${y} ${a},${y + r}V${y + h - r}Q${a},${y + h} ${a + r},${y + h}H${b}Z`;
  return el("path", { d, fill: color(lang), class: "mark" }, g);
}

function frame(width, height) {
  chart.innerHTML = "";
  const svg = el("svg", { viewBox: `0 0 ${width} ${height}`, role: "img" }, chart);
  return svg;
}

function drawAxis(svg, ax, top, bottom, words) {
  for (const t of ax.ticks) {
    const x = ax.scale(t);
    if (t !== 1) el("line", { x1: x, x2: x, y1: top, y2: bottom, class: "grid" }, svg);
    el("text", { x, y: bottom + 16, "text-anchor": "middle", class: "tick" }, svg, tickText(t));
  }
  const one = ax.scale(1);
  el("text", { x: one - 6, y: bottom + 33, "text-anchor": "end", class: "tick" }, svg, "← " + words[0]);
  el("text", { x: one + 6, y: bottom + 33, class: "tick" }, svg, words[1] + " →");
  el("text", { x: one, y: top - 8, "text-anchor": "middle", class: "value", "font-weight": 600 }, svg, "Dovy = 1×");
  return () => el("line", { x1: one, x2: one, y1: top, y2: bottom, class: "base" }, svg);
}

function words(metric) {
  return metric === "seconds" ? ["faster than Dovy", "slower than Dovy"] : ["less memory", "more memory"];
}

// What each program measures, shown when its name is hovered or tapped.
const HINTS = {
  "nbody": "Simulates the orbits of the Sun and the four giant planets, step by step: floating-point arithmetic in tight loops.",
  "spectral-norm": "Estimates the largest singular value of a matrix by repeated multiplication: nested loops of divisions and additions.",
  "binary-trees": "Builds and discards millions of small binary trees: the cost of allocating and freeing memory.",
  "dot": "The dot product of two long lists of numbers, written as a plain loop.",
  "simd-dot": "The same dot product written with explicit vector instructions (SIMD).",
  "quantized-dot": "The dot product of two lists of small integers (bytes), as used to compare compressed AI embeddings.",
  "simd-clamp": "Clamps every number of a long list to a range, with explicit vector instructions (SIMD).",
  "hashmap": "Counts pseudo-random integer keys in a hash map, then looks each one up: inserts, updates and lookups.",
  "words": "Builds a long text, splits it into words, counts each word in a map and upper-cases them: everyday string work.",
  "fannkuch": "Goes through every ordering of ten numbers and flips prefixes of each: tight loops over small arrays (a classic from the Benchmarks Game).",
  "stencil": "Averages each cell of a grid with its four neighbours, twenty times over: the grid is a list of rows, read and written through two indices, as code that keeps a table as a list of lists does.",
  "matmul": "Multiplies two matrices kept row by row in flat lists: loops whose indices are computed from two variables, as numeric code writes them.",
  "format": "Builds a line of text from two numbers, splits it and reads a number back, a million times: formatting, splitting and parsing text records.",
  "sort": "Sorts a million records by a key, then a million integers.",
  "dispatch": "Sums the areas of a million shapes of three kinds through an interface: calls decided at run time.",
  "pipeline": "Runs a list through map, filter, map and fold with lambdas: the cost of a stream pipeline.",
  "channels": "Passes integers through four concurrent stages over bounded channels: message passing and scheduling.",
  "saxpy": "y = a * x + y over two long lists, written as a plain loop that the compiler vectorizes.",
  "int-sum": "Sums a long list of integers with every addition checked for overflow.",
};

function hint(name) {
  return `<b>${name}</b><div style="max-width:260px;white-space:normal">${HINTS[name] || ""}</div>`;
}

function showTip(evt, html, mark) {
  tip.innerHTML = html;
  tip.hidden = false;
  const box = chart.parentElement.getBoundingClientRect();
  const p = evt.touches ? evt.touches[0] : evt;
  let x = (p.clientX ?? box.left + box.width / 2) - box.left + 14;
  let y = (p.clientY ?? box.top + 80) - box.top + 14;
  if (x + 230 > box.width) x -= 250;
  tip.style.left = x + "px";
  tip.style.top = y + "px";
  chart.classList.add("hovering");
  chart.querySelectorAll(".mark.on").forEach((m) => m.classList.remove("on"));
  if (mark) mark.classList.add("on");
}

function hideTip() {
  tip.hidden = true;
  chart.classList.remove("hovering");
}

function hover(target, mark, html) {
  target.setAttribute("tabindex", "0");
  target.addEventListener("mousemove", (e) => showTip(e, html(), mark));
  target.addEventListener("mouseleave", hideTip);
  target.addEventListener("focus", (e) => {
    const r = target.getBoundingClientRect();
    showTip({ clientX: r.right, clientY: r.top }, html(), mark);
  });
  target.addEventListener("blur", hideTip);
  target.addEventListener("touchstart", (e) => showTip(e, html(), mark), { passive: true });
}

function drawOverall() {
  const { data, metric } = state;
  const rows = [];
  for (const lang of LANGS) {
    const rs = data.benchmarks.map((b) => ratio(b, lang, metric)).filter((r) => r);
    if (rs.length) rows.push({ lang, r: geomean(rs), n: rs.length });
  }
  rows.sort((a, b) => a.r - b.r);
  const width = Math.max(chart.clientWidth, 320);
  const narrow = width < 560;
  const left = narrow ? 104 : 220, right = 64, top = 30, rowH = 36, barH = 16;
  const bottom = top + rowH * rows.length;
  const svg = frame(width, bottom + 46);
  const ax = axis(rows.map((r) => r.r), left, width - right);
  const base = drawAxis(svg, ax, top, bottom, words(metric));
  rows.forEach((row, i) => {
    const y = top + i * rowH + (rowH - barH) / 2;
    const cy = y + barH / 2 + 4;
    el("text", { x: 0, y: cy, class: "label" }, svg, row.lang);
    if (!narrow) el("text", { x: 92, y: cy, class: "sublabel" }, svg, version(row.lang));
    const x1 = ax.scale(1), x = ax.scale(row.r);
    const mark = bar(svg, x1, x, y, barH, row.lang);
    el("text", { x: x >= x1 ? x + 6 : x - 6, y: cy, "text-anchor": x >= x1 ? "start" : "end", class: "value" }, svg, fmtRatio(row.r));
    const hit = el("rect", { x: 0, y: top + i * rowH, width, height: rowH, class: "hit" }, svg);
    hover(hit, mark, () => {
      const better = row.r < 1;
      const what = metric === "seconds" ? (better ? "faster" : "slower") : (better ? "less memory" : "more memory");
      const factor = better ? 1 / row.r : row.r;
      return `<b>${row.lang} <span style="font-weight:400;color:var(--ink-2)">${version(row.lang)}</span></b>
        <div class="row"><span>Geometric mean vs Dovy</span><span>${fmtRatio(row.r)}</span></div>
        <div class="row"><span>In words</span><span>${factor.toFixed(2)}× ${what}</span></div>
        <div class="row"><span>Programs</span><span>${row.n}</span></div>`;
    });
  });
  base();
}

function drawPerBench() {
  const { data, metric } = state;
  const langs = LANGS.filter((l) => state.shown.has(l));
  const width = Math.max(chart.clientWidth, 320);
  const narrow = width < 560;
  const left = narrow ? 96 : 170, right = 60, top = 30, barH = 11, gap = 3, groupGap = 18;
  const groupH = Math.max(langs.length, 1) * (barH + gap) - gap;
  const benches = data.benchmarks;
  const bottom = top + benches.length * (groupH + groupGap) - groupGap;
  const svg = frame(width, bottom + 46);
  const all = [];
  benches.forEach((b) => langs.forEach((l) => { const r = ratio(b, l, metric); if (r) all.push(r); }));
  const ax = axis(all, left, width - right);
  const base = drawAxis(svg, ax, top, bottom, words(metric));
  benches.forEach((b, i) => {
    const gy = top + i * (groupH + groupGap);
    if (i) el("line", { x1: 0, x2: width, y1: gy - groupGap / 2, y2: gy - groupGap / 2, class: "grid" }, svg);
    el("text", { x: 0, y: gy + groupH / 2 + 4, class: "group" + (HINTS[b.name] ? " hinted" : "") }, svg, b.name);
    if (HINTS[b.name]) {
      const label = el("rect", { x: 0, y: gy, width: left - 8, height: groupH, class: "hit hint" }, svg);
      label.setAttribute("aria-label", `${b.name}: ${HINTS[b.name]}`);
      hover(label, null, () => hint(b.name));
    }
    const by = results(b);
    langs.forEach((lang, j) => {
      const r = ratio(b, lang, metric);
      if (!r) return;
      const y = gy + j * (barH + gap);
      const x1 = ax.scale(1), x = ax.scale(r);
      const mark = bar(svg, x1, x, y, barH, lang);
      el("text", { x: x >= x1 ? x + 5 : x - 5, y: y + barH - 1, "text-anchor": x >= x1 ? "start" : "end", class: "value" }, svg, fmtRatio(r));
      const hit = el("rect", { x: left - 4, y: y - gap / 2, width: width - left + 4, height: barH + gap, class: "hit" }, svg);
      hover(hit, mark, () => `<b>${b.name}: ${lang} <span style="font-weight:400;color:var(--ink-2)">${version(lang)}</span></b>
        <div class="row"><span>${lang}</span><span>${fmtValue(by[lang][metric], metric)}</span></div>
        <div class="row"><span>Dovy</span><span>${fmtValue(by.Dovy[metric], metric)}</span></div>
        <div class="row"><span>Relative to Dovy</span><span>${fmtRatio(r)}</span></div>`);
    });
  });
  base();
}

function drawTable() {
  const { data, metric } = state;
  tip.hidden = true;
  const head = ["Program", "Dovy"].concat(LANGS);
  let html = `<div class="table-wrap"><table class="data"><thead><tr>${head.map((h) =>
    `<th scope="col">${h}${h !== "Program" ? `<br><span style="font-weight:400">${version(h)}</span>` : ""}</th>`).join("")}</tr></thead><tbody>`;
  for (const b of data.benchmarks) {
    const by = results(b);
    html += `<tr><th scope="row" style="text-align:left"><span class="hinted" tabindex="0" data-hint="${b.name}">${b.name}</span> <span style="color:var(--ink-2);font-weight:400">(${b.size})</span></th>`;
    for (const l of ["Dovy"].concat(LANGS)) {
      const r = by[l];
      if (!r || !r[metric]) { html += `<td>${r && r.note ? "✗" : ""}</td>`; continue; }
      const rel = l === "Dovy" ? "" : ` <span style="color:var(--ink-2)">(${fmtRatio(ratio(b, l, metric))})</span>`;
      html += `<td>${fmtValue(r[metric], metric)}${rel}</td>`;
    }
    html += "</tr>";
  }
  html += "</tbody></table></div>";
  chart.innerHTML = html;
  chart.querySelectorAll("[data-hint]").forEach((e) => hover(e, null, () => hint(e.dataset.hint)));
}

function draw() {
  if (!state.data) return;
  hideTip();
  const time = state.metric === "seconds";
  const titles = {
    overall: time ? "Time relative to Dovy, geometric mean of all programs" : "Peak memory relative to Dovy, geometric mean of all programs",
    bench: time ? "Time relative to Dovy, per program" : "Peak memory relative to Dovy, per program",
    table: time ? "Wall time, best run" : "Peak resident memory of one run",
  };
  document.getElementById("chart-title").textContent = titles[state.view];
  document.getElementById("chart-sub").textContent = state.view === "table"
    ? "In brackets: relative to Dovy. Above 1× took longer or used more."
    : (time ? "Log scale, so twice as fast and twice as slow are the same length."
            : "Log scale, so half and double the memory are the same length.") + " Hover or tap a bar for the numbers, or a program's name for what it measures.";
  document.getElementById("chips").style.display = state.view === "bench" ? "" : "none";
  if (state.view === "overall") drawOverall();
  else if (state.view === "bench") drawPerBench();
  else drawTable();
}

function setup(data) {
  // Programs written in only one other language (C) are left out: means
  // over unlike sets of programs would not compare.
  data.benchmarks = data.benchmarks.filter((b) => b.results.length >= 4);
  state.data = data;
  // `?view=bench&metric=mib` opens the charts on another view, for links.
  const q = new URLSearchParams(location.search);
  if (["overall", "bench", "table"].includes(q.get("view"))) state.view = q.get("view");
  if (["seconds", "mib"].includes(q.get("metric"))) state.metric = q.get("metric");
  document.querySelectorAll("[data-view]").forEach((o) => o.setAttribute("aria-pressed", String(o.dataset.view === state.view)));
  document.querySelectorAll("[data-metric]").forEach((o) => o.setAttribute("aria-pressed", String(o.dataset.metric === state.metric)));
  const chips = document.getElementById("chips");
  for (const lang of LANGS) {
    const b = document.createElement("button");
    b.type = "button";
    b.className = "chip";
    b.setAttribute("aria-pressed", String(state.shown.has(lang)));
    b.innerHTML = `<i style="background:${color(lang)}"></i>${lang}`;
    b.addEventListener("click", () => {
      if (state.shown.has(lang)) state.shown.delete(lang); else state.shown.add(lang);
      b.setAttribute("aria-pressed", String(state.shown.has(lang)));
      draw();
    });
    chips.appendChild(b);
  }
  document.querySelectorAll("[data-metric]").forEach((b) => b.addEventListener("click", () => {
    state.metric = b.dataset.metric;
    document.querySelectorAll("[data-metric]").forEach((o) => o.setAttribute("aria-pressed", String(o === b)));
    draw();
  }));
  document.querySelectorAll("[data-view]").forEach((b) => b.addEventListener("click", () => {
    state.view = b.dataset.view;
    document.querySelectorAll("[data-view]").forEach((o) => o.setAttribute("aria-pressed", String(o === b)));
    draw();
  }));
  const date = new Date(data.date + "T12:00:00Z").toLocaleDateString("en-GB", { day: "numeric", month: "long", year: "numeric" });
  document.getElementById("meta").textContent =
    `Measured on ${date} on ${data.machine}. Wall time including start-up, best of ${data.runs} runs after a warm-up. Each language is its latest stable release:`;
  document.getElementById("versions").innerHTML = ["Dovy"].concat(LANGS).filter((l) => data.versions[l])
    .map((l) => `<span><b>${l}</b> ${data.versions[l].version} <span title="build">· ${data.versions[l].build}</span></span>`).join("");
  draw();
  let pending = 0;
  window.addEventListener("resize", () => {
    cancelAnimationFrame(pending);
    pending = requestAnimationFrame(draw);
  });
}

fetch("data/bench.json")
  .then((r) => r.json())
  .then(setup)
  .catch(() => { document.getElementById("meta").textContent = "The benchmark results could not be loaded."; });
