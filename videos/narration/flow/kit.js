// The drawing kit of the Dovy-DB video: colours, easing, text, code, cards and the symbols of the seven models.
const C = { ink: "#F4FAFF", mut: "#8FA6BF", dim: "#4B6280", line: "#1E3550", card: "#0A1626", card2: "#0E1D31", teal: "#30D0E4",
  red: "#FF7A7A", ok: "#7FE0A8", warn: "#F5C451" }
// The colour of each data model, the same in every scene.
const M = {
  tables: { c: "#30D0E4", n: "Tables" }, docs: { c: "#7FE0A8", n: "Documents" }, kv: { c: "#F5C451", n: "Key-value" },
  vec: { c: "#B79CFF", n: "Vectors" }, geo: { c: "#FF9A7A", n: "Places" }, graph: { c: "#FF8AC6", n: "Graphs" }, ts: { c: "#7CB8FF", n: "Time series" }, msg: { c: "#D6F06A", n: "Messages" } }
const MODELS = Object.keys(M)
const clamp = (x, a = 0, b = 1) => Math.min(b, Math.max(a, x))
const out3 = x => 1 - (1 - clamp(x)) ** 3
const io = x => { x = clamp(x); return x < 0.5 ? 4 * x ** 3 : 1 - (-2 * x + 2) ** 3 / 2 }
const back = x => { x = clamp(x); const c = 1.4; return 1 + (c + 1) * (x - 1) ** 3 + c * (x - 1) ** 2 }
const mix = (a, b, k) => a + (b - a) * k
const r1 = x => Math.round(x * 10) / 10
const esc = s => String(s).replace(/&/g, "&amp;").replace(/</g, "&lt;").replace(/>/g, "&gt;")
const hex = c => [1, 3, 5].map(i => parseInt(c.slice(i, i + 2), 16))
const mixc = (a, b, k) => `rgb(${hex(a).map((v, i) => Math.round(mix(v, hex(b)[i], clamp(k)))).join(",")})`
const fade = (t, a, b = 1e9, d = 0.45) => out3((t - a) / d) * (1 - out3((t - b) / 0.35))
// A group that comes in by rising a little at `a` and leaves at `b`.
const G = (t, a, body, b = 1e9, dy = 22) => { const p = out3((t - a) / 0.5), o = fade(t, a, b); return o <= 0 ? "" : `<g opacity="${o.toFixed(3)}" transform="translate(0 ${r1((1 - p) * dy)})">${body}</g>` }
const O = (o, body) => o <= 0.002 ? "" : `<g opacity="${clamp(o).toFixed(3)}">${body}</g>`
const T = (x, y, k, body) => `<g transform="translate(${r1(x)} ${r1(y)})${k == 1 ? "" : ` scale(${k.toFixed(3)})`}">${body}</g>`
const tx = (x, y, s, o = {}) => `<text x="${r1(x)}" y="${r1(y)}" font-size="${o.s || 30}" font-weight="${o.w || 500}" fill="${o.c || C.ink}"${o.a ? ` text-anchor="${o.a}"` : ""}${o.m ? ' class="m"' : ""}${o.ls ? ` letter-spacing="${o.ls}"` : ""}>${o.raw ? s : esc(s)}</text>`
const rect = (x, y, w, h, o = {}) => `<rect x="${r1(x)}" y="${r1(y)}" width="${r1(Math.max(0, w))}" height="${r1(Math.max(0, h))}" rx="${o.r ?? 18}" fill="${o.f || C.card}" stroke="${o.c || C.line}" stroke-width="${o.sw ?? 2}"${o.d ? ` stroke-dasharray="${o.d}"` : ""}${o.fo != null ? ` fill-opacity="${o.fo}"` : ""}/>`
const glow = (x, y, r, c, o = 0.5) => `<circle cx="${r1(x)}" cy="${r1(y)}" r="${r}" fill="url(#gl${c.slice(1)})" opacity="${clamp(o).toFixed(3)}"/>`
const line = (x, y, u, v, o = {}) => { const k = o.k ?? 1; return k <= 0 ? "" : `<path d="M${r1(x)} ${r1(y)}L${r1(mix(x, u, k))} ${r1(mix(y, v, k))}" stroke="${o.c || C.line}" stroke-width="${o.w || 3}" fill="none" stroke-linecap="round"${o.d ? ` stroke-dasharray="${o.d}"` : ""}/>` }
const path = (d, o = {}) => `<path d="${d}" fill="${o.f || "none"}" stroke="${o.c || C.teal}" stroke-width="${o.w ?? 3}" stroke-linecap="round" stroke-linejoin="round"${o.k != null ? ` pathLength="1" stroke-dasharray="1" stroke-dashoffset="${(1 - clamp(o.k)).toFixed(4)}"` : o.d ? ` stroke-dasharray="${o.d}"` : ""}/>`
const pill = (x, y, s, c, o = {}) => { const fs = o.s || 22, w = o.wd || s.length * fs * 0.6 + 34, h = fs * 1.75
  return `<rect x="${r1(o.a == "middle" ? x - w / 2 : o.a == "end" ? x - w : x)}" y="${r1(y)}" width="${r1(w)}" height="${r1(h)}" rx="${r1(h / 2)}" fill="${c}" fill-opacity="0.13" stroke="${c}" stroke-width="2"/>` + tx((o.a == "middle" ? x : o.a == "end" ? x - w / 2 : x + w / 2), y + h / 2 + fs * 0.34, s, { s: fs, w: 600, c, a: "middle", m: 1 }) }
