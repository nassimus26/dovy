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

 web: { label: "WATCHED LIVE", tint: F, cap: [["see", "You follow everything as it happens: what is running,\nwhat is waiting, and what has failed."], ["run", "Open a run, and every step shows its time,\nits result, or its error."], ["who", "And you decide who may look, and who may press the buttons."]],
  draw(t, A) {
   const s = A.see, u = A.run, w = A.who, sw = io((t - u[0] + 0.25) / 0.5), pw = io((t - w[0] + 0.2) / 0.6)
   let r = H(t, `Watched ${em("as it happens.", F)}`)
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
