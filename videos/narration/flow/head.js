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

