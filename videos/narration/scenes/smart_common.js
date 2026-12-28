// What smart.html (desktop) and smart_mobile.html share: the clock, the painter of Dovy code and the map of locks.
const $ = id => document.getElementById(id)
const clamp = x => Math.min(1, Math.max(0, x)), ease = x => 1 - (1 - clamp(x)) ** 3
const KW = /^(type|fun|where|if|else|then|in|return|and|enum|is|requires|ensures)$/
function paint(line) {
  return line.replace(/"[^"]*"|[A-Za-z_]\w*|\d[\d_]*|[<>&]/g, (w, i) => {
    const e = w.replace(/&/g, "&amp;").replace(/</g, "&lt;").replace(/>/g, "&gt;")
    const c = w[0] == '"' ? "s" : KW.test(w) ? "k" : /^\d/.test(w) ? "n" : /^[A-Z]/.test(w) ? "t" : line[i + w.length] == "(" ? "f" : ""
    return c ? `<span class="${c}">${e}</span>` : e })
}
function show(id, t, at, out = 1e9, d = 0.4) {           // comes in by rising 18 px, leaves by fading
  const p = ease((t - at) / d), q = 1 - ease((t - out) / 0.3)
  $(id).style.opacity = p * q; $(id).style.transform = `translateY(${((1 - p) * 18).toFixed(2)}px)` }
function type(id, t, from, speed = 70) {
  let left = Math.max(0, Math.floor((t - from) * speed))
  CODE[id].split("\n").forEach((l, i) => { $(id).children[i].innerHTML = paint(l.slice(0, left)); left = Math.max(0, left - l.length) }) }
function light(id, i, p, rgb = "48,208,228") {
  const e = $(id).children[i]; e.style.background = `rgba(${rgb},${0.15 * p})`; e.style.borderLeftColor = `rgba(${rgb},${p})` }
const on = (t, a, b = 1e9) => ease((t - a) / 0.3) * (1 - ease((t - b) / 0.3))
function caption(t, list) {
  let k = 0; list.forEach((c, i) => { if (t >= c[0]) k = i })
  $("cap").textContent = list[k][1]; $("cap").style.opacity = k ? ease((t - list[k][0]) / 0.25) : ease((t - 0.15) / 0.4) }

// The classes and the calls made under a lock: exactly one cycle, the first five calls.
const NODES = { Users: [95, 40], Cart: [385, 40], Prices: [675, 40], Audit: [870, 135], Orders: [235, 165], Stock: [530, 165], Reports: [95, 300], Bank: [330, 285], Shipping: [790, 270], Invoices: [535, 400], Mail: [840, 410] }
const CALLS = ["Orders Stock", "Stock Shipping", "Shipping Invoices", "Invoices Bank", "Bank Orders", "Users Cart", "Users Reports", "Cart Orders", "Cart Prices", "Cart Stock", "Orders Prices",
  "Stock Prices", "Reports Orders", "Reports Bank", "Reports Invoices", "Shipping Mail", "Shipping Audit", "Invoices Mail", "Bank Audit", "Prices Audit"].map(c => c.split(" "))
