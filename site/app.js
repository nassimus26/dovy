// Dovy website: the interactive benchmark charts (common.js highlights code).
// No framework and no build step. The charts read data/bench.json, the
// JSON that `bench/compare.py --json` writes, copied there by deploy.sh;
// data/machines.json lists the newest run of each machine (deploy.sh too),
// and a switch shows one machine at a time.
"use strict";

// ------------------------------------------------------------ benchmarks

const LANGS = ["C", "Rust", "Go", "Zig", "Mk", "Blood", "Java", "C#", "JavaScript", "PHP", "Python"];
// A language written for fewer than this share of the programs shown is
// left out of the means (its programs stay in the other views).
const COVERAGE = 0.5;
// The languages shown per program until the reader picks others.
const CLOSE = new Set(["C", "Rust", "Go", "Blood", "Java", "C#", "Python"]);
// Languages with no build. Their start time is not a build time, so the
// build views leave them out.
const INTERPRETED = new Set(["JavaScript", "PHP", "Python"]);
const charted = () => LANGS.filter((l) => !(state.metric === "build" && INTERPRETED.has(l)));
const SVG = "http://www.w3.org/2000/svg";

const state = { metric: "seconds", view: "overall", read: "words", group: "all", shown: new Set(CLOSE), data: null };
// The programs of the chosen group: whole small programs (the suite
// `apps`), the kernels, or all.
const programs = () => state.data.benchmarks.filter((b) =>
  state.group === "all" || (state.group === "apps") === (b.suite === "apps"));
const chart = document.getElementById("chart");
// A result file as the server has it now: a browser that kept the one of an
// earlier visit would draw old figures with this page's words.
const newest = (url) => fetch(url, { cache: "no-cache" });
const tip = document.getElementById("tip");

function el(name, attrs, parent, text) {
  const e = document.createElementNS(SVG, name);
  for (const [k, v] of Object.entries(attrs || {})) e.setAttribute(k, v);
  if (text !== undefined) e.textContent = text;
  if (parent) parent.appendChild(e);
  return e;
}

const color = (lang) => `var(--s-${lang.replace("#", "Sharp")})`;
const geomean = (xs) => Math.exp(xs.reduce((a, x) => a + Math.log(x), 0) / xs.length);
const fmtRatio = (r) => (r < 10 ? r.toFixed(2) : r < 100 ? r.toFixed(1) : r.toFixed(0)) + "×";
// How Dovy does beside a language that takes `r` times what it takes, in
// plain words: 1.07 is "7% faster", 0.93 is "8% slower", 2.5 is "2.5× faster".
function inWords(r, metric) {
  const better = r >= 1, factor = better ? r : 1 / r;
  const more = Math.round((factor - 1) * 100);
  if (metric === "mib") {
    const less = Math.round((1 - 1 / factor) * 100);
    if (!(better ? less : more)) return "same memory";
    return better ? (less > 99 ? "over 99" : less) + "% less memory" : factor < 2 ? more + "% more memory" : fmtRatio(factor) + " the memory";
  }
  if (!more) return metric === "build" ? "same build time" : "same speed";
  return (factor < 2 ? more + "%" : fmtRatio(factor)) + (better ? " faster" : " slower");
}
// The same, naming the language: "7% faster than C", "same speed as C".
function against(r, metric, lang) {
  const words = inWords(r, metric);
  return words + (words.startsWith("same") ? " as " : words.endsWith("the memory") ? " of " : " than ") + lang;
}
const DOES = { seconds: "Dovy is ", mib: "Dovy uses ", build: "Dovy builds " };
const sentence = (r, metric, lang) => {
  const words = against(r, metric, lang);
  return (words.startsWith("same") ? "Dovy has the " : DOES[metric]) + words;
};
// What Dovy is on the programs it does better and worse on, and the three
// counts together: in an average, a few large wins can hide the others.
const TALLY = {
  seconds: ["faster", "Dovy faster · same · slower", "slower"],
  mib: ["less", "Dovy uses less · same · more", "more"],
  build: ["faster", "Dovy builds faster · same · slower", "slower"],
};
const inPlainWords = () => state.read === "words";
const shownAs = (r, metric) => (inPlainWords() ? inWords(r, metric) : fmtRatio(r));
// Under another language's figure, say who is faster: "Dovy 7% faster".
const named = (text) => (inPlainWords() && !text.startsWith("same") ? "Dovy " : "") + text;
const fmtValue = (v, metric) => metric !== "mib"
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
  // The figures under the axis, from 1× outwards, where there is room.
  const named = new Set([1]);
  for (const side of [ax.ticks.filter((t) => t > 1), ax.ticks.filter((t) => t < 1).reverse()]) {
    let last = ax.scale(1);
    for (const t of side) if (Math.abs(ax.scale(t) - last) >= 36) { named.add(t); last = ax.scale(t); }
  }
  for (const t of ax.ticks) {
    const x = ax.scale(t);
    if (t !== 1) el("line", { x1: x, x2: x, y1: top, y2: bottom, class: "grid" }, svg);
    if (named.has(t)) el("text", { x, y: bottom + 16, "text-anchor": "middle", class: "tick" }, svg, inPlainWords() ? (t === 1 ? "same" : tickText(t < 1 ? 1 / t : t)) : tickText(t));
  }
  const one = ax.scale(1);
  el("text", { x: one - 6, y: bottom + 33, "text-anchor": "end", class: "tick" }, svg, "← " + words[0]);
  el("text", { x: one + 6, y: bottom + 33, class: "tick" }, svg, words[1] + " →");
  el("text", { x: one, y: top - 8, "text-anchor": "middle", class: "value", "font-weight": 600 }, svg, inPlainWords() ? "Dovy" : "Dovy = 1×");
  return () => el("line", { x1: one, x2: one, y1: top, y2: bottom, class: "base" }, svg);
}

