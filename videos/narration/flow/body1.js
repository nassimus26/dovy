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

 die: { label: "A MACHINE DIES", tint: C.red, cap: [["two", "Start your program on two machines,\nand they share the work."], ["die", "One dies in the middle of a step. Thirty seconds later,\nthe other one takes the step, and the run goes on."], ["pay", "And when the step writes to that same database, its work\nand its end can be saved together. One payment, never two."]],
  draw(t, A) {
   const w = A.two, d = A.die, p = A.pay, my = [400, 670], up = [N(w, .3), N(w, .42)], sh = N(w, .62), sd = N(w, .98), die = N(d, .1), take = N(d, .55), dn = N(d, .92), sc = io((t - p[0] + 0.2) / 0.5), dead = io((t - die) / 0.2)
   let r = t < d[0] - 0.1 ? H(t, `Two machines ${em("share the work.", C.ok)}`) : H(sc > 0.5 ? t : t - d[0] + 0.1, sc > 0.5 ? `Saved together. ${em("One payment, never two.", C.ok)}` : `A machine dies. ${em("The run goes on.", C.ok)}`)
   if (sc < 1) { let g = ""
     const pk = t < die ? 0.55 * clamp((t - sd) / (die - sd)) : t < take + 0.4 ? 0.55 : clamp((t - take - 0.4) / (dn - take - 0.4)), mv = io((t - take) / 0.55)
     my.forEach((y, m) => { const off = m == 0 ? dead : 0; g += G(t, 0.2 + m * 0.1, T(m == 0 ? shake(t, die) : 0, 0, 1, rect(170, y - 118, 1000, 236, { r: 32, c: off > 0.5 ? C.red : m && mv > 0.5 ? C.ok : "#46627E", sw: 4, f: off > 0.5 ? "#150C13" : "#0B182A" }) + lights(212, y - 78, t, C.ok, off) + tx(266, y - 69, `machine ${m + 1}`, { s: 27, w: 700, c: off > 0.5 ? C.mut : C.ink }) + O(1 - off, T(1000, y - 78, Math.max(0.01, back((t - up[m]) / 0.4)), pill(0, -20, "your program runs", C.ok, { a: "middle", s: 24 }))) + (m == 0 ? O(dead, pill(1136, y - 98, "stopped", C.red, { a: "end", s: 24 })) : ""))) })
     ;["sales", "stock"].forEach((n, m) => { const a = sh + m * 0.12, b = sd - 0.12 + m * 0.12; g += G(t, a - 0.2, O(m ? 1 : 1 - 0.75 * dead, step(385, my[m] + 26, 360, n, sta(t, a, b), t, { k: (t - a) / (b - a) }))) })
     g += G(t, sd - 0.1, O(1 - 0.0, step(850, mix(my[0] + 26, my[1] + 26, mv), 400, "pay", dead > 0.5 && mv < 0.5 ? "lost" : t > dn ? "ok" : "run", t, { k: pk, word: dead > 0.5 && mv < 0.5 ? "nobody works on it" : t > dn ? "paid" : mv > 0.5 ? "running, from its start" : undefined, dx: mv ? 0 : shake(t, die) })))
     g += G(t, 0.3, glow(1540, 535, 280, C.teal, 0.25) + drum(1540, 535, 330, 300, C.teal, { f: "#0B1C2E", top: "#12304A" }) + tx(1540, 382, "your database", { s: 29, w: 800, a: "middle" }) + [...["sales", "stock"].map((n, m) => t > sd - 0.12 + m * 0.12 ? [n, "succeeded", C.ok] : t > sh + m * 0.12 ? [n, `machine ${m + 1}`, RUN] : [n, "waiting", "#64748B"]), ["pay", t < sd ? "waiting" : t > dn ? "succeeded" : mv > 0.5 ? "machine 2" : dead > 0.5 ? "no news" : "machine 1", t < sd ? "#64748B" : t > dn ? C.ok : dead > 0.5 && mv < 0.5 ? C.red : RUN], ["mail", t > dn + 0.2 ? "running" : "waiting", t > dn + 0.2 ? RUN : "#64748B"]].map(([n, s, c], i) => rect(1395, 428 + i * 59, 290, 51, { r: 12, c: mixc("#22303A", c, 0.6), sw: 2, f: "#081423" }) + tx(1412, 462 + i * 59, n, { s: 24, w: 700 }) + tx(1670, 462 + i * 59, s, { s: 21, a: "end", c })).join(""))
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