// Fills an <svg> with the map: the places of NODES times sx, sy, and the names at `font` px.
function buildMap(id, sx = 1, sy = 1, font = 25) {
  const W = font * 3.04, H = font * 1.08
  const at = n => [NODES[n][0] * sx, NODES[n][1] * sy]
  $(id).innerHTML = CALLS.map(([a, b], i) => {
    const [x, y] = at(a), [u, v] = at(b), dx = u - x, dy = v - y, out = k => Math.min(k / Math.abs(dx || 1e-6), (k - W + H - 2) / Math.abs(dy || 1e-6))
    const p = out(W + 6), q = 1 - out(W + 14), L = Math.hypot(dx, dy) * (q - p), deg = Math.atan2(dy, dx) * 180 / Math.PI
    return `<g id="call${i}" transform="translate(${x + dx * p} ${y + dy * p}) rotate(${deg})"><path d="M0 0H${L - 10}" stroke-width="3" stroke-dasharray="${L}"/><path d="M${L} 0l-15 -8v16z" stroke="none"/></g>` }).join("") +
    Object.keys(NODES).map(n => { const [x, y] = at(n); return `<g id="node${n}"><rect x="${x - W}" y="${y - H}" width="${2 * W}" height="${2 * H}" rx="${H}" fill="#0A1625" stroke-width="3"/><text x="${x}" y="${y + 9}" text-anchor="middle" fill="#F3FBFF" style="font:600 ${font}px Disp">${n}</text></g>` }).join("")
}
// The map at t seconds; from S on, the cycle lights up and the rest steps back.
function drawMap(t, S) {
  const mix = (a, b, k) => `rgb(${a.map((v, i) => Math.round(v + (b[i] - v) * k))})`, TEAL = [48, 208, 228], RED = [255, 122, 122], DIM = [72, 132, 158]
  const found = i => ease((t - S - 0.75 - i * 0.22) / 0.25), lost = 1 - 0.72 * ease((t - S - 0.75) / 0.6)
  Object.keys(NODES).forEach((n, i) => {
    const c = CALLS.slice(0, 5).findIndex(e => e[0] == n), e = $("node" + n), k = c < 0 ? 0 : found(c)
    e.style.opacity = ease((t - 0.3 - i * 0.07) / 0.3) * (c < 0 ? lost : 1); e.firstChild.style.stroke = mix(TEAL, RED, k); e.firstChild.style.fill = mix([10, 22, 37], [58, 24, 34], k) })
  CALLS.forEach((_, i) => {
    const e = $("call" + i), [line, tip] = e.children, L = +line.getAttribute("stroke-dasharray"), order = (i * 7) % 20, k = ease((t - 0.9 - order * 0.11) / 0.4), c = i < 5 ? found(i + 0.5) : 0
    line.style.strokeDashoffset = L * (1 - k); tip.style.opacity = ease((k - 0.8) / 0.2)
    line.style.stroke = tip.style.fill = mix(mix(TEAL, DIM, ease((t - 1.6 - order * 0.11) / 0.6)).match(/\d+/g).map(Number), RED, c); line.style.strokeWidth = 3 + 3 * c
    e.style.opacity = (k > 0 ? 1 : 0) * (i < 5 ? 1 : lost) })
}
// The closing slide's wave of thin lines, whose first line runs around y = top.
function drawWave(canvas, t, top) {
  const c = canvas.getContext("2d"); c.clearRect(0, 0, canvas.width, canvas.height); c.lineWidth = 1.6; c.globalAlpha = ease(t / 0.8)
  for (let i = 0; i < 34; i++) {
    const p = i / 33
    c.strokeStyle = `rgba(${Math.round(70 + 60 * p)},${Math.round(200 - 80 * p)},${Math.round(225 - 10 * p)},${0.75 - 0.3 * p})`
    c.beginPath()
    for (let x = 0; x <= canvas.width; x += 8) {
      const y = top + i * 4.6 + (46 - 20 * p) * Math.sin(x / 290 + t * 0.55 + p * 1.1) * Math.sin(x / 610 - t * 0.3 + 0.8) + 14 * Math.sin(x / 170 - t * 0.7 + p * 2.4)
      x ? c.lineTo(x, y) : c.moveTo(x, y) }
    c.stroke() }
}
let last = ""
// Draws the scene at t seconds; says whether the picture differs from the one before it.
function draw(scene, t) {
  document.querySelectorAll(".scene").forEach(e => e.style.display = e.id == scene ? "block" : "none")
  DRAW[scene](t, TIMING[scene].at)
  const now = scene + document.body.innerHTML + $("cap").textContent, changed = now != last
  last = now; return changed || /close$/.test(scene)
}
