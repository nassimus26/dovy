// The scenes of the Dovy-Flow video. draw(t, A, len): t seconds, A.name = [start, end] of each spoken line.
let clips = 0
const H = (t, s, c = C.ink) => { const k = io((t - 0.05) / 0.75), w = 1500 * k; return `<clipPath id="ht"><rect x="90" y="150" width="${r1(w)}" height="100"/></clipPath><g clip-path="url(#ht)">` + T(0, (1 - out3((t - 0.05) / 0.7)) * 26, 1, tx(110, 222, s, { s: 60, w: 700, c, raw: 1 })) + "</g>" }
const em = (s, c = C.teal) => `<tspan fill="${c}">${esc(s)}</tspan>`
const bob = (t, k, a = 6) => Math.sin(t * 1.3 + k * 1.9) * a
const at = (p, q, k, bend = 0.5) => { const h = Math.abs(q[0] - p[0]) > Math.abs(q[1] - p[1]) * 0.4, a = h ? [mix(p[0], q[0], bend), p[1]] : [p[0], mix(p[1], q[1], bend)], b = h ? [mix(p[0], q[0], 1 - bend), q[1]] : [q[0], mix(p[1], q[1], 1 - bend)], u = 1 - k
  return [0, 1].map(i => u ** 3 * p[i] + 3 * u * u * k * a[i] + 3 * u * k * k * b[i] + k ** 3 * q[i]) }
const wire = (p, q, o = {}) => { let d = ""; const n = 24, m = o.k ?? 1; if (m <= 0) return ""; for (let i = 0; i <= n; i++) { const [x, y] = at(p, q, i / n * m); d += `${i ? "L" : "M"}${r1(x)} ${r1(y)}` } return path(d, { c: o.c || C.line, w: o.w || 3, d: o.d }) }
// Dots that travel along a wire, `n` at once.
const flow = (p, q, t, c, o = {}) => { let r = ""; const n = o.n || 3; for (let i = 0; i < n; i++) { const k = ((t * (o.v || 0.45) + i / n) % 1 + 1) % 1, [x, y] = at(p, q, k); r += `<circle cx="${r1(x)}" cy="${r1(y)}" r="${o.r || 6}" fill="${c}" opacity="${(Math.min(k, 1 - k) * 6 > 1 ? 1 : Math.min(k, 1 - k) * 6).toFixed(2)}"/>` } return r }
const drum = (x, y, w, h, c, o = {}) => { const e = w * 0.16; return `<path d="M${r1(x - w / 2)} ${r1(y - h / 2)}V${r1(y + h / 2)}A${w / 2} ${e} 0 0 0 ${r1(x + w / 2)} ${r1(y + h / 2)}V${r1(y - h / 2)}" fill="${o.f || C.card}" stroke="${c}" stroke-width="3"/><ellipse cx="${r1(x)}" cy="${r1(y - h / 2)}" rx="${w / 2}" ry="${e}" fill="${o.top || C.card2}" stroke="${c}" stroke-width="3"/>` }
const shoe = (x, y, s, c, o = 1) => `<g transform="translate(${r1(x)} ${r1(y)}) scale(${s})" opacity="${o}"><path d="M-62 -26c10 8 26 8 34 -4l10 -8c14 22 34 30 62 34c16 3 22 12 20 26H-66c-6 -14 -4 -32 4 -48Z" fill="${c}"/><path d="M-68 22H66c2 12 -2 16 -10 16H-58c-8 0 -10 -8 -10 -16Z" fill="#F4FAFF"/><path d="M-14 -30l12 14M-2 -34l14 14M-26 10c26 6 46 2 60 -12" stroke="#fff" stroke-width="5" fill="none" stroke-linecap="round" opacity="0.85"/></g>`
const pin = (x, y, c, k = 1) => T(x, y, Math.max(0.01, k), `<path d="M0 0C-20 -24 -27 -34 -27 -48a27 27 0 0 1 54 0C27 -34 20 -24 0 0Z" fill="${c}"/><circle cy="-48" r="10" fill="#071222"/>`)
const person = (x, y, c, n) => `<circle cx="${x}" cy="${y - 18}" r="24" fill="${c}"/><path d="M${x - 44} ${y + 58}c0 -34 18 -50 44 -50s44 16 44 50Z" fill="${c}"/>` + tx(x, y + 100, n, { s: 32, w: 700, a: "middle" })
const lock = (x, y, s, c, open = 0) => `<g transform="translate(${r1(x)} ${r1(y)}) scale(${s})"><path d="M-14 -4V-16a14 14 0 0 1 28 0V${r1(-4 - open * 10)}" fill="none" stroke="${c}" stroke-width="6" stroke-linecap="round"/><rect x="-22" y="-4" width="44" height="34" rx="7" fill="${c}"/><circle cy="11" r="5" fill="#071222"/></g>`
const server = (x, y, w, h, c, o = {}) => rect(x - w / 2, y - h / 2, w, h, { c, sw: 3, r: 20, f: o.f }) + [0, 1].map(i => `<circle cx="${r1(x - w / 2 + 26 + i * 20)}" cy="${r1(y - h / 2 + 26)}" r="5.5" fill="${o.dead ? C.dim : i ? C.teal : C.ok}" opacity="${o.dead ? 1 : (0.55 + 0.45 * Math.sin(o.t * 5 + i * 2 + x)).toFixed(2)}"/>`).join("")
const count = (n, k) => Math.round(n * out3(k)).toLocaleString("en-US")
const L = M.msg.c, DBC = C.teal
const win1 = (t, a, b, d = 0.35) => io((t - a) / 0.3) * (1 - io((t - b) / d))
const shake = (t, a) => t > a && t < a + 0.45 ? Math.sin(t * 70) * 6 : 0
// A message: its number, and what it says.
const slip = (x, y, n, s, c, o = 1, k = 1, w = 118) => T(x, y, Math.max(0.01, k), O(o, rect(-w / 2, -32, w, 64, { r: 13, c, sw: 2.5, f: mixc("#0A1626", c, 0.16) }) + tx(0, -3, s, { s: 22, w: 700, a: "middle", c }) + tx(0, 20, "#" + n, { s: 17, m: 1, a: "middle", c: C.mut })))
// A label that sits on a border.
const tag = (x, y, s, c, o = {}) => { const fs = o.s || 22, w = s.length * fs * 0.6 + 34; return `<rect x="${r1(o.a == "middle" ? x - w / 2 : o.a == "end" ? x - w : x)}" y="${r1(y)}" width="${r1(w)}" height="${r1(fs * 1.75)}" rx="${r1(fs * 0.875)}" fill="#0A1626"/>` + pill(x, y, s, c, o) }
const KIND = [["order", DBC], ["paid", C.ok], ["sent", "#FF9A7A"]]
// The services that read: name, colour, height.
const WHO = [["billing", "#30D0E4"], ["shipping", "#B79CFF"], ["emails", "#F5C451"]]
const cardS = (x, y, w, n, c, o = {}) => T(x + (o.dx || 0), y, 1, glow(0, 0, 170, o.gc || c, (o.g ?? 0.25)) + rect(-w / 2, -46, w, 92, { r: 22, c, sw: 3, f: "#0A1828" }) + tx(-w / 2 + 28, 11, n, { s: 31, w: 700 }))

// The states of a step, in the colours of Dovy-Flow's own pages.
const RUN = "#4BA3F7", ASK = "#F6935F", F = "#F6935F"
const ST = { wait: ["waiting", "#64748B"], run: ["running", RUN], ask: ["asking", ASK], ok: ["succeeded", C.ok], bad: ["failed", C.red], lost: ["?", C.red] }
// A step: its name, its state, and a bar that runs while it works. `k` is how far it is (0 to 1).
const step = (x, y, w, name, s, t, o = {}) => { const [word, c0] = ST[s], c = o.c || c0, h = o.h || 104, on = s == "run" ? 1 : 0
  return T(x + (o.dx || 0), y, o.z || 1, glow(0, 0, w * 0.62, c, s == "wait" ? 0.06 : 0.2 + 0.18 * on * (1 + Math.sin(t * 5)) / 2) + rect(-w / 2, -h / 2, w, h, { r: 18, c: s == "wait" ? "#2A3D55" : c, sw: 2.5, f: mixc("#0A1626", c, s == "wait" ? 0.02 : 0.08) }) + `<rect x="${-w / 2 + 14}" y="${-h / 2 + 18}" width="6" height="${h - 36}" rx="3" fill="${c}"/>`
    + tx(-w / 2 + 38, -4, name, { s: o.s || 32, w: 700, c: s == "wait" ? "#A9BCD2" : C.ink }) + tx(-w / 2 + 38, h < 100 ? 24 : 28, o.word || word, { s: 22, c }) + (on && o.k != null ? `<rect x="${-w / 2 + 38}" y="${h / 2 - (h < 100 ? 8 : 12)}" width="${w - 62}" height="4" rx="2" fill="#17293F"/><rect x="${-w / 2 + 38}" y="${h / 2 - (h < 100 ? 8 : 12)}" width="${r1((w - 62) * clamp(o.k))}" height="4" rx="2" fill="${c}"/>` : "")
    + (s == "ok" ? T(w / 2 - 44, 0, o.pop ?? 1, check(-13, 1, c, 1, 0.95)) : s == "bad" ? cross(w / 2 - 50, -9, c, 1) : s == "run" ? `<g transform="translate(${w / 2 - 42} 0) rotate(${r1(t * 300 % 360)})"><path d="M0 -13A13 13 0 1 1 -13 0" fill="none" stroke="${c}" stroke-width="4.5" stroke-linecap="round"/></g>` : "") + (o.extra || "")) }