const check = (x, y, c = C.ok, k = 1, s = 1) => path(`M${x} ${y}l${9 * s} ${9 * s}l${17 * s} ${-19 * s}`, { c, w: 4.5 * s, k })
const cross = (x, y, c = C.red, s = 1) => path(`M${x} ${y}l${18 * s} ${18 * s}M${x + 18 * s} ${y}l${-18 * s} ${18 * s}`, { c, w: 4.5 * s })

// The symbol of a model, drawn in a box of 48 around (0, 0).
const ICON = {
  tables: c => `<rect x="-21" y="-18" width="42" height="36" rx="5"/><path d="M-21 -6H21M-21 6H21M-6 -18V18"/>`,
  docs: c => `<path d="M-8 -20c-8 0 -8 6 -8 11s-2 9 -6 9c4 0 6 4 6 9s0 11 8 11M8 -20c8 0 8 6 8 11s2 9 6 9c-4 0 -6 4 -6 9s0 11 -8 11"/><circle r="2.6" fill="${c}"/>`,
  kv: c => `<circle cx="-11" cy="0" r="10"/><path d="M-1 0H22M14 0V9M21 0V9"/>`,
  vec: c => `<path d="M-19 19L17 -15M17 -15l-12 1M17 -15l-2 12M-19 19L-10 -18M-19 19L20 13"/><circle cx="-10" cy="-18" r="3" fill="${c}"/><circle cx="20" cy="13" r="3" fill="${c}"/>`,
  geo: c => `<path d="M0 22C-12 8 -16 2 -16 -5a16 16 0 0 1 32 0C16 2 12 8 0 22Z"/><circle cy="-5" r="5.5"/>`,
  graph: c => `<path d="M-13 9L0 -14L15 8L-13 9"/><circle cx="-14" cy="10" r="6" fill="${C.card}"/><circle cx="0" cy="-15" r="6" fill="${C.card}"/><circle cx="16" cy="9" r="6" fill="${C.card}"/>`,
  ts: c => `<path d="M-22 12L-13 -2L-5 5L4 -14L12 1L22 -8"/>`,
  msg: c => `<path d="M-21 -13H6M-21 0H20M-21 13H-2M11 -9L20 0L11 9"/>` }
const icon = (m, x, y, s = 1, c = M[m].c) => `<g transform="translate(${r1(x)} ${r1(y)}) scale(${s})" fill="none" stroke="${c}" stroke-width="3.4" stroke-linecap="round" stroke-linejoin="round">${ICON[m](c)}</g>`
const badge = (m, x, y, r = 44, o = {}) => `<circle cx="${r1(x)}" cy="${r1(y)}" r="${r}" fill="${C.card}" stroke="${o.c || M[m].c}" stroke-width="3"/>` + icon(m, x, y, r / 44 * 0.95, o.c || M[m].c)

