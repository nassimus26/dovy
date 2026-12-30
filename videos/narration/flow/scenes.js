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
 want: { label: "A SMALL JOB", tint: F, cap: [["work", "Every night, the sales of all the shops must be added up.\nLet us make that a flow."]],
  draw(t, A) {
   const w = A.work, SH = [["Paris", 649], ["Lyon", 537], ["Lille", 388], ["Nantes", 530]], go = N(w, .28), fin = N(w, .6), q = N(w, .72), mv = io((t - q) / 0.5)
   const sum = SH.reduce((s, [, v], i) => s + v * io((t - go - i * 0.28) / 0.5), 0)
   let r = H(t, `Every night, ${em("the same job.", F)}`)
   r += G(t, 0.1, clock(1700, 230, 54, 3, 0, "#7CB8FF") + `<path d="M1800 206a26 26 0 1 0 10 42a22 22 0 0 1 -10 -42Z" fill="#A9C9F5"/>`)
   SH.forEach(([n, v], i) => { const y = 370 + i * 130, k = clamp((t - go - i * 0.28) / 0.6); r += wire([610, y], [1090, 565], { c: k >= 1 ? C.ok : "#2A3D55", w: 4 }) + (k > 0 && k < 1 ? flow([610, y], [1090, 565], k / 0.45, F, { n: 1 }) : "") + G(t, 0.12 + i * 0.1, rect(230, y - 50, 380, 100, { r: 20, c: "#46627E", sw: 3, f: "#0B182A" }) + tx(262, y + 12, n, { s: 34, w: 700 }) + tx(580, y + 12, `${v} euros`, { s: 28, a: "end", c: C.mut })) })
   r += G(t, 0.3, glow(1340, 565, 330, F, 0.18 + 0.12 * mv) + rect(1090, 445, 500, 240, { r: 32, c: t > fin ? C.ok : F, sw: 4, f: "#14120F" }) + tx(1340, 515, "the sales of the day", { s: 30, a: "middle", c: C.mut }) + tx(1340, 620, `${Math.round(sum).toLocaleString("en-US")} euros`, { s: 72, w: 800, a: "middle", c: C.ink }))
   r += O(mv, T(1340, 780, back((t - q) / 0.5), pill(0, 0, "let us make that a flow", F, { a: "middle", s: 36 })))
   return r } },

 meet: { label: "DOVY-FLOW", tint: F, cap: [["meet", "Meet Dovy-Flow."], ["all", "Draw your flow, publish it,\nand it runs on its own."]],
  draw(t, A0, len) {
   const A = { ...A0, end: len }, a = A.all, up = io((t - a[0] + 1.15) / 0.7); let r = ""
   for (let i = 0; i < 3; i++) { const k = (t * 0.26 + i / 3) % 1; r += `<ellipse cx="960" cy="520" rx="${r1(200 + k * 760)}" ry="${r1(90 + k * 330)}" fill="none" stroke="${F}" stroke-width="2" opacity="${((1 - k) * 0.28 * (1 - up)).toFixed(3)}"/>` }
   r += glow(960, 500, 520, F, 0.34 * (1 - 0.75 * up) * out3(t / 0.8))
   const big = back((t - A.meet[0] + 0.2) / 0.7); if (up < 1) r += O(1 - up * 1.3, T(960, 520 - 210 * up, Math.max(0.01, big) * mix(1, 0.5, up), tx(0, 40, "Dovy-Flow", { s: 180, w: 800, a: "middle" })))
   if (t < a[0] - 1.2) return r
   r += H(t - a[0] + 1.1, `Dovy-Flow. ${em("Draw it, and it runs.", F)}`)
   // said and seen together: a step is dragged in and joined with a line, the flow is published, then it runs
   const b = a[0] - 0.6, pub = N(a, .38), go = N(a, .62), W = [800, 0, 1], cam = keys(t, [[b + 0.95, [760, 150, 1.3]], [pub - 0.05, W], [go - 0.1, W], [go + 0.45, [880, 280, 1.6]]], 1)
   const D = keys(t, [[b - 0.15, 2], [b + 0.55, 24], [b + 0.65, 106], [b + 1.2, 131], [pub, 309]]), P = keys(t, [[pub, 98.5], [pub + 0.45, 106], [go - 0.1, 107.5]]), Q = t < go + 1 ? keys(t, [[go, 59], [go + 1, 67.9]]) : keys(t, [[go + 1, 78], [A.end - 0.7, 86]])
   r += O(up, T(960, mix(760, 598, up), mix(0.84, 1, up), `<g transform="translate(-960 -598)">${t < pub ? rec("draw", D, ...WIN, cam) : rec("try", t < go ? P : Q, ...WIN, cam, { ptr: t < go })}</g>`))
   return r } },


 draw: { label: "DRAWN BY HAND", tint: F, cap: [["drag", "Drag a step onto the drawing: call a service,\nrun a query, or send a mail."], ["set", "Its settings open beside it, and a red mark\nsays what is missing."], ["pull", "Then pull a line to the next step,\nto say what waits for what."]],
  draw(t, A, len) {
   const d = A.drag, s = A.set, p = A.pull, u = keys(t, [[0.2, 0], [d[0] + 0.1, 2], [d[0] + 1.05, 24], [s[0] + 0.3, 25], [s[1] - 0.1, 50], [p[0] + 0.1, 106], [p[0] + 1.5, 131], [len - 0.9, 309]])
   const cam = keys(t, [[d[0], [800, 0, 1]], [d[0] + 0.9, [640, 200, 1.35]], [s[0] - 0.1, [640, 200, 1.35]], [s[0] + 0.7, [1330, 230, 1.6]], [s[1] - 0.2, [1330, 230, 1.6]], [p[0], [860, 220, 1.3]], [p[0] + 1.6, [860, 220, 1.3]], [p[0] + 2.6, [800, 0, 1]]], 1)
   let r = H(t, `Draw it ${em("with your mouse.", F)}`)
   r += G(t, 0.15, rec("draw", u, ...WIN, cam, { hi: [[147, .43, "#5A9CF5"], [204, .63, "#F5B73D"], [254, .82, "#3FC6D8"]].map(([y, f, c], i) => [276, y - 28, 206, 54, win1(t, N(d, f), i < 2 ? N(d, f + .16) : d[1] + 0.25, 0.2), c]) }))
   return r } },

 kinds: { label: "EVERY KIND OF STEP", tint: F, cap: [["many", "Every step can be of another kind. A service, a database,\na mail, or a question to a person."], ["dovy", "A script in Dovy, for your own logic, typed right there.\nIt reaches only what you allow. Or a program in Python."]],
  draw(t, A, len) {
   const m = A.many, d = A.dovy, q = [N(m, .4), N(m, .54), N(m, .68), N(m, .8), d[0], N(d, .82)]
   const py = t > q[5], u = py ? keys(t, [[q[5], 44], [q[5] + 0.5, 51]]) : t > d[0] - 0.15 ? keys(t, [[d[0] - 0.15, 52], [d[0] + 0.45, 66], [N(d, .3), 69], [N(d, .62), 83]]) : keys(t, [[q[0] - 0.4, 0], [q[0], 9], [q[1] - 0.35, 12], [q[1], 19], [q[2] - 0.35, 22], [q[2], 29], [q[3] - 0.35, 32], [q[3], 39]])
   const W = [800, 0, 1], P = [1330, 210, 1.55], cam = keys(t, [[d[0] + 0.4, W], [N(d, .26), P], [q[5] - 0.45, P], [q[5] + 0.2, W]], 1)
   let r = H(t, `One flow, ${em("every kind of step.", F)}`)
   r += G(t, 0.1, rec("kinds", u, 110, 262, 1700, 604, cam, { ptr: !(u > 69.5 && u < 84) }))
   // the kinds, one after the other
   ;[["a service", "#5A9CF5"], ["a database", "#F5B73D"], ["a mail", "#3FC6D8"], ["a question", F], ["a Dovy script", "#2FCE86"], ["Python", "#AB86EA"]].forEach(([n, c], i) => { const on = t > q[i] && (i == 5 || t < q[i + 1]), k = back((t - q[i] + 0.15) / 0.4), x = [215, 455, 675, 900, 1200, 1465][i]; if (k > 0) r += T(x, 905, k * (on ? 1.06 : 0.95), O(on ? 1 : 0.6, rect(-(n.length * 9.5 + 26), -29, n.length * 19 + 52, 58, { r: 29, c, sw: on ? 4 : 2.5, f: mixc("#0A1626", c, on ? 0.3 : 0.08) }) + tx(0, 10, n, { s: 29, w: 700, a: "middle" }))) })
   return r } },

 try: { label: "TRIED, THEN PUBLISHED", tint: F, cap: [["when", "Choose when it runs, and try it, before anyone depends on it.\nEvery step shows its state, right on the drawing."], ["pub", "It works? Publish it.\nFrom now on, it runs on its own."]],
  draw(t, A, len) {
   const w = A.when, p = A.pub, u = keys(t, [[0.3, 0], [w[0] + 0.1, 14], [N(w, .3), 50], [N(w, .42), 59], [N(w, .72), 69], [N(w, .82), 77], [N(w, .97), 87], [p[0] + 0.1, 98], [N(p, .42), 106], [N(p, .5), 107.5]])
   const W = [800, 0, 1], cam = keys(t, [[w[0], W], [w[0] + 0.7, [1330, 230, 1.45]], [N(w, .26), [1330, 230, 1.45]], [N(w, .36), W], [p[0], W], [p[0] + 0.7, [1330, 0, 1.4]], [N(p, .6), [1330, 0, 1.4]], [N(p, .75), W]], 1)
   const strip = clamp((t - N(w, .42)) / 0.4) * (1 - clamp((t - p[0]) / 0.4))
   let r = H(t, `Try it. ${em("Then publish it.", F)}`)
   r += G(t, 0.1, rec("try", u, ...WIN, cam, { strip }))
   return r } },

 both: { label: "DRAWING AND SCRIPT", tint: "#2FCE86", cap: [["code", "While you draw, the same flow is written beside it,\nas a script."]],
  draw(t, A, len) {
   const c = A.code, u = keys(t, [[0.25, 4], [1.15, 28], [1.35, 34], [1.75, 66], [2.05, 70], [3.05, 101], [3.45, 111], [4.4, 135], [len - 0.2, 143]]), i = Math.floor(u)
   // the drawing on the left, its script on the right: two parts of the same page
   let r = H(t, `You draw, ${em("the script is written.", "#2FCE86")}`)
   r += G(t, 0.1, rec("both", u, 110, 262, 990, 672, [702, 0, 1.83]))
   r += G(t, 0.2, rec("both", u, 1124, 262, 686, 672, [1362, i < 27 || i >= 149 ? 270 : 700, 3.64], { ptr: false, c: "#2FCE86" }))
   return r } },

 script: { label: "WRITTEN AS A SCRIPT", tint: "#2FCE86", cap: [["open", "Need more? Open the code editor, to change your flow\nor write a new one from zero."], ["shop", "Here, every shop has its step. Add a shop to the list,\nand one more step appears."], ["bad", "And if you make a mistake,\nyou see it at its line."]],
  draw(t, A, len) {
   const w = A.open, s = A.shop, b = A.bad, u = keys(t, [[N(w, .68), 1], [N(w, .82), 17], [N(s, .3), 114], [N(s, .45), 115], [N(s, .8), 126], [b[0] - 0.2, 128], [N(b, .55), 136.9], [b[1] + 0.55, 137], [b[1] + 1, 139], [b[1] + 1.4, 160], [len - 0.4, 182]])
   const cam = keys(t, [[N(w, .75), [800, 0, 1]], [N(w, .95), [905, 0, 1.25]]], 1), strip = clamp((t - b[0] + 0.3) / 0.4)
   let r = H(t, `Or write it, ${em("and the drawing follows.", "#2FCE86")}`)
   // first the flow that was drawn, opened and changed in the code editor, then a new one from zero
   const zero = N(w, .67); if (t < zero) return r + G(t, 0.1, rec("both", keys(t, [[0.2, 144], [N(w, .3), 158.5], [N(w, .36), 165], [zero, 227]]), ...WIN, [800, 0, 1]))
   r += G(t, 0.1, rec("script", u, ...WIN, cam, { strip, ptr: !(u > 18 && u < 114) && !(u > 128 && u < 139) }))
   return r } },

