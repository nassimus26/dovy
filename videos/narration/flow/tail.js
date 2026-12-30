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

 close: { label: "DOVY-FLOW", tint: F, cap: [["name", "Dovy-Flow. Work that finishes, whatever crashes."], ["try", "Follow it, at dovy.cc."]],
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