// Code, painted: SQL or Dovy. `n` characters are typed; `hl` lights lines: {line: [colour, strength]}.
const KW = /^(select|insert|into|values|group|from|join|on|where|order|by|and|or|limit|create|table|alter|set|begin|isolation|level|serializable|commit|update|for|as|of|all|let|fun|value|trait|pub|if|else|return|match|in|with|not|null|system_time|desc|true|on)$/
function paint(l, sql) {
  return l.replace(/--.*$|\/\/.*$|"[^"]*"|'[^']*'|[@$]?[A-Za-z_]\w*|\d[\d_.]*|[<>&]/g, (w, ...a) => {
    const i = a[a.length - 2], e = esc(w)
    const c = /^(--|\/\/)/.test(w) ? C.dim : /^["']/.test(w) ? "#A5E3B5" : w[0] == "@" ? C.warn : KW.test(w) ? "#C792EA" : /^\d/.test(w) ? C.warn : /^[A-Z]/.test(w) ? "#82AAFF" : l[i + w.length] == "(" ? "#7CC4FF" : ""
    return c ? `<tspan fill="${c}">${e}</tspan>` : e }) }
function code(x, y, text, o = {}) {
  const s = o.s || 26, lh = o.lh || s * 1.55; let left = o.n ?? 1e9, r = ""
  text.split("\n").forEach((l, i) => {
    const h = o.hl?.[i]; if (h && h[1] > 0) r += `<rect x="${x - 18}" y="${r1(y + i * lh - s * 1.08)}" width="${o.w || 800}" height="${r1(lh)}" rx="7" fill="${h[0]}" fill-opacity="${(0.15 * h[1]).toFixed(3)}"/><rect x="${x - 18}" y="${r1(y + i * lh - s * 1.08)}" width="4" height="${r1(lh)}" rx="2" fill="${h[0]}" opacity="${h[1].toFixed(3)}"/>`
    if (left > 0) r += `<text class="m" x="${x}" y="${r1(y + i * lh)}" font-size="${s}" font-weight="400" fill="#E6EEF7">${paint(l.slice(0, Math.floor(left)))}</text>`
    left -= l.length })
  return r }
const win = (x, y, w, h, name, body = "", o = {}) => rect(x, y, w, h, { r: 20, c: o.c }) + `<circle cx="${x + 30}" cy="${y + 29}" r="7" fill="#FF5F57"/><circle cx="${x + 54}" cy="${y + 29}" r="7" fill="#FEBC2E"/><circle cx="${x + 78}" cy="${y + 29}" r="7" fill="#28C840"/>` + tx(x + w / 2, y + 36, name, { s: 21, m: 1, c: C.mut, a: "middle" }) + `<path d="M${x} ${y + 58}H${x + w}" stroke="${C.line}" stroke-width="2"/>` + body
// A title in two lines, the second in the scene's colour.
const title = (t, a, b, c = C.teal, x = 110, y = 262, s = 78) => G(t, 0.1, tx(x, y, a, { s, w: 700 })) + G(t, 0.28, tx(x, y + s * 1.18, b, { s, w: 700, c }))

const seen = new Set()
function defs() { return [...seen].map(c => `<radialGradient id="gl${c.slice(1)}"><stop offset="0" stop-color="${c}" stop-opacity="0.55"/><stop offset="0.45" stop-color="${c}" stop-opacity="0.16"/><stop offset="1" stop-color="${c}" stop-opacity="0"/></radialGradient>`).join("") }
[C.teal, C.red, C.ok, C.warn, C.ink, ...MODELS.map(m => M[m].c)].forEach(c => seen.add(c))