/*REC*/
 back: { label: "VERSIONS", tint: "#B79CFF", cap: [["ver", "Change a flow while it is at work. The runs that have started\nfinish with their own version, and you can always go back to an older one."]],
  draw(t, A) {
   const v = A.ver, V = "#B79CFF", ch = N(v, .16), bk = N(v, .72)
   let r = H(t, `Change it ${em("while it works.", V)}`)
   const run = (y, n, a, d, vn, c, S) => { let g = tx(570, y - 82, n, { s: 30, w: 700 }) + pill(850, y - 108, `version ${vn}`, c, { s: 24 }); S.forEach((s, i) => { const x = 700 + i * 320, b = a + i * d; g += (i ? link([x - 190, y], [x - 130, y], io((t - b) / 0.3), t) : "") + step(x, y, 260, s, sta(t, b, b + d * 0.92), t, { k: (t - b) / (d * 0.92), s: 28 }) }); return g }
   r += G(t, 0.3, run(455, "a run has started", ch - 0.4, 1.25, 1, "#7CB8FF", ["orders", "total", "mail"]))
   r += G(t, ch + 0.7, run(715, "the next run", ch + 1.4, 0.6, 2, V, ["orders", "refunds", "total", "mail"]))
   r += G(t, 0.2, rect(110, 300, 360, 480, { r: 26, c: "#2A3D55", sw: 2.5, f: "#0A1626" }) + tx(145, 360, "Versions", { s: 34, w: 800 }))
   ;[[1, "#7CB8FF", 0.4, "orders, total, mail"], [2, V, ch + 0.1, "with the refunds"]].forEach(([n, c, q, s], i) => { const cur = t > bk + 0.4 || t < ch + 0.1 ? n == 1 : n == 2; r += G(t, q, rect(135, 395 + i * 165, 310, 135, { r: 18, c: cur ? c : "#2A3D55", sw: cur ? 3.5 : 2, f: mixc("#0A1626", c, cur ? 0.14 : 0.03) }) + tx(160, 445 + i * 165, `version ${n}`, { s: 30, w: 700 }) + tx(160, 488 + i * 165, s, { s: 23, c: C.mut }) + (cur ? tx(425, 418 + i * 165, "in use", { s: 21, a: "end", c }) : "")) })
   // first the change itself, in the real page, and at the end the way back to an older version
   const c0 = N(v, .29), k0 = io((t - c0) / 0.5), k1 = io((t - bk + 0.9) / 0.6)
   if (k0 < 1 || k1 > 0) { const h = H(t, `Change it ${em("while it works.", V)}`), mid = r.slice(h.length)
     r = h + O(k0 * (1 - k1), mid)
     if (k0 < 1) r += O((1 - k0) * clamp((t - 0.1) / 0.3), rec("versions", keys(t, [[0.1, 8], [v[0] + 0.2, 12], [N(v, .17), 23], [N(v, .26), 31.5]]), ...WIN, keys(t, [[N(v, .1), [1330, 230, 1.5]], [N(v, .2), [1330, 0, 1.5]]], 1)))
     if (k1 > 0) r += O(k1, rec("versions", keys(t, [[bk - 0.3, 33], [bk + 0.7, 42], [bk + 1.6, 47], [bk + 2.2, 50.5], [bk + 2.8, 53]]), ...WIN, [1330, 0, 1.55])) }
   return r } },

 air: { label: "BESIDE AIRFLOW", tint: F, cap: [["air", "Airflow's own interface shows the flows, starts them, and runs past dates.\nBut a new flow is a Python file, that someone must write and install."], ["here", "Here, you draw it, and it is ready."]],
  draw(t, A) {
   const a = A.air, h = A.here, GR = "#8FA6BF", on = io((t - h[0] + 0.1) / 0.4)
   let r = H(t, `A new flow, ${em("drawn, and ready.", F)}`)
   ;[["Airflow 3.4.1, its own interface", 110, GR], ["Dovy-Flow", 1000, F]].forEach(([n, x, c], i) => { r += G(t, 0.25 + i * 0.12, (i ? glow(x + 405, 560, 420, c, 0.22 * on) : "") + rect(x, 290, 810, 560, { r: 30, c, sw: 3 + 1.5 * i * on, f: "#0A1626" }) + tx(x + 40, 352, n, { s: 36, w: 800, c: i ? F : C.ink })) })
   ;["see the flows", "start a run", "run past dates"].forEach((s, i) => [110, 1000].forEach((x, j) => { const q = N(a, [.14, .28, .38][i]) + j * 0.1; r += O(j ? 1 - on : 1, G(t, q, check(x + 45, 422 + i * 66, C.ok, out3((t - q) / 0.35), 1.15) + tx(x + 100, 433 + i * 66, s, { s: 31 }))) }))
   const three = (X, q, d, c, S, last, Y = 762) => S.map((s, i) => { const x = X + i * 250, k = back((t - q - i * d) / 0.45); return (i ? line(x - 143, Y, x - 107, Y, { c, w: 4, k: io((t - q + 0.1 - i * d) / 0.3) }) : "") + (k > 0 ? T(x, Y, k, rect(-103, -42, 206, 84, { r: 18, c, sw: 3, f: last && i == 2 ? "#5A3322" : mixc("#0A1626", c, 0.08) }) + tx(0, 10, s, { s: 26, w: 700, a: "middle", m: s.includes(".") })) : "") }).join("")
   r += G(t, N(a, .52), line(150, 616, 880, 616, { c: "#22364E", w: 2 }) + tx(150, 668, "a new flow", { s: 31, w: 700 })) + three(265, N(a, .62), 0.75, GR, ["sales.py", "write it", "install it"])
   // it is made on the page, while it is said
   const e = N(h, .62), D = keys(t, [[h[0] - 0.1, 2], [h[0] + 0.45, 24], [h[0] + 0.55, 106], [h[0] + 1, 131], [e, 309]]), P = keys(t, [[e, 98.5], [e + 0.6, 106], [e + 1, 107.5]])
   if (on > 0) r += O(on, t < e ? rec("draw", D, 1030, 372, 750, 362, [800, 170, 1.25], { c: "#4A3328" }) : rec("try", P, 1030, 372, 750, 362, keys(t, [[e, [800, 170, 1.25]], [e + 0.4, [1330, 60, 1.6]]], 1), { c: "#4A3328" }))
   r += three(1155, h[0] + 0.2, 0.55, F, ["draw it", "publish it", "it runs"], 1, 798)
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

 web: { label: "WATCHED LIVE", tint: F, cap: [["see", "You follow everything as it happens: what is running,\nwhat is waiting, and what has failed."], ["run", "Open a run, and every step shows its time,\nits result, or its error."], ["who", "And you decide who may look, who may start a run,\nand who may make flows."]],
  draw(t, A) {
   const s = A.see, u = A.run, w = A.who, sw = io((t - u[0] + 0.25) / 0.5), pw = io((t - w[0] + 0.2) / 0.6)
   let r = H(t, `Watched ${em("as it happens.", F)}`)
   const x = mix(350, 110, pw), W = mix(1220, 1180, pw), h = W * 9 / 16, y = 262
   if (sw < 1) r += O(1 - sw, shot(t, 0.2, "overview", x, y - 2, W, h * 0.95, { fy: 0 }))
   if (sw > 0) r += O(sw, shot(t, u[0] - 0.4, "live-03", x, y - 2, W, h * 0.95, { z: 1.2, fx: 0.85, fy: 0.6 * io((t - N(u, .4)) / 0.9), seq: [["live-05", N(u, .24)], ["live-08", N(u, .4)], ["live-09", N(u, .54)], ["failed", N(u, .72)]] }))
   if (sw < 1) [[158, "#5A9CF5", .46], [357, F, .64], [555, "#FB6A6A", .82]].forEach(([X, c, f], i) => { const q = N(s, f), k = win1(t, q, i < 2 ? N(s, f + .18) : u[0] - 0.3, 0.25); if (k > 0) r += O(k, rect(x + X * W / 960 - 4, y + 42 + 68 * W / 960 - 4, 190 * W / 960 + 8, 75 * W / 960 + 8, { r: 14, c, sw: 5, f: c, fo: 0.1 })) })
   // the pointer opens a run
   { const k = io((t - u[0] + 1.1) / 0.8), px = mix(x + W * 0.62, x + W * 0.83, k), py = mix(y + h * 0.7, y + h * 0.45, k), hit = win1(t, u[0] - 0.3, u[0], 0.15); if (k > 0 && sw < 1) r += O(1 - sw, (hit > 0 ? `<circle cx="${r1(px)}" cy="${r1(py)}" r="24" fill="${F}" opacity="${(0.4 * hit).toFixed(2)}"/>` : "") + T(px, py, 1.15, POINTER)) }
   if (pw > 0) [["guest", "may look", C.mut, false, .2], ["tom", "may start a run", "#7CB8FF", false, .45], ["ana", "may make flows", C.ok, true, .72]].forEach(([n, d, c, k, f], i) => { r += G(t, N(w, f), rect(1330, 300 + i * 190, 480, 160, { r: 26, c, sw: 3, f: "#0A1626" }) + T(1408, 372 + i * 190, 0.72, person(0, 0, c, "")) + tx(1475, 372 + i * 190, n, { s: 36, w: 800 }) + tx(1475, 412 + i * 190, d, { s: 25, c: C.mut }) + (k === null ? lock(1766, 372 + i * 190, 0.8, c) : check(1748, 372 + i * 190, k ? c : c, out3((t - N(w, f) - 0.2) / 0.3), 1))) })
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



 many: { label: "RESILIENT", tint: C.ok, cap: [["two", "The machines share the steps,\nand there is no master."], ["die", "One dies in the middle of a step. Thirty seconds later,\nanother one takes the step, and the run finishes."]],
  draw(t, A) {
   const w = A.two, d = A.die, Y = [370, 560, 750], NM = ["sales", "stock", "orders"], up = [0.1, 0.2, 0.3], sh = N(w, .2), sd = N(w, .92), die = N(d, .1), take = N(d, .56), dn = N(d, .86), dead = io((t - die) / 0.2), mv = io((t - take) / 0.55)
   let r = H(t, `No single point ${em("of failure.", C.ok)}`), g = ""
   Y.forEach((y, m) => { const off = m == 0 ? dead : 0
     g += G(t, 0.1 + m * 0.08, T(m == 0 ? shake(t, die) : 0, 0, 1, rect(110, y - 86, 1080, 172, { r: 28, c: off > 0.5 ? C.red : m == 1 && mv > 0.5 ? C.ok : "#46627E", sw: 4, f: off > 0.5 ? "#150C13" : "#0B182A" }) + lights(146, y - 34, t, C.ok, off) + tx(196, y - 25, `machine ${m + 1}`, { s: 30, w: 700, c: off > 0.5 ? C.mut : C.ink })
       + O(1 - off, T(232, y + 38, Math.max(0.01, back((t - up[m]) / 0.4)), pill(0, -20, "Dovy-Flow", C.ok, { a: "middle", s: 24 }))) + (m == 0 ? O(dead, pill(232, y + 18, "stopped", C.red, { a: "middle", s: 24 })) : "")))
     const a = sh + m * 0.12, b = sd - 0.2 + m * 0.14; g += G(t, a - 0.2, O(m ? 1 : 1 - 0.75 * dead, step(560, y, 330, NM[m], sta(t, a, b), t, { k: (t - a) / (b - a), s: 30 }))) })
   const pk = t < die ? 0.55 * clamp((t - sd - 0.1) / (die - sd - 0.1)) : t < take + 0.4 ? 0.55 : clamp((t - take - 0.4) / (dn - take - 0.4)), lost = dead > 0.5 && mv < 0.5
   g += G(t, sd, step(960, mix(Y[0], Y[1], mv), 380, "pay", lost ? "lost" : t > dn ? "ok" : "run", t, { k: pk, s: 30, word: lost ? "nobody works on it" : mv > 0.5 && t < dn ? "again, from its start" : undefined, dx: mv ? 0 : shake(t, die) }))
   g += G(t, dn + 0.15, step(960, Y[2], 380, "mail", sta(t, dn + 0.2, dn + 1), t, { k: (t - dn - 0.2) / 0.8, s: 30 }))
   const row = m => t > sd - 0.2 + m * 0.14 ? ["succeeded", C.ok] : t > sh + m * 0.12 ? [`machine ${m + 1}`, RUN] : ["waiting", "#64748B"]
   g += G(t, 0.25, glow(1550, 560, 300, C.teal, 0.25) + drum(1550, 560, 340, 420, C.teal, { f: "#0B1C2E", top: "#12304A" }) + tx(1550, 352, "your database", { s: 30, w: 800, a: "middle" }) + [["sales", ...row(0)], ["stock", ...row(1)], ["orders", ...row(2)], ["pay", ...(t < sd ? ["waiting", "#64748B"] : t > dn ? ["succeeded", C.ok] : mv > 0.5 ? ["machine 2", RUN] : dead > 0.5 ? ["no news", C.red] : ["machine 1", RUN])], ["mail", ...(t > dn + 1 ? ["succeeded", C.ok] : t > dn + 0.2 ? ["machine 3", RUN] : ["waiting", "#64748B"])]].map(([n, s, c], i) => rect(1398, 422 + i * 61, 304, 53, { r: 12, c: mixc("#22303A", c, 0.6), sw: 2, f: "#081423" }) + tx(1416, 457 + i * 61, n, { s: 25, w: 700 }) + tx(1686, 457 + i * 61, s, { s: 22, a: "end", c })).join(""))
   g += O(win1(t, die + 0.4, take + 0.1), pill(1550, 806, `no news for ${Math.round(30 * clamp((t - die - 0.3) / (take - die - 0.4)))} s`, C.red, { a: "middle", s: 28 }))
   g += Y.map((y, m) => m == 0 && dead > 0.5 ? line(1190, y, 1378, 460 + m * 100, { c: "#5A2A35", w: 4, d: "4 12" }) : line(1190, y, 1378, 460 + m * 100, { c: "#27506B", w: 4 }) + flowL([1190, y], [1378, 460 + m * 100], t * 1.6 + m * .4, C.teal)).join("")
   return r + g } },

 node: { label: "RESILIENT", tint: C.teal, cap: [["node", "The database can lose a machine too. With Dovy-DB on three nodes,\nthe others go on, and so do your runs."]],
  draw(t, A) {
   const v = A.node, die = N(v, .27), els = N(v, .55), go = N(v, .82), dead = io((t - die) / 0.2), nw = io((t - els) / 0.4)
   let r = H(t, `The database too: ${em("the runs go on.", C.teal)}`)
   const P = [[1130, 400], [1530, 740], [780, 740]], q = (i, j) => { const off = dead > 0.5 && (i == 0 || j == 0); return line(...P[i], ...P[j], { c: off ? "#5A2A35" : "#27506B", w: 5, d: off ? "4 14" : undefined }) + (off ? "" : flowL(P[i], P[j], t * 1.4 + i * .3, C.teal)) }
   r += G(t, 0.2, q(0, 1) + q(0, 2) + q(1, 2))
   r += nw < 0.5 ? line(510, 465, 995, 400, { c: dead > 0.5 ? "#5A2A35" : "#27506B", w: 5, d: dead > 0.5 ? "4 14" : undefined }) + (dead > 0.5 ? "" : flowL([510, 465], [995, 400], t * 1.6, C.teal)) : wire([510, 465], [1400, 660], { c: C.ok, w: 5 }) + flow([510, 465], [1400, 660], t, C.ok, { n: 2, v: 0.9 })
   P.forEach(([x, y], i) => { const off = i == 0 ? dead : 0, lead = i == 0 ? 1 - dead : i == 1 ? nw : 0, c = off > 0.5 ? C.red : C.teal
     r += G(t, 0.1 + i * 0.1, T(x + (i ? 0 : shake(t, die)), y, 1, glow(0, 0, 200, c, 0.18 + 0.2 * lead) + drum(0, 0, 270, 190, c, { f: off > 0.5 ? "#150C13" : "#0B1C2E", top: off > 0.5 ? "#2A141C" : "#12304A" }) + tx(0, 24, `node ${i + 1}`, { s: 32, w: 800, a: "middle", c: off > 0.5 ? C.mut : C.ink }) + O(lead, tx(0, 62, "leads", { s: 25, a: "middle", c: F })) + (i == 0 ? O(dead, tx(0, 62, "stopped", { s: 25, a: "middle", c: C.red })) : ""))) })
   const S = ["sales", "total", "mail"], at = [[0.3, die - 0.2], [die - 0.1, go - 0.1], [go, go + 0.8]]
   r += G(t, 0.15, rect(110, 300, 400, 540, { r: 30, c: "#46627E", sw: 4, f: "#0B182A" }) + tx(150, 356, "a run of your flow", { s: 31, w: 800 }) + S.map((n, i) => (i ? link([310, 372 + i * 145], [310, 413 + i * 145], io((t - at[i][0]) / 0.3), t) : "") + step(310, 465 + i * 145, 320, n, sta(t, ...at[i]), t, { k: (t - at[i][0]) / (at[i][1] - at[i][0]), s: 30, word: i == 1 && t > die + 0.2 && t < els + 0.2 ? "waits a moment" : undefined })).join(""))
   return r } },

 pay: { label: "RESILIENT", tint: C.ok, cap: [["pay", "And when a step writes to that same database, its work\nand its end can be saved together. One payment, never two."]],
  draw(t, A) {
   const p = A.pay
   let r = H(t, `Saved together. ${em("One payment, never two.", C.ok)}`)
   let g = ""; const tx0 = N(p, .28), c1 = N(p, .62), two = N(p, .74), fc = t > c1 ? C.ok : "#46627E"
     g += G(t, p[0], win(110, 330, 780, 440, "the step “pay”", code(145, 440, `run.commit(db) {\n    db.execute(\n        "insert into payments\n         values (?, ?)", ...)?\n    Ok(120)\n}`, { s: 29, lh: 54, w: 725, n: (t - p[0]) * 90, hl: { 0: [C.ok, win1(t, tx0, 1e9)], 1: [C.teal, win1(t, tx0, c1)], 2: [C.teal, win1(t, tx0, c1)], 3: [C.teal, win1(t, tx0, c1)] } })))
     g += G(t, p[0] + 0.15, `<rect x="980" y="330" width="830" height="440" rx="34" fill="#0A1626" fill-opacity="0.6" stroke="${fc}" stroke-width="4"${t > c1 ? "" : ` stroke-dasharray="18 12" stroke-dashoffset="${r1(-t * 26)}"`}/><rect x="1235" y="306" width="320" height="50" rx="25" fill="#071222" stroke="${fc}" stroke-width="3"/>` + tx(1395, 340, "one transaction", { s: 26, w: 700, a: "middle", c: t > c1 ? C.ok : C.mut }))
     ;[["payment", "120 euros", C.teal, 1190], ["end of the step", "pay: succeeded", F, 1600]].forEach(([n, s, c, x], i) => { const k = back((t - tx0 - i * 0.35) / 0.5); if (k > 0) g += T(x, 545, k, glow(0, 0, 200, c, 0.3) + rect(-180, -90, 360, 180, { r: 24, c: t > c1 ? C.ok : c, sw: 3.5, f: "#0B1A2B" }) + tx(0, -8, n, { s: 36, w: 800, a: "middle" }) + tx(0, 36, s, { s: 26, a: "middle", c: C.mut })) })
     g += O(io((t - c1) / 0.3), T(1395, 545, back((t - c1) / 0.4), `<circle r="30" fill="#0B2A1C" stroke="${C.ok}" stroke-width="4"/>` + check(-13, 2, C.ok, 1, 0.95))) + O(win1(t, tx0 + 0.6, c1), pill(1395, 690, "both, or neither", C.warn, { a: "middle", s: 26 })) + O(io((t - c1) / 0.3), pill(1395, 690, "saved together", C.ok, { a: "middle", s: 26 }))
     g += G(t, two, T(960, 860, 1, tx(-20, 0, "payments:", { s: 40, w: 600, a: "end", c: C.mut }) + tx(10, 4, "1", { s: 62, w: 800, c: C.ok })))
   return r + g } },

 home: { label: "SMALL OR LARGE", tint: C.teal, cap: [["small", "For a small job, there is nothing more to install.\nIt runs inside your own program, with one database."], ["big", "For a company, it is a service of its own, on several machines,\nwith a replicated database. And the flows stay the same."]],
  draw(t, A) {
   const a = A.small, b = A.big, one = N(a, .55), d1 = N(a, .82), svc = N(b, .22), mc = N(b, .4), db = N(b, .6), same = N(b, .84), dim = io((t - b[0]) / 0.4) * (1 - io((t - same) / 0.4))
   let r = H(t, `Small or large, ${em("the same flows.", C.teal)}`)
   const flowMini = (cx, y, c, q) => { const S = [["sales", -150], ["total", 0], ["mail", 150]]; return S.map(([n, x], i) => { const k = clamp((t - q - i * 0.45) / 0.4), on = k >= 1; return (i ? line(cx + x - 88, y, cx + x - 62, y, { c: on ? C.ok : "#46627E", w: 4 }) : "") + rect(cx + x - 60, y - 24, 120, 48, { r: 12, c: on ? C.ok : k > 0 ? RUN : "#46627E", sw: 2.5, f: mixc("#0A1626", on ? C.ok : RUN, 0.1) }) + tx(cx + x, y + 9, n, { s: 24, w: 700, a: "middle" }) }).join("") }
   // small use: one program, one database
   r += O(1 - 0.55 * dim, G(t, 0.1, rect(110, 290, 640, 560, { r: 30, c: C.teal, sw: 4, f: "#0A1B2A", fo: 0.75 }) + tx(150, 348, "for a small job", { s: 34, w: 800 })
     + rect(160, 380, 540, 250, { r: 22, c: "#46627E", sw: 3, f: "#0B182A" }) + lights(188, 414, t, C.ok) + tx(236, 423, "your own program", { s: 28, w: 700 })) + G(t, one, rect(190, 450, 480, 152, { r: 18, c: F, sw: 3, f: "#24160F" }) + tx(430, 494, "Dovy-Flow", { s: 30, w: 800, a: "middle", c: F }) + flowMini(430, 552, F, one + 0.4)))
     + (t > d1 - 0.1 ? O(1 - 0.55 * dim, line(430, 630, 430, 690, { c: "#7C6BB5", w: 4, k: io((t - d1) / 0.3) }) + T(430, 746, Math.max(0.01, back((t - d1) / 0.45)), drum(0, 0, 230, 110, "#B79CFF", { f: "#0B1626", top: "#251F3A" }) + tx(0, 34, "SQLite", { s: 30, w: 700, a: "middle" }))) : "")
   // a company: a service of its own, several machines, a replicated database
   r += G(t, b[0], rect(800, 290, 1010, 560, { r: 30, c: F, sw: 4, f: "#0A1B2A", fo: 0.75 }) + tx(840, 348, "for a company", { s: 34, w: 800 }))
   for (let m = 0; m < 3; m++) { const q = m ? mc + (m - 1) * 0.18 : svc, k = back((t - q) / 0.45), X = 985 + m * 320; if (k <= 0) continue
     r += T(X, 480, k, rect(-145, -100, 290, 200, { r: 22, c: "#46627E", sw: 3, f: "#0B182A" }) + lights(-120, -66, t + m, C.ok) + tx(-74, -57, `machine ${m + 1}`, { s: 26, w: 700, c: C.mut }) + rect(-118, -30, 236, 106, { r: 18, c: F, sw: 3, f: "#24160F" }) + tx(0, 14, "Dovy-Flow", { s: 30, w: 800, a: "middle", c: F }) + tx(0, 50, "its own service", { s: 22, a: "middle", c: C.mut })) }
   for (let m = 0; m < 3; m++) { const q = db + m * 0.14, k = back((t - q) / 0.45), X = 985 + m * 320; if (k <= 0) continue
     r += line(X, 580, X, 676, { c: "#27506B", w: 4, k: io((t - q) / 0.3) }) + (m && k > 0.9 ? line(X - 205, 750, X - 115, 750, { c: C.teal, w: 4 }) + flowL([X - 205, 750], [X - 115, 750], t * 1.2 + m * .3, C.teal) : "") + T(X, 736, k, glow(0, 0, 150, C.teal, 0.25) + drum(0, 0, 230, 110, C.teal, { f: "#0B1626", top: "#12304A" }) + tx(0, 34, `copy ${m + 1}`, { s: 28, w: 700, a: "middle" })) }
   r += O(io((t - same) / 0.35), T(775, 880, back((t - same) / 0.45), pill(185, 0, "the same flows in both", C.ok, { a: "middle", s: 27 })))
   return r } },
 code: { label: "CHECKED STEPS", tint: "#82AAFF", cap: [["write", "And developers can write their flows in Dovy, in their own program.\nMisspell a step, and it does not compile."]],
  draw(t, A) {
   const w0 = A.write, w = [w0[0], N(w0, .6)], y = [N(w0, .62), w0[1] + 0.6], B = "#82AAFF", ed = y[0] + 0.05, er = N(y, .3), fixd = 1e9, loop = 1e9
   const del = clamp((t - ed) / 0.15), last = t > ed ? (del < 1 ? "total" : "totl") : "total"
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

 close: { label: "DOVY-FLOW", tint: F, cap: [["name", "Dovy-Flow. Draw your work, and it finishes, whatever crashes."], ["try", "Follow it, at dovy.cc."]],
  draw(t, A) {
   const tr = A.try[0]; let r = ""
   for (let m = 0; m < 6; m++) { const y = 262 + m * 122, v = (m % 2 ? -1 : 1) * (0.32 + 0.07 * m), W = 250, s = t * v + m * 3.7, f = Math.floor(s); r += O(0.21 * fade(t, 0.05 * m), Array.from({ length: 11 }, (_, i) => { const n = f + i, x = (n - s) * W - 60, k = KIND[((n % 3) + 3) % 3]; const s0 = (((n * 7 + m * 3) % 9) + 9) % 9, st = s0 > 6 ? "run" : s0 > 4 ? "wait" : "ok"; return step(x, y, 210, NAMES[(((n * 5 + m) % 7) + 7) % 7], st, t, { h: 84, s: 27 }) }).join("")) }
   r += `<radialGradient id="dkk"><stop offset="0" stop-color="#050C18" stop-opacity="0.97"/><stop offset="0.62" stop-color="#050C18" stop-opacity="0.9"/><stop offset="1" stop-color="#050C18" stop-opacity="0"/></radialGradient><ellipse cx="960" cy="530" rx="900" ry="400" fill="url(#dkk)"/>` + glow(960, 470, 480, F, 0.3)
   r += T(960, 480, 0.9 + 0.1 * clamp(back((t - 0.2) / 0.7)), G(t, 0.2, tx(0, 8, "Dovy-Flow", { s: 178, w: 800, a: "middle" }))) + G(t, A.name[0] + 1.1, `<text x="960" y="590" font-size="54" font-weight="600" text-anchor="middle" fill="${C.ink}">Draw your work, and it finishes, ${em("whatever crashes.", F)}</text>`)
   if (DEV) r += G(t, tr - 0.1, pill(960, 618, "in development", C.warn, { a: "middle", s: 27 }))
   r += G(t, tr + 0.5, rect(740, 706, 440, 104, { c: C.teal, r: 52, sw: 3, f: "#081423" }) + tx(960, 776, "dovy.cc", { s: 56, w: 800, a: "middle", c: C.teal }))
   return r } } }
function flowL(p, q, t, c) { const k = ((t * 0.5) % 1 + 1) % 1, o = Math.min(1, Math.min(k, 1 - k) * 6); return `<circle cx="${r1(mix(p[0], q[0], k))}" cy="${r1(mix(p[1], q[1], k))}" r="6" fill="${c}" opacity="${o.toFixed(2)}"/>` }
const NAMES = ["orders", "total", "report", "stock", "mail", "prices", "invoices"]
// The real pages. A page is a picture of 1600 x 900 (at twice the size), shown in a window; `z` zooms in on (fx, fy).
const PAGE = { approve: [438.6, 561] }
function shot(t, a, name, x, y, w, h, o = {}) { const ih = h - 44, z = o.z || 1, iw = w, full = w * 9 / 16 * z, id = "sh" + name, im = n => `<image href="ui/${n}.png" x="${r1(x - (iw * z - iw) * (o.fx ?? 0.5))}" y="${r1(y + 44 - Math.max(0, full - ih) * (o.fy ?? 0.5))}" width="${r1(iw * z)}" height="${r1(full)}" preserveAspectRatio="xMidYMin slice"/>`
  return G(t, a, `<rect x="${r1(x)}" y="${r1(y)}" width="${r1(w)}" height="${r1(h)}" rx="18" fill="#0E1626" stroke="#2A3D55" stroke-width="2.5"/>` + [0, 1, 2].map(i => `<circle cx="${r1(x + 26 + i * 22)}" cy="${r1(y + 22)}" r="6.5" fill="${["#FF5F57", "#FEBC2E", "#28C840"][i]}"/>`).join("") + `<clipPath id="${id}"><path d="M${r1(x + 2)} ${r1(y + 44)}H${r1(x + w - 2)}V${r1(y + h - 18)}a16 16 0 0 1 -16 16H${r1(x + 18)}a16 16 0 0 1 -16 -16Z"/></clipPath><g clip-path="url(#${id})">${im(name)}${(o.seq || []).map(([n, q]) => t > q ? O(io((t - q) / 0.12), im(n)) : "").join("")}</g>`) }
const POINTER = `<path d="M0 0V34L9 26L15 40L22 37L16 24H28Z" fill="#fff" stroke="#071222" stroke-width="2.5" stroke-linejoin="round"/>`
// A recording of the real editor: frame u of a part, in a window at (x, y). cam = [cx, cy, zoom]: the point of the page
// (1600 x 900) in the middle of the window. The pointer is drawn here, from the positions kept with the recording.
function rec(part, u, x, y, w, h, cam = [800, 0, 1], o = {}) { const L = REC[part] || REC.kinds, i = Math.max(0, Math.min(L.length - 1, Math.floor(u))), j = Math.min(L.length - 1, i + 1), k = clamp(u - i), ih = h - 44, s = w / 1600 * cam[2]
  const X = clamp2(x + w / 2 - cam[0] * s, x + w - 1600 * s, x), Y = clamp2(y + 44 + ih / 2 - cam[1] * s, y + h - 900 * s, y + 44), id = "rc" + part + Math.round(x)
  const jump = Math.hypot(L[j][1] - L[i][1], L[j][2] - L[i][2]) > 160 ? 0 : k, mx = mix(L[i][1], L[j][1], jump), my = mix(L[i][2], L[j][2], jump)
  // o.strip: the line under the page (its state, questions, mistakes), kept in sight at the foot of the window, as in a lower window
  const st = o.strip || 0, z = 1.55, sy = y + h - 80, SX = x + 26 - 262 * z, SY = sy + 40 - 842 * z, into = st * clamp((my - 560) / 240), px = mix(X + mx * s, SX + mx * z, into), py = mix(Y + my * s, SY + my * z, into)
  return `<rect x="${x}" y="${y}" width="${w}" height="${h}" rx="18" fill="#0E1626" stroke="${o.c || "#33496A"}" stroke-width="3"/>` + [0, 1, 2].map(n => `<circle cx="${x + 26 + n * 22}" cy="${y + 22}" r="6.5" fill="${["#FF5F57", "#FEBC2E", "#28C840"][n]}"/>`).join("")
    + `<clipPath id="${id}"><path d="M${x + 2} ${y + 44}H${x + w - 2}V${y + h - 18}a16 16 0 0 1 -16 16H${x + 18}a16 16 0 0 1 -16 -16Z"/></clipPath><g clip-path="url(#${id})"><image href="rec/${part}/${L[i][0]}" x="${X.toFixed(2)}" y="${Y.toFixed(2)}" width="${(1600 * s).toFixed(2)}" height="${(900 * s).toFixed(2)}" preserveAspectRatio="none"/>`
    + (st > 0 ? `<clipPath id="${id}s"><rect x="${x + 2}" y="${sy}" width="${w - 4}" height="80"/></clipPath><g opacity="${st}"><g clip-path="url(#${id}s)"><rect x="${x}" y="${sy}" width="${w}" height="80" fill="#0D1220"/><image href="rec/${part}/${L[i][0]}" x="${SX}" y="${SY}" width="${1600 * z}" height="${900 * z}" preserveAspectRatio="none"/></g><rect x="${x}" y="${sy - 1}" width="${w}" height="2" fill="#253049"/></g>` : "")
    + (o.hi || []).map(([hx, hy, hw, hh, k, c]) => k > 0 ? `<rect x="${r1(X + hx * s)}" y="${r1(Y + hy * s)}" width="${r1(hw * s)}" height="${r1(hh * s)}" rx="14" fill="${c}" fill-opacity="0.14" stroke="${c}" stroke-width="4" opacity="${k.toFixed(3)}"/>` : "").join("")
    + (o.ptr === false ? "" : (L[i][3] ? `<circle cx="${r1(px)}" cy="${r1(py)}" r="22" fill="${F}" opacity="0.35"/>` : "") + T(px, py, 1.15, POINTER)) + `</g>` }
function clamp2(v, a, b) { return Math.max(a, Math.min(b, v)) }
// Values between points of time: [[t, v], ...]; v a number or a list. `ease` for a camera, straight for a recording.
function keys(t, K, ease) { if (t <= K[0][0]) return K[0][1]; for (let i = 1; i < K.length; i++) if (t < K[i][0]) { let k = (t - K[i - 1][0]) / (K[i][0] - K[i - 1][0]); if (ease) k = io(k); const a = K[i - 1][1], b = K[i][1]; return Array.isArray(a) ? a.map((v, n) => mix(v, b[n], k)) : mix(a, b, k) } return K[K.length - 1][1] }
const WIN = [110, 262, 1700, 672]