function sideLabels(metric) {
  if (inPlainWords()) return metric === "seconds" ? ["Dovy is slower", "Dovy is faster"]
    : metric === "build" ? ["Dovy builds slower", "Dovy builds faster"] : ["Dovy uses more", "Dovy uses less"];
  return metric === "seconds" ? ["faster than Dovy", "slower than Dovy"]
    : metric === "build" ? ["builds faster", "builds slower"] : ["less memory", "more memory"];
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
  "regex": "Builds a long text of addresses, dates and words, then finds every match of three regular expressions with their groups. C uses the POSIX expressions of its library; Rust has none in its standard library, so it is left out.",
  "fannkuch": "Goes through every ordering of ten numbers and flips prefixes of each: tight loops over small arrays (a classic from the Benchmarks Game).",
  "stencil": "Averages each cell of a grid with its four neighbours, twenty times over: the grid is a list of rows, read and written through two indices, as code that keeps a table as a list of lists does.",
  "matmul": "Multiplies two matrices kept row by row in flat lists: loops whose indices are computed from two variables, as numeric code writes them.",
  "append": "Grows one text piece by piece, two million times, with += where the language makes that fast and with its string builder elsewhere: what building a report or a page costs.",
  "interpreter": "A whole small program: writes a script of 130 statements, cuts it into tokens, parses it into a tree and runs the tree. Text, maps, objects and calls resolved as the program runs.",
  "raytracer": "A whole small program: draws ten spheres with a light, shadows and mirrors, four rays a point. Small vectors by value, floats and calls through objects.",
  "logs": "A whole small program: writes a web server's log, then reads it as a report does. Splits lines, sums per route in a map, sorts latencies for the median and the 99th percentile.",
  "json": "A whole program: writes 100,000 records as JSON by hand (strings with escapes, arrays, nested objects, nulls), parses the text back with a recursive-descent parser and walks the result.",
  "graph": "A whole program: shortest paths by Dijkstra from four sources over a generated graph of 300,000 nodes, with each language's priority queue.",
  "tasks": "A whole program: half a million lightweight tasks (goroutines, virtual threads, coroutines, fibers or async tasks) each send a result on a bounded channel to one receiver. C, Rust and Zig use one thread per core.",
  "mapreduce": "A whole program: four OS threads each test their quarter of two million numbers for primality and count primes per bucket in a hash map of their own; the maps are merged and sorted. PHP has no threads and runs the four ranges in turn.",
  "inventory": "A whole program: an order book over the standard collections. Three million orders look products up by name in a map, sell or reject, take products off the shelf and put them back, and fill per-customer lists and a set of pairs; then a sort and a median.",
  "fft": "A fast Fourier transform of 262,144 complex numbers: butterflies over floating-point arrays.",
  "montecarlo": "Estimates pi from ten million pseudo-random points: a tight loop of integer arithmetic and floats.",
  "levenshtein": "The edit distance of every pair of 600 words, by the two-row algorithm: nested loops over bytes.",
  "knucleotide": "Counts the k-mers of a DNA sequence for several k in hash maps and finds the most frequent.",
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

// A bar to the left of the 1× line has its figure to the right of the line,
// away from the names.
function drawOverall() {
  const { data, metric } = state;
  const rows = [];
  for (const lang of charted()) {
    const rs = programs().map((b) => ratio(b, lang, metric)).filter((r) => r);
    if (rs.length && rs.length >= COVERAGE * programs().length) {
      // Two figures within 2% of each other are level: runs differ by as much.
      const won = rs.filter((r) => r > 1.02).length, lost = rs.filter((r) => r < 0.98).length;
      rows.push({ lang, r: geomean(rs), n: rs.length, tally: [won, rs.length - won - lost, lost] });
    }
  }
  rows.sort((a, b) => a.r - b.r);
  const width = Math.max(chart.clientWidth, 320);
  const narrow = width < 560;
  // Room for the count of programs on the right.
  const wide = width >= 860, count = wide ? 170 : 0;
  const left = narrow ? 104 : 220, right = count + (inPlainWords() ? (narrow ? (metric === "mib" ? 192 : 168) : 232) : 64), top = 30, rowH = 36, barH = 16;
  const bottom = top + rowH * rows.length;
  const svg = frame(width, bottom + 46);
  const ax = axis(rows.map((r) => r.r), left, width - right);
  const base = drawAxis(svg, ax, top, bottom, sideLabels(metric));
  const [better, tallied, worse] = TALLY[metric];
  if (wide) el("text", { x: width, y: top - 8, "text-anchor": "end", class: "sublabel" }, svg, `programs: ${better} · same · ${worse}`);
  rows.forEach((row, i) => {
    const y = top + i * rowH + (rowH - barH) / 2;
    const cy = y + barH / 2 + 4;
    el("text", { x: 0, y: cy, class: "label" }, svg, row.lang);
    if (!narrow) el("text", { x: 92, y: cy, class: "sublabel" }, svg, version(row.lang));
    if (wide) el("text", { x: width, y: cy, "text-anchor": "end", class: "sublabel" }, svg, row.tally.join(" · "));
    const x1 = ax.scale(1), x = ax.scale(row.r);
    const mark = bar(svg, x1, x, y, barH, row.lang);
    el("text", { x: Math.max(x, x1) + 6, y: cy, class: "value" }, svg, inPlainWords() ? (narrow ? against : sentence)(row.r, metric, row.lang) : fmtRatio(row.r));
    const hit = el("rect", { x: 0, y: top + i * rowH, width, height: rowH, class: "hit" }, svg);
    hover(hit, mark, () => {
      return `<b>${row.lang} <span style="font-weight:400;color:var(--ink-2)">${version(row.lang)}</span></b>
        <div class="row"><span>Geometric mean vs Dovy</span><span>${fmtRatio(row.r)}</span></div>
        <div class="row"><span>In words</span><span>${sentence(row.r, metric, row.lang)}</span></div>
        <div class="row"><span>Programs</span><span>${row.n}</span></div>
        <div class="row"><span>${tallied}</span><span>${row.tally.join(" · ")}</span></div>`;
    });
  });
  base();
}

function drawPerBench() {
  const { data, metric } = state;
  const langs = charted().filter((l) => state.shown.has(l));
  const width = Math.max(chart.clientWidth, 320);
  const narrow = width < 560;
  const left = narrow ? 96 : 170, right = inPlainWords() ? (metric === "mib" ? 192 : 172) : 60, top = 30, barH = 11, gap = 3, groupGap = 18;
  const groupH = Math.max(langs.length, 1) * (barH + gap) - gap;
  const benches = programs();
  const bottom = top + benches.length * (groupH + groupGap) - groupGap;
  const svg = frame(width, bottom + 46);
  const all = [];
  benches.forEach((b) => langs.forEach((l) => { const r = ratio(b, l, metric); if (r) all.push(r); }));
  const ax = axis(all, left, width - right);
  const base = drawAxis(svg, ax, top, bottom, sideLabels(metric));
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
      el("text", { x: Math.max(x, x1) + 5, y: y + barH - 1, class: "value" }, svg, inPlainWords() ? against(r, metric, lang) : fmtRatio(r));
      const hit = el("rect", { x: left - 4, y: y - gap / 2, width: width - left + 4, height: barH + gap, class: "hit" }, svg);
      hover(hit, mark, () => `<b>${b.name}: ${lang} <span style="font-weight:400;color:var(--ink-2)">${version(lang)}</span></b>
        <div class="row"><span>${lang}</span><span>${fmtValue(by[lang][metric], metric)}</span></div>
        <div class="row"><span>Dovy</span><span>${fmtValue(by.Dovy[metric], metric)}</span></div>
        <div class="row"><span>Relative to Dovy</span><span>${fmtRatio(r)}</span></div>
        <div class="row"><span>In words</span><span>${sentence(r, metric, lang)}</span></div>`);
    });
  });
  base();
}