const LOGO = `<g transform="translate(108 52) scale(0.128)"><g transform="translate(-170 -160)"><path d="M255,182 H430 C515,182 585,250 585,325 C585,400 515,468 430,468 H255 L330,400 H400 C450,400 475,372 490,346 C505,320 520,309 548,305 C540,294 530,292 520,288 C502,260 470,250 442,262 C420,271 402,288 385,302 Z" fill="#FFF"/><circle cx="481" cy="292" r="8.5" fill="#FFF"/><path d="M190,242 H267 L366,327 L267,412 H190 L272,327 Z" fill="#12C8F0"/><g fill="none" stroke="#FFF" stroke-width="38"><ellipse cx="763" cy="333" rx="66" ry="59"/><path d="M831,198 V411"/><ellipse cx="948" cy="333" rx="66" ry="59"/><path d="M1048,260 L1115,405 L1182,260" stroke-linejoin="round"/><path d="M1236,260 V322 C1236,355 1259,377 1288,377 C1318,377 1339,355 1339,330"/><path d="M1339,260 V398 C1339,432 1314,455 1280,455 H1240" stroke-linecap="round"/></g></g></g>`
const DEV = false      // the mark "in development": false on the day Dovy-Flow is released (and take out the last line of "close")
const ORDER = ["want","meet","draw","kinds","try","both","script","back","home","many","node","pay","air","ask","web","start","code","eco","close"]
function frame(scene, t, len, body, label, tint, cap) {
  const i = ORDER.indexOf(scene), n = ORDER.length, W = 1700 / n
  const steps = ORDER.map((_, k) => `<rect x="${r1(110 + k * W)}" y="128" width="${r1(W - 8)}" height="4" rx="2" fill="${k < i ? C.teal : "#17293F"}" opacity="${k < i ? 0.55 : 1}"/>`).join("") +
    `<rect x="${r1(110 + i * W)}" y="128" width="${r1((W - 8) * clamp(t / len))}" height="4" rx="2" fill="${C.teal}"/>`
  return `<defs>${defs()}<radialGradient id="bg" cx="0.72" cy="0.42" r="0.85"><stop offset="0" stop-color="${mixc("#0A1A30", tint, 0.10)}"/><stop offset="0.55" stop-color="#071222"/><stop offset="1" stop-color="#040913"/></radialGradient>
    <pattern id="dots" width="48" height="48" patternUnits="userSpaceOnUse"><circle cx="24" cy="24" r="1.3" fill="#8FB4DA" opacity="0.13"/></pattern></defs>
    <rect width="1920" height="1080" fill="url(#bg)"/><rect y="140" width="1920" height="800" fill="url(#dots)"/>
    ${dust(START[scene] + t * (PIN[scene] || TIMING[scene].frames) / TIMING[scene].frames)}${LOGO}${tx(286, 91, "Flow", { s: 31, w: 700, c: "#F6935F", ls: 1 })}${DEV ? pill(376, 63, "in development", C.warn, { s: 19 }) : ""}${tx(1810, 88, label, { s: 23, m: 1, c: "#75C9E1", a: "end", ls: 2 })}${steps}${body}${cap}` }
function caption(t, list) {
  let k = -1; list.forEach((c, i) => { if (t >= c[0] - 0.05) k = i }); if (k < 0) return ""
  const o = out3((t - list[k][0] + 0.05) / 0.25), L = list[k][1].split("\n")
  return O(o, L.map((l, i) => tx(960, (L.length == 1 ? 1012 : 992) + i * 46, l, { s: 35, w: 500, a: "middle" })).join("")) }
// Slow points of light behind every scene; their time runs on from one scene to the next.
const PIN = {}, START = {}; { let s = 0; for (const n of ORDER) { START[n] = s; s += (PIN[n] || TIMING[n].frames) / 30 } }   // scenes that grew after the film: their dust keeps its old way, so the others keep theirs
const dust = t => Array.from({ length: 34 }, (_, i) => { const d = 0.35 + (i * 37 % 65) / 100, x = ((i * 397.7 + t * 14 * d) % 2000) - 40, y = 950 - ((i * 241.3 + t * 11 * d) % 800); return `<circle cx="${r1(x)}" cy="${r1(y)}" r="${r1(1.4 + d * 2.2)}" fill="${M[MODELS[i % 7]].c}" opacity="${(0.10 + 0.16 * d * (1 + Math.sin(t * 0.8 + i * 2)) / 2).toFixed(3)}"/>` }).join("")
let last = ""
function draw(scene, t) {
  const S = SCENES[scene], tm = TIMING[scene], A = tm.at, len = tm.frames / 30
  const caps = S.cap.map(([k, s]) => [A[k][0], s])
  let body = S.draw(t, A, len)
  // A scene comes from a little further away and leaves towards the viewer.
  const e = scene == "close" ? 0 : clamp((t - len + 0.34) / 0.34), o = scene == "close" ? clamp((len - t) / 0.7) : 1 - e * e, z = (0.955 + 0.045 * out3(t / 0.7)) * (1 + 0.07 * e * e)
  if (z != 1) body = `<g transform="translate(${r1(960 * (1 - z))} ${r1(560 * (1 - z))}) scale(${z.toFixed(4)})">${body}</g>`
  const now = frame(scene, t, len, O(o, body), S.label, S.tint || C.teal, O(o, caption(t, caps)))
  const changed = now != last; if (changed) document.getElementById("v").innerHTML = now
  last = now; return changed }