// The state of a step that starts at a and ends at b.
const sta = (t, a, b) => t < a ? "wait" : t < b ? "run" : "ok"
const link = (p, q, k, t) => wire(p, q, { c: k > 0 ? mixc("#2A3D55", C.ok, k) : "#2A3D55", w: 4 }) + (k > 0 && k < 1 ? flow(p, q, t, C.ok, { n: 2, v: 0.9 }) : "")
const clock = (x, y, r, h, m, c) => `<circle cx="${x}" cy="${y}" r="${r}" fill="#0A1626" stroke="${c}" stroke-width="4"/>` + [0, 3, 6, 9].map(i => line(x + Math.sin(i * Math.PI / 6) * r * 0.82, y - Math.cos(i * Math.PI / 6) * r * 0.82, x + Math.sin(i * Math.PI / 6) * r * 0.7, y - Math.cos(i * Math.PI / 6) * r * 0.7, { c: C.mut, w: 3 })).join("") + line(x, y, x + Math.sin((h + m / 60) * Math.PI / 6) * r * 0.45, y - Math.cos((h + m / 60) * Math.PI / 6) * r * 0.45, { c: C.ink, w: 6 }) + line(x, y, x + Math.sin(m * Math.PI / 30) * r * 0.68, y - Math.cos(m * Math.PI / 30) * r * 0.68, { c, w: 4 })
const lights = (x, y, t, c = C.ok, dead = 0) => [0, 1].map(i => `<circle cx="${x + i * 20}" cy="${y}" r="5.5" fill="${dead > 0.5 ? C.dim : i ? C.teal : c}" opacity="${dead > 0.5 ? 1 : (0.55 + 0.45 * Math.sin(t * 5 + i * 2 + x)).toFixed(2)}"/>`).join("")
const paper = (x, y, k, c, s) => T(x, y, Math.max(0.01, k), `<path d="M-34 -44H16L36 -24V44H-34Z" fill="#0C1A2C" stroke="${c}" stroke-width="3" stroke-linejoin="round"/><path d="M16 -44V-24H36" fill="none" stroke="${c}" stroke-width="3"/>` + tx(1, 14, s, { s: 22, w: 700, a: "middle", c, m: 1 }))
const N = (l, k) => l[0] + (l[1] - l[0]) * k