function drawTable() {
  const { data, metric } = state;
  tip.hidden = true;
  const head = ["Program", "Dovy"].concat(charted());
  let html = `<div class="table-wrap"><table class="data"><thead><tr>${head.map((h) =>
    `<th scope="col">${h}${h !== "Program" ? `<br><span style="font-weight:400">${version(h)}</span>` : ""}</th>`).join("")}</tr></thead><tbody>`;
  for (const b of programs()) {
    const by = results(b);
    html += `<tr><th scope="row" style="text-align:left"><span class="hinted" tabindex="0" data-hint="${b.name}">${b.name}</span> <span style="color:var(--ink-2);font-weight:400">(${b.size})</span></th>`;
    for (const l of ["Dovy"].concat(charted())) {
      const r = by[l];
      if (!r || !r[metric]) { html += `<td>${r && r.note ? "✗" : ""}</td>`; continue; }
      const rel = l === "Dovy" ? "" : ` <span style="color:var(--ink-2)">(${named(shownAs(ratio(b, l, metric), metric))})</span>`;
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
  const what = { seconds: "Time", mib: "Peak memory", build: "Build time" }[state.metric];
  const group = { all: "all programs", apps: "the app-shaped programs", kernels: "the kernels" }[state.group];
  const titles = {
    overall: inPlainWords() ? `${{ seconds: "How fast Dovy is", mib: "How much memory Dovy uses", build: "How fast Dovy builds" }[state.metric]} beside each language, on average over ${group}`
      : `${what} relative to Dovy, geometric mean of ${group}`,
    bench: inPlainWords() ? `${{ seconds: "How fast Dovy is", mib: "How much memory Dovy uses", build: "How fast Dovy builds" }[state.metric]} beside each language, per program`
      : `${what} relative to Dovy, per program`,
    table: { seconds: `Wall time, ${state.data.figure === "median" ? "median" : "best"} run`, mib: "Peak resident memory of one run", build: "Time to build the program" }[state.metric],
  };
  document.getElementById("chart-title").textContent = titles[state.view];
  // Text of this page's own, so it can carry emphasis.
  const note = state.metric === "build"
    ? "<strong>Dovy's figures are those of today's compiler, which is written in Rust; the compiler written in Dovy itself is meant to build faster.</strong> "
    : "";
  document.getElementById("chart-sub").innerHTML = note + (state.view === "table"
    ? (inPlainWords() ? "In brackets: how Dovy does beside that language." : "In brackets: relative to Dovy. Above 1× took longer or used more.")
    : "");
  remember();
  document.getElementById("chips").style.display = state.view === "bench" ? "" : "none";
  document.querySelectorAll("#chips .chip").forEach((b) => {
    const off = state.metric === "build" && INTERPRETED.has(b.dataset.lang);
    b.disabled = off;
    b.style.opacity = off ? "0.35" : "";
    b.title = off ? "No build: an interpreter's start is not a build time" : "";
  });
  if (state.view === "overall") drawOverall();
  else if (state.view === "bench") drawPerBench();
  else drawTable();
}

// The chart's choices go in the page's address, so a refresh or a link
// opens the same chart.
function remember() {
  const q = new URLSearchParams(location.search);
  q.set("view", state.view);
  q.set("metric", state.metric);
  q.set("read", state.read);
  q.set("group", state.group);
  q.set("langs", LANGS.filter((l) => state.shown.has(l)).join(","));
  if (state.machine) q.set("machine", state.machine);
  history.replaceState(null, "", location.pathname + "?" + q.toString().replace(/%2C/g, ",") + location.hash);
}

// The run shown: its programs written in only one other language (C) are
// left out, since means over unlike sets of programs would not compare.
function show(data) {
  data.benchmarks = data.benchmarks.filter((b) => b.results.length >= 4);
  state.data = data;
  const date = new Date(data.date + "T12:00:00Z").toLocaleDateString("en-GB", { day: "numeric", month: "long", year: "numeric" });
  const figure = data.figure === "median" ? "median" : "best";
  document.getElementById("meta").textContent =
    `Measured on ${date} on ${data.machine}. Wall time including start-up, ${figure} of ${data.runs} runs after a warm-up. The versions are those installed on the machine of the run:`;
  document.getElementById("versions").innerHTML = ["Dovy"].concat(LANGS).filter((l) => data.versions[l])
    .map((l) => `<span><b>${l}</b> ${data.versions[l].version} <span title="build">· ${data.versions[l].build}</span></span>`).join("");
  document.querySelectorAll("#chips .chip").forEach((b) => { b.hidden = !data.versions[b.dataset.lang]; });
  draw();
}

// One button a machine, when deploy.sh published runs of more than one.
function machines(list) {
  if (!Array.isArray(list) || list.length < 2) return;
  const seg = document.getElementById("machines");
  const q = new URLSearchParams(location.search);
  const pick = (m, b) => newest("data/" + m.file).then((r) => r.json()).then((d) => {
    state.machine = m.id;
    seg.querySelectorAll("button").forEach((o) => o.setAttribute("aria-pressed", String(o === b)));
    show(d);
  });
  for (const m of list) {
    const b = document.createElement("button");
    b.type = "button";
    b.textContent = m.label;
    b.setAttribute("aria-pressed", "false");
    b.addEventListener("click", () => pick(m, b));
    seg.appendChild(b);
    if (m.id === (q.get("machine") || list[0].id)) pick(m, b);
  }
  seg.hidden = false;
}

function setup(data) {
  // `?view=bench&metric=mib` opens the charts on another view, for links.
  const q = new URLSearchParams(location.search);
  if (["overall", "bench", "table"].includes(q.get("view"))) state.view = q.get("view");
  if (["seconds", "mib", "build"].includes(q.get("metric"))) state.metric = q.get("metric");
  if (["words", "ratio"].includes(q.get("read"))) state.read = q.get("read");
  if (q.get("langs") !== null) state.shown = new Set(q.get("langs").split(",").filter((l) => LANGS.includes(l)));
  if (["all", "apps", "kernels"].includes(q.get("group"))) state.group = q.get("group");
  document.querySelectorAll("[data-group]").forEach((o) => o.setAttribute("aria-pressed", String(o.dataset.group === state.group)));
  document.querySelectorAll("[data-view]").forEach((o) => o.setAttribute("aria-pressed", String(o.dataset.view === state.view)));
  document.querySelectorAll("[data-metric]").forEach((o) => o.setAttribute("aria-pressed", String(o.dataset.metric === state.metric)));
  document.querySelectorAll("[data-read]").forEach((o) => o.setAttribute("aria-pressed", String(o.dataset.read === state.read)));
  const chips = document.getElementById("chips");
  for (const lang of LANGS) {
    const b = document.createElement("button");
    b.type = "button";
    b.className = "chip";
    b.dataset.lang = lang;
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
  document.querySelectorAll("[data-group]").forEach((b) => b.addEventListener("click", () => {
    state.group = b.dataset.group;
    document.querySelectorAll("[data-group]").forEach((o) => o.setAttribute("aria-pressed", String(o === b)));
    draw();
  }));
  document.querySelectorAll("[data-view]").forEach((b) => b.addEventListener("click", () => {
    state.view = b.dataset.view;
    document.querySelectorAll("[data-view]").forEach((o) => o.setAttribute("aria-pressed", String(o === b)));
    draw();
  }));
  document.querySelectorAll("[data-read]").forEach((b) => b.addEventListener("click", () => {
    state.read = b.dataset.read;
    document.querySelectorAll("[data-read]").forEach((o) => o.setAttribute("aria-pressed", String(o === b)));
    draw();
  }));
  show(data);
  newest("data/machines.json").then((r) => r.json()).then(machines).catch(() => {});
  let pending = 0;
  window.addEventListener("resize", () => {
    cancelAnimationFrame(pending);
    pending = requestAnimationFrame(draw);
  });
}

if (chart) newest("data/bench.json")
  .then((r) => r.json())
  .then(setup)
  .catch(() => { document.getElementById("meta").textContent = "The benchmark results could not be loaded."; });

// The data science libraries of the AI phase: closed for a first visit,
// then as the visitor last left them.
(() => {
  const libs = document.querySelector(".ph-libs");
  if (!libs) return;
  const key = "dovy.ph-libs.open";
  try {
    if (localStorage.getItem(key) === "1") libs.open = true;
    libs.addEventListener("toggle", () => localStorage.setItem(key, libs.open ? "1" : "0"));
  } catch (e) { /* storage blocked: keep the default */ }
})();

// Share the canonical page anchor without the visitor's benchmark settings.
{
  const share = document.getElementById("share-short");
  let reset;
  if (share) share.addEventListener("click", async (event) => {
    if (event.ctrlKey || event.metaKey || event.shiftKey || event.altKey) return;
    event.preventDefault();
    try {
      await navigator.clipboard.writeText(share.href);
      share.textContent = "Link copied";
      clearTimeout(reset);
      reset = setTimeout(() => { share.textContent = "Share link"; }, 2200);
    } catch {
      window.prompt("Copy the video page link", share.href);
    }
  });
}

// Home presentation video: full screen button and share links.
document.querySelectorAll("[data-fullscreen]").forEach((button) => {
  button.addEventListener("click", () => {
    const video = document.querySelector(`#${button.dataset.fullscreen} video`);
    if (!video) return;
    const enter = video.requestFullscreen || video.webkitRequestFullscreen || video.webkitEnterFullscreen;
    if (enter) { const r = enter.call(video); if (r && r.catch) r.catch(() => {}); }
    video.play().catch(() => {});
  });
});
document.querySelectorAll(".share-link").forEach((link) => {
  let reset;
  link.addEventListener("click", async (event) => {
    if (event.ctrlKey || event.metaKey || event.shiftKey || event.altKey) return;
    event.preventDefault();
    if (navigator.share) {
      try { await navigator.share({ title: link.dataset.shareTitle || document.title, url: link.href }); return; }
      catch (e) { if (e && e.name === "AbortError") return; }
    }
    try {
      await navigator.clipboard.writeText(link.href);
      link.textContent = "Link copied";
      clearTimeout(reset);
      reset = setTimeout(() => { link.textContent = link.dataset.label || "Share"; }, 2200);
    } catch {
      window.prompt("Copy the video link", link.href);
    }
  });
});

