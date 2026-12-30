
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