const SCENES = {
 night: { label: "THE PROBLEM", tint: C.red, cap: [["work", "Every night, a program adds up the sales of the day.\nIt downloads them, adds them up, and sends a report."], ["dies", "One night, the machine dies in the middle."], ["what", "Which steps were done? Which ones must run again?\nIn the morning, nobody knows."]],
  draw(t, A) {
   const w = A.work, d = A.dies, q = A.what, NM = ["download", "add up", "report"], X = [450, 960, 1470], Y = 590, second = t > d[0] - 0.3
   const a = second ? [d[0] - 0.1, d[0] + 0.75, 99] : [N(w, .52), N(w, .66), N(w, .82)], b = second ? [d[0] + 0.6, 99, 99] : [N(w, .64), N(w, .8), N(w, .97)]
   const die = N(d, .62), dead = io((t - die) / 0.18), flick = t > die && t < die + 0.5 && Math.sin(t * 60) > 0 ? 0.35 : 1, ask = q[0] + 0.05, morn = io((t - N(q, .62)) / 0.9)
   let r = H(t, `One program, ${em("every night.", dead > 0.5 ? C.red : C.teal)}`)
   const hr = morn > 0 ? 3 + 5 * morn : 3, mi = second ? (morn > 0 ? (morn * 300) % 60 : 0) : clamp((t - 0.6) / 5) * 12
   r += G(t, 0.2, clock(1620, 296, 62, hr, mi, morn > 0.5 ? C.warn : "#7CB8FF") + tx(1535, 306, morn > 0.5 ? "8:00" : "3:00", { s: 42, w: 700, a: "end", c: morn > 0.5 ? C.warn : "#A9C9F5" }) + (morn > 0.5 ? O(morn, `<circle cx="1745" cy="296" r="20" fill="${C.warn}"/>` + [0, 1, 2, 3, 4, 5, 6, 7].map(i => { const g = i * Math.PI / 4 + t * 0.3; return line(1745 + Math.cos(g) * 29, 296 + Math.sin(g) * 29, 1745 + Math.cos(g) * 39, 296 + Math.sin(g) * 39, { c: C.warn, w: 4 }) }).join("")) : `<path d="M1755 268a30 30 0 1 0 12 48a26 26 0 0 1 -12 -48Z" fill="#A9C9F5"/>`))
   r += G(t, 0.3, T(shake(t, die), 0, 1, O(flick, rect(170, 410, 1580, 360, { r: 34, c: dead > 0.5 ? C.red : "#46627E", sw: 4, f: dead > 0.5 ? "#150C13" : "#0B182A" }) + lights(212, 452, t, C.ok, dead) + tx(270, 461, "the machine", { s: 27, w: 700, c: dead > 0.5 ? C.mut : C.ink }) + O(dead, pill(470, 434, "stopped", C.red, { s: 24 })))))
   const l = i => second ? (i == 0 ? io((t - b[0]) / 0.3) : 0) : io((t - b[i]) / 0.3)
   r += O(1 - dead * 0.6, G(t, 0.5, [0, 1].map(i => link([X[i] + 190, Y], [X[i + 1] - 190, Y], l(i), t)).join("")))
   NM.forEach((n, i) => { const s = dead > 0.5 ? "lost" : sta(t, a[i], b[i]), swap = second ? io((t - d[0] + 0.3) / 0.3) : 1; r += O(swap, G(t, 0.45 + i * 0.12, step(X[i], Y, 380, n, s, t, { k: (t - a[i]) / (b[i] - a[i] > 50 ? 2 : b[i] - a[i]), word: dead > 0.5 ? "no trace" : undefined, dx: shake(t, die) }))) })
   if (dead > 0) X.forEach((x, i) => { const k = back((t - ask - [0.1, 0.55, 1.0][i]) / 0.5); if (k > 0) r += T(x + 128, Y - 82 + bob(t, i, 7), k, `<circle r="42" fill="#2A0F16" stroke="${C.red}" stroke-width="4"/>` + tx(0, 19, "?", { s: 54, w: 800, a: "middle", c: C.red })) })
   r += O(win1(t, b[2], d[0] - 0.35), pill(960, 806, "the report is sent", C.ok, { a: "middle", s: 27 }))
   ;[["done?", .16], ["run again?", .42], ["sent twice?", .5]].forEach(([s, f], i) => { r += G(t, N(q, f), pill(X[i], 806, s, C.red, { a: "middle", s: 27 })) })
   return r } },

 usual: { label: "THE USUAL ANSWER", tint: "#7CB8FF", cap: [["more", "So teams install a workflow platform. A scheduler, an executor,\nworkers, and a web server, all running beside your program."], ["cost", "It works. But now, you must keep the platform running too."]],
  draw(t, A) {
   const m = A.more, c = A.cost, P = [["scheduler", "decides what runs", .37], ["executor", "sends the steps out", .48], ["workers", "run them", .57], ["web server", "shows them", .66]], XY = [[1010, 420], [1500, 420], [1010, 690], [1500, 690]], bad = N(c, .45), W = "#7CB8FF"
   let r = H(t, `The usual answer: ${em("a platform beside it.", W)}`)
   XY.forEach(([x, y], i) => { const k = io((t - N(m, P[i][2])) / 0.5); if (k > 0) r += wire([540, 555], [x - (i % 2 ? 215 : 215), y], { c: "#2B4B70", w: 4, k: i % 2 ? 0 : k }) + (i % 2 ? line(1225, y, 1285, y, { c: "#2B4B70", w: 4, k }) : "") })
   r += O(io((t - N(m, .5)) / 0.5), line(1010, 488, 1010, 622, { c: "#2B4B70", w: 4 }) + line(1500, 488, 1500, 622, { c: "#2B4B70", w: 4 }) + (t > bad ? "" : flowL([1010, 488], [1010, 622], t * 1.5, W) + flowL([1500, 622], [1500, 488], t * 1.4 + .3, W)))
   r += G(t, 0.2, glow(330, 555, 300, C.teal, 0.3) + rect(120, 455, 420, 200, { r: 28, c: C.teal, sw: 3.5, f: "#0A1B2A" }) + lights(158, 495, t) + tx(330, 562, "your program", { s: 42, w: 800, a: "middle" }) + tx(330, 606, "the sales of the day", { s: 25, a: "middle", c: C.mut }))
   P.forEach(([n, s, f], i) => { const [x, y] = XY[i], a = N(m, f), k = back((t - a) / 0.55); if (k <= 0) return; const down = i == 0 ? io((t - bad) / 0.2) * (1 - io((t - bad - 1.5) / 0.3)) : i == 2 ? io((t - bad - 0.75) / 0.2) * (1 - io((t - bad - 2.2) / 0.3)) : 0, col = down > 0.5 ? C.red : W
     r += T(x + shake(t, bad + (i == 0 ? 0 : i == 2 ? 0.75 : 99)), y, k, glow(0, 0, 280, col, 0.22 + 0.3 * down) + rect(-215, -68, 430, 136, { r: 24, c: col, sw: 3, f: down > 0.5 ? "#170D14" : "#0B1930" }) + lights(-182, -36, t, C.ok, down) + tx(0, 12, n, { s: 38, w: 800, a: "middle" }) + tx(0, 46, down > 0.5 ? "does not answer" : s, { s: 24, a: "middle", c: down > 0.5 ? C.red : C.mut })) })
   ;["install them", "watch them", "update them"].forEach((s, i) => { r += G(t, N(c, .28) + i * 0.32, pill([700, 1010, 1310][i] + 245, 822, s, F, { a: "middle", s: 28 })) })
   return r } },

 meet: { label: "DOVY-FLOW", tint: F, cap: [["meet", "Meet Dovy-Flow."], ["all", "Your work becomes a graph of steps,\nand each step waits for the ones before it."], ["home", "There is no server to install. It runs inside your own program,\nand keeps its state in your own database."]],
  draw(t, A) {
   const a = A.all, h = A.home, up = io((t - a[0] + 0.35) / 0.8); let r = ""
   for (let i = 0; i < 3; i++) { const k = (t * 0.26 + i / 3) % 1; r += `<ellipse cx="960" cy="520" rx="${r1(200 + k * 760)}" ry="${r1(90 + k * 330)}" fill="none" stroke="${F}" stroke-width="2" opacity="${((1 - k) * 0.28 * (1 - up)).toFixed(3)}"/>` }
   r += glow(960, 500, 520, F, 0.34 * (1 - 0.75 * up) * out3(t / 0.8))
   const big = back((t - A.meet[0] + 0.2) / 0.7); if (up < 1) r += O(1 - up * 1.3, T(960, 520 - 210 * up, Math.max(0.01, big) * mix(1, 0.5, up), tx(0, 40, "Dovy-Flow", { s: 180, w: 800, a: "middle" })))
   if (t < a[0] - 0.4) return r
   r += H(t - a[0] + 0.3, `Dovy-Flow. ${em("Steps that wait for each other.", F)}`)
   const mv = io((t - h[0] + 0.1) / 0.8), z = mix(1, 0.82, mv), Y = mix(560, 470, mv), s0 = a[0] + 0.9
   const S = [["sales", -600, -85, 0, 1.0], ["stock", -600, 85, 0, 1.5], ["total", -200, 0, 1.6, 2.4], ["report", 200, -85, 2.5, 3.4], ["order", 200, 85, 2.5, 3.1], ["mail", 600, 0, 3.5, 4.3]], E = [[0, 2], [1, 2], [2, 3], [2, 4], [3, 5], [4, 5]], cyc = 5.6, u = Math.max(0, t - s0), T0 = u % cyc
   const home = io((t - N(h, .24)) / 0.7)
   let g = E.map(([p, q]) => link([S[p][1] + 150, S[p][2]], [S[q][1] - 150, S[q][2]], T0 > S[p][4] ? clamp((T0 - S[p][4]) / 0.35) * (1 - clamp((T0 - cyc + 0.35) / 0.3)) : 0, t)).join("")
   S.forEach(([n, x, y, b, e], i) => { const s = T0 > cyc - 0.2 ? "wait" : sta(T0, b, e); g += G(t, a[0] - 0.1 + i * 0.12, step(x, y, 300, n, s, t, { k: (T0 - b) / (e - b) })) })
   r += O(home, rect(250, 296, 1420, 350, { r: 36, c: C.teal, sw: 4, f: "#0A1B2A", fo: 0.75 }) + tag(960, 274, "your own program", C.teal, { a: "middle", s: 26 }))
   r += O(io((t - a[0] + 0.15) / 0.4), T(960, Y, z, g))
   r += O(win1(t, h[0], N(h, .3)), pill(960, 700, "no server to install", C.ok, { a: "middle", s: 34 }))
   ;[["PostgreSQL", "#7CB8FF"], ["MySQL", "#F28BC4"], ["SQLite", "#B79CFF"], ["Dovy-DB", C.teal]].forEach(([n, c], i) => { const x = 480 + i * 320, q = N(h, .66) + i * 0.14, k = back((t - q) / 0.5); if (k > 0) r += line(x, 646, x, 738, { c: mixc("#2A3D55", c, 0.6), w: 4, k: io((t - q) / 0.4) }) + T(x, 806, k, glow(0, 0, 150, c, 0.3) + drum(0, 0, 230, 84, c, { f: "#0B1626", top: mixc("#0B1626", c, 0.2) }) + tx(0, 32, n, { s: 29, w: 700, a: "middle" })) })
   r += O(io((t - N(h, .8)) / 0.4), tx(1810, 820, "your own database", { s: 24, a: "end", c: C.mut }))
   return r } },

 code: { label: "CHECKED STEPS", tint: "#82AAFF", cap: [["write", "You write the steps in Dovy. Each one gets the results\nof the steps before it, with their types."], ["typo", "Misspell a step, and it does not compile.\nAnd a flow can never wait for itself."]],
  draw(t, A) {
   const w = A.write, y = A.typo, B = "#82AAFF", ed = y[0] + 0.05, er = N(y, .3), fixd = N(y, .56), loop = N(y, .62)
   const del = clamp((t - ed) / 0.15), last = t > ed && t < fixd ? (del < 1 ? "total" : "totl") : "total"
   const src = `fun sales(): Flow {\n    let flow = Flow("sales", cron = "0 3 * * *")\n\n    let orders = flow.step("orders") { _ -> download() }\n\n    let total = flow.step("total", after = [orders]) { run ->\n        Ok(run.result(orders).sum())\n    }\n    flow.step("mail", after = [${last}]) { run ->\n        mail("\${run.result(total)} euros")\n    }\n    return flow\n}`
   const hot = (a, b) => win1(t, a, b), bad = win1(t, er - 0.1, fixd)
   let r = H(t, `Steps in Dovy, ${em("checked by the compiler.", B)}`)
   r += G(t, 0.25, win(110, 290, 1080, 590, "sales.dovy", code(140, 390, src, { s: 25, lh: 38, w: 1040, n: (t - 0.4) * 130, hl: { 3: [C.teal, hot(N(w, .1), N(w, .45))], 5: [F, hot(N(w, .45), w[1])], 6: [F, hot(N(w, .45), w[1])], 8: [bad > 0.3 ? C.red : B, hot(ed, fixd + 0.6)] } })))
   // the graph, with the types that travel
   const X = 1500, Y = [360, 560, 760], names = ["orders", "total", "mail"], ty = ["List<Int>", "Int"]
   const lk = i => io((t - N(w, .5 + i * .2)) / 0.5)
   ;[0, 1].forEach(i => { const cut = i == 1 ? bad : 0; r += G(t, 0.7, line(X, Y[i] + 52, X, Y[i + 1] - 52, { c: cut > 0.5 ? C.red : mixc("#2A3D55", B, lk(i)), w: 5, d: cut > 0.5 ? "4 12" : "" })) + O(lk(i) * (1 - cut), (lk(i) >= 1 ? flowL([X, Y[i] + 52], [X, Y[i + 1] - 52], t * 1.8 + i * .4, B) : "") + tag(X + 24, (Y[i] + Y[i + 1]) / 2 - 22, ty[i], B, { s: 25 })) })
   names.forEach((n, i) => { r += G(t, 0.5 + i * 0.15, step(X, Y[i], 340, n, i == 2 && bad > 0.5 ? "bad" : t > N(w, .45 + i * .2) ? "ok" : "wait", t, { word: i == 2 && bad > 0.5 ? "which step?" : ["a list of amounts", "the sum", "a text"][i] })) })
   r += O(bad, T(0, (1 - bad) * 20, 1, rect(420, 716, 790, 200, { r: 20, c: C.red, sw: 3, f: "#1A0D14" }) + `<text class="m" x="450" y="764" font-size="26" font-weight="600" fill="${C.red}">error<tspan fill="${C.ink}">: cannot find \`totl\`</tspan></text><text class="m" x="450" y="806" font-size="24" fill="${C.mut}">    flow.step("mail", after = [<tspan fill="${C.ink}">totl</tspan>])</text><text class="m" x="450" y="836" font-size="24" fill="${C.red}">                               ^^^^</text><text class="m" x="450" y="884" font-size="26" font-weight="600" fill="${C.teal}">help<tspan fill="${C.ink}">: did you mean \`total\`?</tspan></text>`))
   // no way back up
   const lp = win1(t, loop + 0.1, 1e9); if (lp > 0) r += O(lp, path(`M${X + 172} ${Y[2]}C1810 ${Y[2]} 1810 ${Y[0]} ${X + 172} ${Y[0]}`, { c: C.red, w: 4, d: "10 12" }) + T(1773, 560, back((t - loop - 0.5) / 0.4), `<circle r="38" fill="#2A0F16" stroke="${C.red}" stroke-width="4"/>` + cross(-11, -11, C.red, 1.22)))
   return r } },

 start: { label: "WHAT STARTS A RUN", tint: C.ok, cap: [["cron", "It runs at three in the morning, or when something happens:\na new file, a new row, a message, or the end of another flow."], ["once", "Each event starts one run, and only one, even after a crash."]],
  draw(t, A) {
   const c = A.cron, o = A.once, K = [["3:00 at night", "a schedule", "#7CB8FF", .08], ["orders.csv", "a new file", C.ok, .5], ["order 1042", "a new row", C.teal, .6], ["payment 77", "a message", L, .69], ["stock", "another flow ended", "#F28BC4", .82]], Y = i => 330 + i * 122, FX = 985, FY = 574
   let r = H(t, `Started by a clock, ${em("or by an event.", C.ok)}`)
   const n = K.filter(k => t > N(c, k[3]) + 0.75).length, again = N(o, .5), crash = N(o, .74), cr = win1(t, crash, crash + 0.8, 0.2), dup = io((t - again) / 0.6)
   K.forEach(([a, b, col, f], i) => { const q = N(c, f), k = io((t - q + 0.1) / 0.4), y = Y(i), go = (t - q - 0.2) / 0.55
     r += G(t, 0.3 + i * 0.08, wire([500, y], [FX - 175, FY], { c: mixc("#22344A", col, k * 0.5), w: 4 }) + rect(110, y - 47, 390, 94, { r: 22, c: mixc("#2A3D55", col, k), sw: 3, f: mixc("#0A1626", col, 0.07 * k) }) + (i == 0 ? clock(162, y, 30, 3, 0, mixc("#4B6280", col, k)) : i == 1 ? T(162, y, 0.7, paper(0, 0, 1, mixc("#4B6280", col, k), "")) : i == 2 ? icon("tables", 162, y, 0.95, mixc("#4B6280", col, k)) : i == 3 ? icon("msg", 162, y, 0.95, mixc("#4B6280", col, k)) : `<g fill="none" stroke="${mixc("#4B6280", col, k)}" stroke-width="4"><circle cx="146" cy="${y}" r="9"/><circle cx="180" cy="${y}" r="9"/><path d="M155 ${y}h16"/></g>`) + tx(212, y - 2, a, { s: 29, w: 700, c: k > 0.5 ? C.ink : "#A9BCD2" }) + tx(212, y + 28, b, { s: 22, c: C.mut }))
     if (go > 0 && go < 1) { const [x, yy] = at([500, y], [FX - 175, FY], io(go)); r += glow(x, yy, 60, col, 0.6) + `<circle cx="${r1(x)}" cy="${r1(yy)}" r="13" fill="${col}"/>` } })
   // the same message, delivered twice
   if (t > again) { const [x, y] = at([500, Y(3)], [FX - 175, FY], Math.min(dup, 0.86)); r += O(1 - io((t - again - 1.5) / 0.4), slip(x, y - 4, 77, "again", dup > 0.98 ? C.mut : L, 1, 1, 120)) + O(io((t - again - 0.6) / 0.3), tag(985, 722, 'key = "77": no second run', C.ok, { a: "middle", s: 26 })) }
   r += G(t, 0.35, T(FX + shake(t, crash), FY, 1, glow(0, 0, 280, cr > 0.5 ? C.red : F, 0.35) + rect(-175, -92, 350, 184, { r: 30, c: cr > 0.5 ? C.red : F, sw: 4, f: cr > 0.5 ? "#170D14" : "#17150F" }) + tx(0, 0, "your flow", { s: 44, w: 800, a: "middle" }) + tx(0, 42, cr > 0.5 ? "crashed" : crash + 0.8 < t ? "back again" : "waits for them", { s: 25, a: "middle", c: cr > 0.5 ? C.red : C.mut })))
   r += G(t, 0.5, line(FX + 175, FY, 1290, FY, { c: "#2A3D55", w: 4 }) + rect(1290, 290, 520, 575, { r: 28, c: "#2A3D55", sw: 3, f: "#081322" }) + tx(1326, 342, "Runs", { s: 30, w: 700 }) + tx(1776, 342, `${n}`, { s: 34, w: 800, a: "end", c: F }))
   K.forEach(([a, , col, f], i) => { const q = N(c, f) + 0.75, y = 412 + i * 92; r += G(t, q, rect(1316, y - 38, 468, 76, { r: 16, c: mixc("#2A3D55", col, 0.5), sw: 2, f: "#0C1A2C" }) + `<rect x="1330" y="${y - 22}" width="6" height="44" rx="3" fill="${col}"/>` + tx(1354, y + 9, a, { s: 27, w: 700 }) + pill(1768, y - 20, t < q + 1.3 ? "running" : "succeeded", t < q + 1.3 ? RUN : C.ok, { a: "end", s: 20 })) })
   r += O(io((t - N(o, .3)) / 0.4), pill(1550, 890, "one event, one run", C.ok, { a: "middle", s: 28 }))
   return r } },

 each: { label: "MANY AT ONCE", tint: RUN, cap: [["each", "One step can run for every item of a list. Every shop, or every file,\non all your machines at the same time."], ["limit", "And if an old server can only take three calls at once,\nyou say so, and all your machines respect it."]],
  draw(t, A) {
   const e = A.each, l = A.limit, SH = [["Paris", 649], ["Lyon", 537], ["Lille", 388], ["Nantes", 530], ["Nice", 412], ["Brest", 295]], COL = ["#30D0E4", "#B79CFF", "#F28BC4"], go = N(e, .34), sp = N(e, .58), out = io((t - l[0] + 0.25) / 0.5)
   let r = H(t, out > 0.5 ? `A limit, ${em("on all machines.", F)}` : `One step, ${em("for every item.", RUN)}`)
   if (out < 1) { let g = ""
     g += G(t, 0.3, step(330, 580, 330, "shops", t > 0.9 ? "ok" : "run", t, { word: "a list of 6" }))
     const my = [390, 580, 770]
     my.forEach((y, m) => { g += G(t, 0.6 + m * 0.12, wire([495, 580], [720, y], { c: "#2A3D55", w: 4 }) + rect(720, y - 80, 640, 160, { r: 26, c: mixc("#2A3D55", COL[m], io((t - sp) / 0.4)), sw: 3, f: "#0A1626" }) + lights(752, y - 50, t) + tx(804, y - 42, `machine ${m + 1}`, { s: 24, w: 700, c: COL[m] })) })
     SH.forEach(([n, v], i) => { const m = i % 3, c = i > 2 ? 1 : 0, a = go + i * 0.12, b = sp + 0.2 + m * 0.1, d = b + 1.0 + (i * 7 % 5) * 0.16, k = back((t - a) / 0.4); if (k <= 0) return; const from = [560 + (i % 3) * 0, 330 + i * 100], fly = io((t - b + 0.35) / 0.5), x = mix(600, 885 + c * 310, fly), y = mix(from[1], my[m] + 22, fly), s = t < b ? "wait" : t < d ? "run" : "ok"
       g += step(x, y, 285, n, s, t, { h: 84, s: 29, z: k, k: (t - b) / (d - b), word: s == "ok" ? `${v} euros` : undefined }) })
     const dn = sp + 2.3; g += G(t, 0.9, my.map(y => wire([1360, y], [1500, 580], { c: mixc("#2A3D55", C.ok, io((t - dn) / 0.4)), w: 4 })).join("") + step(1655, 580, 310, "total", sta(t, dn, dn + 0.6), t, { k: (t - dn) / 0.6, word: t > dn + 0.6 ? "2,811 euros" : undefined }))
     r += O(1 - out, g) }
   if (out > 0) { const u = Math.max(0, t - l[0]), SX = 1560, SY = 580; let g = ""
     g += G(t, l[0] - 0.1, rect(SX - 200, SY - 200, 400, 400, { r: 30, c: F, sw: 4, f: "#17150F" }) + tx(SX, SY - 142, "old server", { s: 38, w: 800, a: "middle" }))
     // nine calls from three machines; three places
     const D = 1.5, st = 0.5; let busy = 0
     for (let j = 0; j < 3; j++) g += G(t, l[0], rect(SX - 160, SY - 104 + j * 92, 320, 76, { r: 16, c: "#5C4C24", sw: 2, f: "#0F0E0A", d: "8 8" }))
     for (let i = 0; i < 18; i++) { const slot = i % 3, a = st + Math.floor(i / 3) * D + slot * 0.22, b = a + D - 0.12, m = (i * 2 + Math.floor(i / 3)) % 3, k = (u - a) / 0.42, my = [390, 580, 770][m]; if (k <= 0 || u > b + 0.3) continue; if (u < b) busy++
       const [x, y] = at([690, my], [SX - 160 + 160, SY - 66 + slot * 92], io(k)), o = 1 - io((u - b) / 0.25)
       g += O(o, rect(x - 146, y - 32, 292, 64, { r: 14, c: COL[m], sw: 2.5, f: mixc("#0A1626", COL[m], 0.18) }) + tx(x - 122, y + 9, `call ${i + 1}`, { s: 26, w: 700 }) + `<rect x="${r1(x + 10)}" y="${r1(y - 4)}" width="112" height="8" rx="4" fill="#17293F"/><rect x="${r1(x + 10)}" y="${r1(y - 4)}" width="${r1(112 * clamp((u - a - 0.4) / (D - 0.6)))}" height="8" rx="4" fill="${COL[m]}"/>`) }
     ;[390, 580, 770].forEach((y, m) => { g = G(t, l[0] - 0.15 + m * 0.08, wire([600, y], [SX - 200, SY], { c: "#2A3D55", w: 4 }) + rect(150, y - 70, 450, 140, { r: 26, c: COL[m], sw: 3, f: "#0A1626" }) + lights(184, y - 38, t) + tx(238, y - 30, `machine ${m + 1}`, { s: 27, w: 700 }) + [0, 1, 2, 3].map(j => `<rect x="${182 + j * 100}" y="${y + 6}" width="86" height="36" rx="9" fill="${COL[m]}" fill-opacity="${(0.1 + 0.1 * Math.max(0, Math.sin(t * 3 - j))).toFixed(2)}" stroke="${COL[m]}" stroke-opacity="0.6" stroke-width="2"/>`).join("")) + g })
     g += O(io((t - l[0] - 0.7) / 0.4), pill(SX, 806, `${Math.min(3, busy)} calls at once, never more`, F, { a: "middle", s: 26 })) + G(t, N(l, .6), rect(640, 818, 610, 78, { r: 18, f: "#0A1626" }) + `<text class="m" x="668" y="867" font-size="29" fill="#E6EEF7">${paint('limits = ["old server": 3]')}</text>`)
     r += O(out, g) }
   return r } },

 fail: { label: "TRIED AGAIN", tint: C.warn, cap: [["fail", "A step fails? It is tried again, after a delay that grows each time.\nThe other steps keep their results."]],
  draw(t, A) {
   const f = A.fail, X = [330, 750, 1170, 1590], NM = ["orders", "prices", "total", "report"], Y = 470
   // three tries of "total"
   const a1 = f[0] - 0.1, b1 = N(f, .14), a2 = N(f, .36), b2 = N(f, .46), a3 = N(f, .72), b3 = N(f, .84), end = b3 + 0.7
   let r = H(t, `A step fails. ${em("It is tried again.", C.warn)}`)
   const s = t < a1 ? "wait" : t < b1 ? "run" : t < a2 ? "bad" : t < b2 ? "run" : t < a3 ? "bad" : t < b3 ? "run" : "ok", tr = t < a2 ? 1 : t < a3 ? 2 : 3
   ;[0, 1, 2].forEach(i => { r += G(t, 0.3, link([X[i] + 170, Y], [X[i + 1] - 170, Y], i < 2 ? 1 : io((t - b3) / 0.3), t)) })
   r += G(t, 0.3, step(X[0], Y, 340, NM[0], "ok", t, { word: "245 kept" }) + step(X[1], Y, 340, NM[1], "ok", t, { word: "3 kept" }))
   r += G(t, 0.4, T(shake(t, b1) + shake(t, b2), 0, 1, step(X[2], Y, 340, NM[2], s, t, { k: s == "run" ? (t - [a1, a2, a3][tr - 1]) / ([b1, b2, b3][tr - 1] - [a1, a2, a3][tr - 1]) : null, word: s == "ok" ? "735 euros" : `try ${tr} of 3` })))
   r += G(t, 0.5, step(X[3], Y, 340, NM[3], t < b3 + 0.1 ? "wait" : t < end ? "run" : "ok", t, { k: (t - b3) / 0.7 }))
   r += O(win1(t, N(f, .72), 99), path(`M${X[0] - 170} 560V584H${X[1] + 170}V560`, { c: C.ok, w: 3 }) + tx((X[0] + X[1]) / 2, 622, "not run again", { s: 26, w: 600, a: "middle", c: C.ok }))
   r += G(t, N(f, .3), rect(X[2] - 190, 560, 380, 58, { r: 14, f: "#0A1626" }) + `<text class="m" x="${X[2]}" y="598" text-anchor="middle" font-size="26" fill="#E6EEF7">${paint("backoff = 10s")}</text>`)
   // the tries on a line of time
   const L0 = 330, u = x => L0 + x * 1260
   r += G(t, 0.6, line(L0, 790, 1590, 790, { c: "#2A3D55", w: 5 }) + tx(L0, 700, "the tries of “total”", { s: 26, c: C.mut }))
   ;[[0.02, a1, b1, 1, "bad"], [0.3, a2, b2, 2, "bad"], [0.78, a3, b3, 3, "ok"]].forEach(([p, a, b, n, e]) => { const k = clamp((t - a) / (b - a)); if (k <= 0) return; const c = k < 1 ? RUN : e == "ok" ? C.ok : C.red; r += rect(u(p), 762, Math.max(10, 150 * k), 56, { r: 12, c, sw: 3, f: mixc("#0A1626", c, 0.25) }) + tx(u(p) + 75, 799, k < 1 ? "" : e == "ok" ? "done" : `try ${n}`, { s: 25, w: 700, a: "middle", c }) })
   ;[[0.02, 0.3, b1, a2, "10 s"], [0.3, 0.78, b2, a3, "20 s"]].forEach(([p, q, a, b, s]) => { const k = clamp((t - a) / (b - a)); if (k > 0) r += line(u(p) + 160, 790, u(q) - 10, 790, { c: C.warn, w: 6, k, d: "3 14" }) + O(clamp(k * 5), pill((u(p) + 160 + u(q) - 10) / 2, 836, `waits ${s}`, C.warn, { a: "middle", s: 25 })) })
   return r } },

 die: { label: "A MACHINE DIES", tint: C.red, cap: [["die", "A machine dies in the middle of a step.\nThirty seconds later, another one takes the step, and the run goes on."], ["pay", "And when the step writes to that same database, its work\nand its end can be saved together. One payment, never two."]],
  draw(t, A) {
   const d = A.die, p = A.pay, X = [300, 640, 980], my = [400, 670], die = N(d, .16), take = N(d, .55), dn = N(d, .92), sc = io((t - p[0] + 0.2) / 0.5), dead = io((t - die) / 0.2)
   let r = H(t, sc > 0.5 ? `Saved together. ${em("One payment, never two.", C.ok)}` : `A machine dies. ${em("The run goes on.", C.ok)}`)
   if (sc < 1) { let g = ""
     const pk = t < die ? 0.55 * clamp((t - 0.6) / (die - 0.6)) : t < take + 0.4 ? 0.55 : clamp((t - take - 0.4) / (dn - take - 0.4)), mv = io((t - take) / 0.55)
     my.forEach((y, m) => { const off = m == 0 ? dead : 0; g += G(t, 0.2 + m * 0.1, T(m == 0 ? shake(t, die) : 0, 0, 1, rect(170, y - 118, 1000, 236, { r: 32, c: off > 0.5 ? C.red : m && mv > 0.5 ? C.ok : "#46627E", sw: 4, f: off > 0.5 ? "#150C13" : "#0B182A" }) + lights(212, y - 78, t, C.ok, off) + tx(266, y - 69, `machine ${m + 1}`, { s: 27, w: 700, c: off > 0.5 ? C.mut : C.ink }) + (m == 0 ? O(dead, pill(1136, y - 98, "stopped", C.red, { a: "end", s: 24 })) : ""))) })
     g += G(t, 0.45, O(1 - 0.75 * dead, step(385, my[0] + 26, 360, "total", "ok", t, { word: "2,104 euros" })))
     g += G(t, 0.5, O(1 - 0.0, step(mix(850, 670, mv), mix(my[0] + 26, my[1] + 26, mv), 400, "pay", dead > 0.5 && mv < 0.5 ? "lost" : t > dn ? "ok" : "run", t, { k: pk, word: dead > 0.5 && mv < 0.5 ? "nobody works on it" : t > dn ? "paid" : mv > 0.5 ? "running, from its start" : undefined, dx: mv ? 0 : shake(t, die) })))
     g += G(t, 0.3, glow(1540, 535, 280, C.teal, 0.25) + drum(1540, 535, 330, 300, C.teal, { f: "#0B1C2E", top: "#12304A" }) + tx(1540, 382, "your database", { s: 29, w: 800, a: "middle" }) + [["total", "succeeded", C.ok], ["pay", t > dn ? "succeeded" : mv > 0.5 ? "machine 2" : dead > 0.5 ? "no news" : "machine 1", t > dn ? C.ok : dead > 0.5 && mv < 0.5 ? C.red : RUN], ["mail", t > dn + 0.2 ? "running" : "waiting", t > dn + 0.2 ? RUN : "#64748B"]].map(([n, s, c], i) => rect(1395, 446 + i * 74, 290, 60, { r: 12, c: mixc("#22303A", c, 0.6), sw: 2, f: "#081423" }) + tx(1412, 484 + i * 74, n, { s: 24, w: 700 }) + tx(1670, 484 + i * 74, s, { s: 21, a: "end", c })).join(""))
     g += O(win1(t, die + 0.5, take + 0.1), pill(1540, 742, `no news for ${Math.round(30 * clamp((t - die - 0.3) / (take - die - 0.4)))} s`, C.red, { a: "middle", s: 27 }))
     g += my.map((y, m) => m == 0 && dead > 0.5 ? line(1170, y, 1375, 480 + m * 110, { c: "#5A2A35", w: 4, d: "4 12" }) : line(1170, y, 1375, 480 + m * 110, { c: "#27506B", w: 4 }) + flowL([1170, y], [1375, 480 + m * 110], t * 1.6 + m * .5, C.teal)).join("")
     r += O(1 - sc, g) }
   if (sc > 0) { let g = ""; const tx0 = N(p, .28), c1 = N(p, .62), two = N(p, .74), fc = t > c1 ? C.ok : "#46627E"
     g += G(t, p[0], win(110, 330, 780, 440, "the step “pay”", code(145, 440, `run.commit(db) {\n    db.execute(\n        "insert into payments\n         values (?, ?)", ...)?\n    Ok(120)\n}`, { s: 29, lh: 54, w: 725, n: (t - p[0]) * 90, hl: { 0: [C.ok, win1(t, tx0, 1e9)], 1: [C.teal, win1(t, tx0, c1)], 2: [C.teal, win1(t, tx0, c1)], 3: [C.teal, win1(t, tx0, c1)] } })))
     g += G(t, p[0] + 0.15, `<rect x="980" y="330" width="830" height="440" rx="34" fill="#0A1626" fill-opacity="0.6" stroke="${fc}" stroke-width="4"${t > c1 ? "" : ` stroke-dasharray="18 12" stroke-dashoffset="${r1(-t * 26)}"`}/><rect x="1235" y="306" width="320" height="50" rx="25" fill="#071222" stroke="${fc}" stroke-width="3"/>` + tx(1395, 340, "one transaction", { s: 26, w: 700, a: "middle", c: t > c1 ? C.ok : C.mut }))
     ;[["payment", "120 euros", C.teal, 1190], ["end of the step", "pay: succeeded", F, 1600]].forEach(([n, s, c, x], i) => { const k = back((t - tx0 - i * 0.35) / 0.5); if (k > 0) g += T(x, 545, k, glow(0, 0, 200, c, 0.3) + rect(-180, -90, 360, 180, { r: 24, c: t > c1 ? C.ok : c, sw: 3.5, f: "#0B1A2B" }) + tx(0, -8, n, { s: 36, w: 800, a: "middle" }) + tx(0, 36, s, { s: 26, a: "middle", c: C.mut })) })
     g += O(io((t - c1) / 0.3), T(1395, 545, back((t - c1) / 0.4), `<circle r="30" fill="#0B2A1C" stroke="${C.ok}" stroke-width="4"/>` + check(-13, 2, C.ok, 1, 0.95))) + O(win1(t, tx0 + 0.6, c1), pill(1395, 690, "both, or neither", C.warn, { a: "middle", s: 26 })) + O(io((t - c1) / 0.3), pill(1395, 690, "saved together", C.ok, { a: "middle", s: 26 }))
     g += G(t, two, T(960, 860, 1, tx(-20, 0, "payments:", { s: 40, w: 600, a: "end", c: C.mut }) + tx(10, 4, "1", { s: 62, w: 800, c: C.ok })))
     r += O(sc, g) }
   return r } },
 ask: { label: "A PERSON DECIDES", tint: ASK, cap: [["ask", "Some steps need a person. The flow asks its question,\nand waits for a yes or a no."], ["wait", "It can wait for days, and no worker is held meanwhile."]],
  draw(t, A) {
   const a = A.ask, w = A.wait, days = clamp((t - w[0]) / (N(w, .62) - w[0])), yes = N(w, .8), ok = io((t - yes) / 0.3)
   let r = H(t, `Some steps ${em("need a person.", ASK)}`)
   r += shot(t, 0.25, "approval", 110, 285, 1130, 636, { z: mix(1, 1.42, io((t - N(a, .3)) / 1.2) * (1 - io((t - yes - 0.35) / 0.7))), fx: 0.506, fy: 0, seq: [["approved", yes + 0.1]] })
   // the pointer goes to "Approve"
   if (PAGE.approve) { const k = io((t - yes + 0.9) / 0.8), [bx, by] = PAGE.approve, px = mix(1150, bx, k), py = mix(880, by, k), hit = win1(t, yes - 0.05, yes + 0.25, 0.2); if (k > 0) r += (hit > 0 ? `<circle cx="${bx}" cy="${by}" r="${r1(20 + 40 * (t - yes + 0.05) / 0.4)}" fill="none" stroke="${ASK}" stroke-width="4" opacity="${hit.toFixed(2)}"/>` : "") + O(1 - io((t - yes - 0.6) / 0.3), T(px, py, 1 - 0.12 * hit, `<path d="M0 0V34L9 26L15 40L22 37L16 24H28Z" fill="#fff" stroke="#071222" stroke-width="2.5" stroke-linejoin="round"/>`)) }
   // what goes on in the program meanwhile
   const X = 1545; r += G(t, 0.5, step(X, 345, 400, "total", "ok", t, { word: "2,104 euros" }) + link([X, 397], [X, 443], 1, t) + step(X, 495, 400, "ok", ok > 0.5 ? "ok" : t > N(a, .42) ? "ask" : "wait", t, { word: ok > 0.5 ? "approved" : t > N(a, .42) ? "waits for an answer" : undefined }) + link([X, 547], [X, 593], ok, t) + step(X, 645, 400, "pay", t < yes + 0.4 ? "wait" : t < yes + 1.1 ? "run" : "ok", t, { k: (t - yes - 0.4) / 0.7 }))
   r += G(t, N(w, .05), tx(X, 768, days < 1 ? `day ${1 + Math.floor(days * 3)}` : "day 3", { s: 40, w: 800, a: "middle", c: ASK }) + [0, 1, 2].map(i => rect(X - 192 + i * 132, 796, 120, 74, { r: 16, c: C.ok, sw: 2.5, f: "#0B1F1A" }) + tx(X - 132 + i * 132, 830, `worker ${i + 1}`, { s: 21, a: "middle", w: 600 }) + tx(X - 132 + i * 132, 856, "free", { s: 20, a: "middle", c: C.ok })).join(""))
   return r } },

 py: { label: "PYTHON TOO", tint: "#7CB8FF", cap: [["py", "Already have a script? A step can be a Python program,\nor any other program. The last line it prints is its result."]],
  draw(t, A) {
   const p = A.py, B = "#7CB8FF", go = N(p, .24), out = N(p, .72), fin = out + 0.7
   let r = H(t, `Bring your scripts. ${em("In Python, or anything.", B)}`)
   r += G(t, 0.25, win(110, 300, 870, 330, "total.py", code(145, 408, `import json, sys\n\ngiven = json.load(sys.stdin)\nprint(json.dumps(sum(given["results"]["rows"])))`, { s: 27, lh: 48, w: 815, n: (t - 0.4) * 110, hl: { 3: [C.ok, win1(t, out - 0.2, 1e9)] } }).replaceAll(">import<", ` fill="#C792EA">import<`)))
   r += G(t, N(p, .2), win(110, 668, 870, 230, "sales.dovy", code(145, 772, `let total = flow.program<Int>("total",\n    ["python3", "total.py"], after = [rows])`, { s: 27, lh: 48, w: 815, n: (t - N(p, .2)) * 110, hl: { 1: [B, win1(t, N(p, .34), out)] } })))
   const X = 1420, s = sta(t, go + 0.6, fin); r += G(t, 0.5, step(X, 380, 440, "rows", "ok", t, { word: "[3, 4, 5]" }) + link([X, 432], [X, 516], io((t - go) / 0.4), t) + T(0, 0, 1, step(X, 580, 440, "total", s, t, { h: 124, k: (t - go - 0.6) / (fin - go - 0.6), word: s == "ok" ? "12" : s == "run" ? "total.py is running" : "a Python program" })) + link([X, 642], [X, 728], io((t - fin) / 0.4), t) + step(X, 780, 440, "report", sta(t, fin + 0.3, fin + 1.1), t, { k: (t - fin - 0.3) / 0.8, word: t > fin + 1.1 ? "12 euros" : undefined }))
   const k = io((t - out) / 0.7); if (k > 0) { const [x, y] = at([980, 550], [X - 230, 580], k); r += wire([980, 550], [X - 230, 580], { c: "#3B5B3F", w: 4, k }) + O(1 - io((t - fin) / 0.3), T(x, y, 1, glow(0, 0, 80, C.ok, 0.5) + rect(-42, -32, 84, 64, { r: 14, c: C.ok, sw: 3, f: "#0B2A1C" }) + tx(0, 12, "12", { s: 34, w: 800, a: "middle", c: C.ok, m: 1 }))) }
   ;["Python", "R", "shell", "any program"].forEach((n, i) => { r += G(t, N(p, .42) + i * 0.12, pill(1755, 420 + i * 88, n, [B, "#B79CFF", F, C.mut][i], { a: "middle", s: 24 })) })
   return r } },

 web: { label: "IN YOUR BROWSER", tint: F, cap: [["see", "You follow everything in your browser: what is running,\nwhat is waiting, and what has failed."], ["run", "Open a run, and every step shows its time,\nits result, or its error."], ["who", "And you decide who may look, and who may press the buttons."]],
  draw(t, A) {
   const s = A.see, u = A.run, w = A.who, sw = io((t - u[0] + 0.25) / 0.5), pw = io((t - w[0] + 0.2) / 0.6)
   let r = H(t, `Watched ${em("in your browser.", F)}`)
   const x = mix(350, 110, pw), W = mix(1220, 1180, pw), h = W * 9 / 16, y = 262
   if (sw < 1) r += O(1 - sw, shot(t, 0.2, "overview", x, y - 2, W, h * 0.95, { fy: 0 }))
   if (sw > 0) r += O(sw, shot(t, u[0] - 0.4, "live-03", x, y - 2, W, h * 0.95, { z: 1.2, fx: 0.85, fy: 0.6 * io((t - N(u, .4)) / 0.9), seq: [["live-05", N(u, .24)], ["live-08", N(u, .4)], ["live-09", N(u, .54)], ["failed", N(u, .72)]] }))
   if (sw < 1) [[158, "#5A9CF5", .46], [357, F, .64], [555, "#FB6A6A", .82]].forEach(([X, c, f], i) => { const q = N(s, f), k = win1(t, q, i < 2 ? N(s, f + .18) : u[0] - 0.3, 0.25); if (k > 0) r += O(k, rect(x + X * W / 960 - 4, y + 42 + 68 * W / 960 - 4, 190 * W / 960 + 8, 75 * W / 960 + 8, { r: 14, c, sw: 5, f: c, fo: 0.1 })) })
   if (pw > 0) [["ana", "may look and press", C.ok, true, .15], ["tom", "may only look", "#7CB8FF", false, .5], ["guest", "sees nothing", C.red, null, .72]].forEach(([n, d, c, k, f], i) => { r += G(t, N(w, f), rect(1330, 300 + i * 190, 480, 160, { r: 26, c, sw: 3, f: "#0A1626" }) + T(1408, 372 + i * 190, 0.72, person(0, 0, c, "")) + tx(1475, 372 + i * 190, n, { s: 36, w: 800 }) + tx(1475, 412 + i * 190, d, { s: 25, c: C.mut }) + (k === null ? lock(1766, 372 + i * 190, 0.8, c) : check(1748, 372 + i * 190, k ? c : c, out3((t - N(w, f) - 0.2) / 0.3), 1))) })
   return r } },

 past: { label: "PAST DATES", tint: "#B79CFF", cap: [["dates", "A whole week was missed? Run the past dates,\nseveral at once."], ["again", "You corrected a mistake? Start again from that step.\nEverything done before it is kept."]],
  draw(t, A) {
   const d = A.dates, g = A.again, V = "#B79CFF", sc = io((t - g[0] + 0.25) / 0.5)
   let r = H(t, sc > 0.5 ? `Start again ${em("from any step.", V)}` : `Run the dates ${em("that were missed.", V)}`)
   if (sc < 1) { let b = ""; const go = N(d, .5)
     for (let i = 0; i < 14; i++) { const x = 250 + (i % 7) * 237, y = 420 + Math.floor(i / 7) * 210, miss = i >= 7, j = i - 7, a = go + Math.floor(j / 4) * 0.95 + (j % 4) * 0.07, e = a + 0.75, s = !miss ? "ok" : sta(t, a, e), c = miss && s == "wait" ? C.red : ST[s][1]
       b += G(t, 0.2 + i * 0.04, T(x, y, 1, rect(-108, -90, 216, 180, { r: 22, c, sw: 3, f: mixc("#0A1626", c, 0.08), d: miss && s == "wait" ? "10 9" : "" }) + tx(-84, -42, ["Mon", "Tue", "Wed", "Thu", "Fri", "Sat", "Sun"][i % 7], { s: 23, c: C.mut }) + tx(84, -38, String(i + 7), { s: 38, w: 800, a: "end" }) + (s == "run" ? `<g transform="translate(0 22) rotate(${r1(t * 300 % 360)})"><path d="M0 -24A24 24 0 1 1 -24 0" fill="none" stroke="${c}" stroke-width="6" stroke-linecap="round"/></g>` : s == "ok" ? check(-20, 22, c, miss ? out3((t - e) / 0.3) : 1, 1.5) : tx(0, 32, "missed", { s: 27, w: 700, a: "middle", c })))) }
     b += G(t, N(d, .42), rect(380, 762, 1160, 92, { r: 20, f: "#0A1626" }) + `<text class="m" x="960" y="819" font-size="31" text-anchor="middle" fill="#E6EEF7">${paint("flows.backfill(sales, monday, sunday, most = 4)?")}</text>`)
     r += O(1 - sc, b) }
   if (sc > 0) { let b = ""; const X = [330, 750, 1170, 1590], NM = ["shops", "sales", "total", "report"], fix = N(g, .28), hit = N(g, .5), e1 = hit + 0.9, e2 = e1 + 0.8
     ;[0, 1, 2].forEach(i => { b += link([X[i] + 170, 500], [X[i + 1] - 170, 500], i < 2 ? 1 : io((t - e1) / 0.3), t) })
     NM.forEach((n, i) => { const s = i < 2 ? "ok" : i == 2 ? (t < hit ? "ok" : t < e1 ? "run" : "ok") : (t < hit ? "ok" : t < e1 ? "wait" : t < e2 ? "run" : "ok"), old = i > 1 && t < hit; b += G(t, g[0] - 0.15 + i * 0.08, step(X[i], 500, 340, n, s, t, { k: i == 2 ? (t - hit) / 0.9 : (t - e1) / 0.8, c: old ? C.warn : undefined, word: i < 2 ? ["4 shops", "4 amounts"][i] : old ? ["2,014 euros: wrong", "sent: wrong"][i - 2] : s == "ok" ? ["2,104 euros", "corrected"][i - 2] : undefined })) })
     const pr = win1(t, hit - 0.05, hit + 0.2, 0.2); b += O(win1(t, fix, hit + 0.5), T(1170, 640, 1 - 0.05 * pr, `<rect x="-160" y="-34" width="320" height="68" rx="34" fill="${mixc("#0A1626", V, 0.25 + 0.5 * pr)}" stroke="${V}" stroke-width="3"/>` + tx(0, 10, "Restart from here", { s: 28, w: 700, a: "middle" })) + path("M1170 602V562", { c: V, w: 4 }))
     const kp = io((t - N(g, .72)) / 0.4); b += O(kp, path("M160 580V620H920V580", { c: C.ok, w: 4 }) + pill(540, 648, "kept, not run again", C.ok, { a: "middle", s: 28 }))
     b += G(t, g[0], rect(530, 762, 860, 92, { r: 20, f: "#0A1626" }) + `<text class="m" x="960" y="819" font-size="31" text-anchor="middle" fill="#E6EEF7">${paint('flows.restart(id, from = "total")')}</text>`)
     r += O(sc, b) }
   return r } },

 // The two grids fill at the speed that was measured: 200 steps in 0.25 s, and in 33 s (it is left unfinished).
 fast: { label: "MEASURED", tint: F, cap: [["two", "Two hundred tiny steps, side by side, take less than half a second.\nAirflow needs more than thirty, because it starts a process for each step."], ["fair", "When your steps run for minutes, the difference is small."]],
  draw(t, A) {
   const w = A.two, f = A.fair, go = N(w, .3), u = Math.max(0, t - go), G2 = [["Dovy-Flow", 0.25, F, 110, "0.2 to 0.3 s"], ["Airflow 3.4.1", 33, "#8FA6BF", 1000, "33 to 38 s"]]
   let r = H(t, `200 tiny steps, ${em("side by side.", F)}`)
   G2.forEach(([n, d, c, x, res], i) => { const done = Math.min(200, Math.floor(200 * u / d)), end = u >= d, show = i ? N(w, .56) : go + d
     r += G(t, 0.25 + i * 0.15, rect(x, 290, 810, 440, { r: 28, c: mixc("#2A3D55", c, 0.7), sw: 3, f: "#0A1626" }) + tx(x + 36, 348, n, { s: 38, w: 800, c: i ? C.ink : F }) + tx(x + 774, 348, `${done} of 200`, { s: 28, m: 1, a: "end", c: C.mut })
       + Array.from({ length: 200 }, (_, j) => { const on = j < done; return `<rect x="${x + 36 + (j % 25) * 29.8}" y="${380 + Math.floor(j / 25) * 29.8}" width="23" height="23" rx="5" fill="${on ? (i ? "#9DB4CC" : C.ok) : "#13243A"}"/>` }).join("")
       + tx(x + 36, 690, end || i ? "" : "", {}))
     r += O(io((t - show - 0.1) / 0.3), tx(x + 36, 694, res, { s: 54, w: 800, c: i ? C.ink : F })) + O(io((t - go) / 0.2), tx(x + 774, 690, `${Math.min(u, i ? 99 : d).toFixed(i ? 1 : 2)} s`, { s: 30, m: 1, a: "end", c: end ? C.ok : C.mut })) })
   r += G(t, N(w, .7), pill(1432, 319, "a process for each step", "#8FA6BF", { a: "middle", s: 20 }))
   r += G(t, 0.6, tx(960, 812, "Steps that only add 1. One Linux machine with 4 cores, both on PostgreSQL 16,", { s: 24, a: "middle", c: C.mut }) + tx(960, 842, "Airflow with its LocalExecutor, 30 December 2026.", { s: 24, a: "middle", c: C.mut }))
   r += G(t, N(f, .1), rect(530, 868, 860, 62, { r: 31, c: C.warn, sw: 2.5, f: "#17150F" }) + tx(960, 908, "Steps of several minutes: a small difference", { s: 29, w: 700, a: "middle", c: C.warn }))
   return r } },

 test: { label: "TESTED HARD", tint: C.ok, cap: [["break", "And we do our best to break it. Workers killed, networks cut,\nand clocks that are wrong, over hundreds of runs."], ["none", "Nothing was lost, and nothing was saved twice."]],
  draw(t, A) {
   const b = A.break, n = A.none, X = [330, 750, 1170, 1590], k0 = N(b, .34), c0 = N(b, .5), w0 = N(b, .64)
   let r = H(t, `We do our best ${em("to break it.", C.red)}`)
   const kill = i => { const p = 2.6, u = (t - k0 - i * 0.65) % p; return t > k0 + i * 0.65 && u < 0.95 ? 1 - io((u - 0.7) / 0.25) : 0 }, cut = i => { const p = 2.9, u = (t - c0 - ((i * 2 + 1) % 4) * 0.6) % p; return t > c0 + ((i * 2 + 1) % 4) * 0.6 && u < 0.9 ? 1 - io((u - 0.65) / 0.25) : 0 }
   X.forEach((x, i) => { const d = kill(i), c = d > 0.02 ? 0 : cut(i), E1 = [716, 850, 1070, 1204][i], E2 = [636, 566, 566, 636][i], wr = io((t - w0 - i * 0.1) / 0.3)
     r += G(t, 0.3 + i * 0.08, (c > 0.5 ? line(x, 462, mix(x, E1, .42), mix(462, E2, .42), { c: C.red, w: 5, d: "4 12" }) + line(mix(x, E1, .62), mix(462, E2, .62), E1, E2, { c: C.red, w: 5, d: "4 12" }) + cross(mix(x, E1, .52) - 11, mix(462, E2, .52) - 11, C.red, 1.2) : line(x, 462, E1, E2, { c: "#27506B", w: 4 }) + (d > 0.5 ? "" : flowL([x, 462], [E1, E2], t * 2 + i * .4, C.teal))) + T(x + (d > 0.6 ? Math.sin(t * 70) * 3 : 0), 388, 1, glow(0, 0, 200, d > 0.5 ? C.red : C.ok, 0.22) + rect(-175, -74, 350, 148, { r: 26, c: d > 0.5 ? C.red : "#46627E", sw: 3.5, f: d > 0.5 ? "#170D14" : "#0B182A" }) + lights(-144, -44, t, C.ok, d) + tx(-88, -34, `worker ${i + 1}`, { s: 26, w: 700 }) + tx(-144, 24, d > 0.5 ? "killed" : c > 0.5 ? "cut off" : "working", { s: 30, w: 700, c: d > 0.5 || c > 0.5 ? C.red : C.ok }) + O(wr, clock(126, 8, 34, 3, [30, 0, 45, 15][i] + t * [6, 4, 7, 5][i] * 4 % 60, C.warn) + tx(126, 62, ["+30 s", "-30 s", "+30 s", "-30 s"][i], { s: 19, m: 1, a: "middle", c: C.warn })))) })
   r += G(t, 0.5, glow(960, 680, 320, C.teal, 0.3) + drum(960, 672, 520, 96, C.teal, { f: "#0B1C2E", top: "#12304A" }) + tx(960, 762, "the database", { s: 32, w: 800, a: "middle" }))
   ;[["450 runs", "processes killed", k0], ["250 runs", "networks cut, clocks wrong", c0 + 0.3]].forEach(([a, s, q], i) => { r += G(t, q, tx(i ? 1810 : 110, 690, a, { s: 48, w: 800, a: i ? "end" : undefined, c: C.warn }) + tx(i ? 1810 : 110, 728, s, { s: 25, a: i ? "end" : undefined, c: C.mut })) })
   ;[["lost", .15], ["saved twice", .55]].forEach(([s, f], i) => { const k = back((t - N(n, f)) / 0.5); if (k > 0) r += T([690, 1230][i], 862, k, rect(-215, -52, 430, 104, { r: 52, c: C.ok, sw: 3.5, f: "#0B2A1C" }) + tx(-160, 20, "0", { s: 62, w: 800, c: C.ok }) + tx(-100, 14, s, { s: 38, w: 700 })) })
   return r } },
 eco: { label: "THE ECOSYSTEM", tint: C.teal, cap: [["alone", "Dovy-Flow is one block of a whole ecosystem,\nall built on the Dovy language."], ["db", "Dovy-DB keeps every kind of data,\nand Dovy-Cache answers Redis clients."], ["msg", "Dovy-Broker carries the messages,\nand Dovy-Streaming calculates on them."], ["ai", "Dovy-AI trains the models,\nand Dovy-UI draws the screens."]],
  draw(t, A) {
   const a = A.alone, mid = (l, k) => A[l][0] + (A[l][1] - A[l][0]) * k, u = io((t - mid("alone", 0.42)) / 1.1), hub = back((t - mid("alone", 0.66)) / 0.7), one = A.ai[1] + 0.1, fin = io((t - one) / 0.6)
   const HX = 960, HY = 680, W = 440, Hh = 156
   const P = [["flow", "Dovy-Flow", "work that finishes", F, 960, 356, 0.2, ""],
     ["db", "Dovy-DB", "every kind of data", C.teal, 1500, 356, mid("db", 0.0), ""],
     ["cache", "Dovy-Cache", "Redis clients connect", C.red, 1545, 590, mid("db", 0.55), ""],
     ["stream", "Dovy-Broker", "your messages, in order", L, 420, 356, mid("msg", 0.0), ""],
     ["calc", "Dovy-Streaming", "count and join, live", "#F28BC4", 375, 590, mid("msg", 0.5), ""],
     ["ui", "Dovy-UI", "one interface, every screen", C.ok, 1545, 784, mid("ai", 0.52), "in progress"],
     ["ai", "Dovy-AI", "tensors, training, GPU", "#B79CFF", 375, 784, mid("ai", 0.02), "in progress"]]
   const I = { cache: c => `<path d="M6 -24L-15 4H-1L-6 24L15 -5H1Z" fill="${c}" fill-opacity="0.25"/>`, stream: c => [-13, 0, 13].map((y, i) => { const q = ((t * 0.8 + i * 0.33) % 1) * 34 - 17; return `<path d="M-24 ${y}H24" opacity="0.45"/><path d="M${r1(q - 6)} ${y}H${r1(q + 6)}" stroke-width="7"/>` }).join(""),
     ai: c => [[-18, -14], [-18, 14], [18, 0]].map(([x, y]) => `<path d="M0 -18L${x} ${y}M0 0L${x} ${y}M0 18L${x} ${y}" stroke-width="1.8" opacity="0.7"/>`).join("") + [[-19, -14], [-19, 14], [0, -19], [0, 0], [0, 19], [19, 0]].map(([x, y], i) => `<circle cx="${x}" cy="${y}" r="${(4.6 + 1.6 * Math.sin(t * 4 - x * 0.12 + i)).toFixed(1)}" fill="${c}" stroke="none"/>`).join(""),
     calc: c => `<path d="M-26 -15H-10C4 -15 2 0 14 0H26M-26 15H-10C4 15 2 0 14 0"/><circle cx="${r1(-24 + ((t * 0.8) % 1) * 46)}" cy="${r1(-15 * (1 - io((((t * 0.8) % 1) - 0.35) / 0.4)))}" r="4.5" fill="${c}" stroke="none"/>`,
     flow: c => `<circle r="22"/><path d="M0 0L${r1(Math.sin(t * 2.4) * 14)} ${r1(-Math.cos(t * 2.4) * 14)}M0 0L${r1(Math.sin(t * 0.4 + 1) * 9)} ${r1(-Math.cos(t * 0.4 + 1) * 9)}"/>`,
     ui: c => `<rect x="-25" y="-19" width="36" height="28" rx="4"/><path d="M-14 18H0"/><rect x="8" y="-7" width="17" height="28" rx="4" fill="${C.card}"/>` }
   let r = H(t, `One block of ${em("a whole ecosystem.", C.teal)}`)
   // the links run from the language to each product
   P.forEach(([id, , , c, x, y, at]) => { const k = id == "flow" ? out3((t - mid("alone", 0.66)) / 0.6) : out3((t - at + 0.1) / 0.6); if (k <= 0) return
     r += line(HX, HY, x, y, { c, w: 3 + 2 * fin, k }) + (k >= 1 ? [0, 0.5].map(o => flowL([HX, HY], [x, y], t * 0.9 + o * 2, c)).join("") : "") })
   { const k = out3((t - mid("db", 0.16)) / 0.6), v = 0.5 - 0.5 * Math.cos(t * 2.6); if (k > 0) r += line(1180, 356, 1280, 356, { c: F, w: 6, k }) + (k >= 1 ? `<circle cx="${r1(1188 + v * 84)}" cy="356" r="8" fill="${C.ink}"/>` : "") }
   { const k = out3((t - mid("msg", 0.2)) / 0.6); if (k > 0) r += line(740, 356, 640, 356, { c: L, w: 6, k }) }
   if (hub > 0) { const pulse = t > one ? 0.5 + 0.5 * Math.sin((t - one) * 3.2 - 1.57) : 0
     r += T(HX, HY, Math.max(0.01, clamp(hub, 0, 1.1)), glow(0, 0, 300, C.teal, 0.55 + 0.3 * pulse) + `<circle r="${r1(122 + 5 * pulse)}" fill="#081423" stroke="${C.teal}" stroke-width="4"/><g transform="rotate(${r1(t * 14)})"><circle r="137" fill="none" stroke="${C.teal}" stroke-width="2" stroke-dasharray="54 32" opacity="0.7"/></g>
       <g transform="translate(-4 -22) scale(0.31) translate(-387 -325)"><path d="M255,182 H430 C515,182 585,250 585,325 C585,400 515,468 430,468 H255 L330,400 H400 C450,400 475,372 490,346 C505,320 520,309 548,305 C540,294 530,292 520,288 C502,260 470,250 442,262 C420,271 402,288 385,302 Z" fill="#FFF"/><circle cx="481" cy="292" r="8.5" fill="#FFF"/><path d="M190,242 H267 L366,327 L267,412 H190 L272,327 Z" fill="#12C8F0"/></g>`
       + tx(0, 62, "the Dovy", { s: 25, w: 700, a: "middle" }) + tx(0, 90, "language", { s: 25, w: 700, a: "middle", c: C.teal })) }
   P.forEach(([id, n, d, c, x, y, at, tag], i) => { const q = (t - at) / 0.65; if (q <= 0) return
     const top = id == "flow", db = id == "db", k = top ? mix(1.8, 1, u) : 0.55 + 0.45 * back(q), fx = top ? mix(960, x, u) : mix(mix(HX, x, 0.45), x, out3(q)), fy = top ? mix(570, y, u) : mix(mix(HY, y, 0.45), y, out3(q)) + Math.sin(t * 1.1 + i * 1.3) * 4 * clamp(q - 1)
     const now = clamp((t - at) / 0.3) * (1 - clamp((t - at - 1.7) / 0.6)), on = Math.max(now, fin * 0.6)
     const pic = db ? drum(0, -4, 62, 62, C.teal, { f: "#0B1C2E", top: "#12304A" }) : `<g transform="translate(0 0) scale(1.35)" fill="none" stroke="${c}" stroke-width="3.2" stroke-linecap="round" stroke-linejoin="round">${I[id](c)}</g>`
     r += O(clamp(q * 1.6), T(fx, fy, k, glow(0, 0, 300, c, 0.25 + 0.55 * on) + rect(-W / 2, -Hh / 2, W, Hh, { r: 24, c, sw: 2.5 + 1.5 * on, f: "#0A1626" }) + T(-W / 2 + 68, 0, 1, pic) + tx(-W / 2 + 126, tag ? -14 : 2, n, { s: n.length > 12 ? 35 : 38, w: 800 }) + tx(-W / 2 + 127, tag ? 22 : 40, d, { s: 23, c: C.mut }) + (tag ? pill(-W / 2 + 126, 34, tag, c, { s: 18 }) : ""))) })
   return r } },

 close: { label: "DOVY-FLOW", tint: F, cap: [["name", "Dovy-Flow. Work that finishes, whatever crashes."], ["try", "It is in development now. Follow it, at dovy.cc."]],
  draw(t, A) {
   const tr = A.try[0]; let r = ""
   for (let m = 0; m < 6; m++) { const y = 262 + m * 122, v = (m % 2 ? -1 : 1) * (0.32 + 0.07 * m), W = 250, s = t * v + m * 3.7, f = Math.floor(s); r += O(0.21 * fade(t, 0.05 * m), Array.from({ length: 11 }, (_, i) => { const n = f + i, x = (n - s) * W - 60, k = KIND[((n % 3) + 3) % 3]; const s0 = (((n * 7 + m * 3) % 9) + 9) % 9, st = s0 > 6 ? "run" : s0 > 4 ? "wait" : "ok"; return step(x, y, 210, NAMES[(((n * 5 + m) % 7) + 7) % 7], st, t, { h: 84, s: 27 }) }).join("")) }
   r += `<radialGradient id="dkk"><stop offset="0" stop-color="#050C18" stop-opacity="0.97"/><stop offset="0.62" stop-color="#050C18" stop-opacity="0.9"/><stop offset="1" stop-color="#050C18" stop-opacity="0"/></radialGradient><ellipse cx="960" cy="530" rx="900" ry="400" fill="url(#dkk)"/>` + glow(960, 470, 480, F, 0.3)
   r += T(960, 480, 0.9 + 0.1 * clamp(back((t - 0.2) / 0.7)), G(t, 0.2, tx(0, 8, "Dovy-Flow", { s: 178, w: 800, a: "middle" }))) + G(t, A.name[0] + 1.1, `<text x="960" y="590" font-size="54" font-weight="600" text-anchor="middle" fill="${C.ink}">Work that finishes, ${em("whatever crashes.", F)}</text>`)
   if (DEV) r += G(t, tr - 0.1, pill(960, 618, "in development", C.warn, { a: "middle", s: 27 }))
   r += G(t, tr + 0.5, rect(740, 706, 440, 104, { c: C.teal, r: 52, sw: 3, f: "#081423" }) + tx(960, 776, "dovy.cc", { s: 56, w: 800, a: "middle", c: C.teal }))
   return r } } }
