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