function flowL(p, q, t, c) { const k = ((t * 0.5) % 1 + 1) % 1, o = Math.min(1, Math.min(k, 1 - k) * 6); return `<circle cx="${r1(mix(p[0], q[0], k))}" cy="${r1(mix(p[1], q[1], k))}" r="6" fill="${c}" opacity="${o.toFixed(2)}"/>` }
const NAMES = ["orders", "total", "report", "stock", "mail", "prices", "invoices"]
// The real pages. A page is a picture of 1600 x 900 (at twice the size), shown in a window; `z` zooms in on (fx, fy).
const PAGE = { approve: [438.6, 561] }
function shot(t, a, name, x, y, w, h, o = {}) { const ih = h - 44, z = o.z || 1, iw = w, full = w * 9 / 16 * z, id = "sh" + name, im = n => `<image href="ui/${n}.png" x="${r1(x - (iw * z - iw) * (o.fx ?? 0.5))}" y="${r1(y + 44 - Math.max(0, full - ih) * (o.fy ?? 0.5))}" width="${r1(iw * z)}" height="${r1(full)}" preserveAspectRatio="xMidYMin slice"/>`
  return G(t, a, `<rect x="${r1(x)}" y="${r1(y)}" width="${r1(w)}" height="${r1(h)}" rx="18" fill="#0E1626" stroke="#2A3D55" stroke-width="2.5"/>` + [0, 1, 2].map(i => `<circle cx="${r1(x + 26 + i * 22)}" cy="${r1(y + 22)}" r="6.5" fill="${["#FF5F57", "#FEBC2E", "#28C840"][i]}"/>`).join("") + `<clipPath id="${id}"><path d="M${r1(x + 2)} ${r1(y + 44)}H${r1(x + w - 2)}V${r1(y + h - 18)}a16 16 0 0 1 -16 16H${r1(x + 18)}a16 16 0 0 1 -16 -16Z"/></clipPath><g clip-path="url(#${id})">${im(name)}${(o.seq || []).map(([n, q]) => t > q ? O(io((t - q) / 0.12), im(n)) : "").join("")}</g>`) }
