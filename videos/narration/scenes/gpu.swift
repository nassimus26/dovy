// Renders the "AI benchmark" scene of the presentation (desktop "a", mobile "m"), frame by frame, over a clean
// background plate: why rewrite a model from PyTorch to Dovy-AI, then the small models on the CPU (peak memory) and
// GENTA on the GPU (time for one update, then peak memory). It replaces the memory scene of memory.swift.
// Args: scene(a or m) plate.png outDir frames fps voiceStart fontsDir
import AppKit
import CoreText

let args = CommandLine.arguments
let scene = args[1], platePath = args[2], outDir = args[3]
let frames = Int(args[4])!, fps = Double(args[5])!
let v = Double(args[6])!
let mobile = scene.hasPrefix("m")

for f in ["RedHatDisplay.ttf", "RedHatMono.ttf"] {
    CTFontManagerRegisterFontsForURL(URL(fileURLWithPath: args[7] + "/" + f) as CFURL, .process, nil)
}
func rgb(_ h: Int, _ a: CGFloat = 1) -> CGColor {
    CGColor(srgbRed: CGFloat((h >> 16) & 255) / 255, green: CGFloat((h >> 8) & 255) / 255, blue: CGFloat(h & 255) / 255, alpha: a)
}
func font(_ n: String, _ s: CGFloat) -> CTFont { CTFontCreateWithName(n as CFString, s, nil) }
let bold = "RedHatDisplay-Bold", semi = "RedHatDisplay-SemiBold", med = "RedHatDisplay-Medium", mono = "RedHatMono-Regular"
let white = 0xF5FBFF, teal = 0x30D0E4, capInk = 0xF3FBFF, labelInk = 0x75C9E1
let cardFill = 0x0A1625, cardLine = 0x26405F, muted = 0x9FB2C8
let ann = 0xE5C07B, kw = 0xC792EA, ty = 0x82AAFF, plain = 0xEEF3F9, fn = 0x82AAFF

let plate = NSImage(contentsOfFile: platePath)!.cgImage(forProposedRect: nil, context: nil, hints: nil)!
let W = plate.width, H = plate.height
let HF = CGFloat(H)

func clamp(_ x: Double) -> Double { min(1, max(0, x)) }
func ease(_ x: Double) -> Double { let t = clamp(x); return 1 - pow(1 - t, 3) }
// Appearance at time t of something that starts at `at`: (alpha, rise in px).
func appear(_ t: Double, _ at: Double, _ d: Double = 0.4) -> (CGFloat, CGFloat) {
    let p = ease((t - at) / d); return (CGFloat(p), CGFloat((1 - p) * 18))
}

struct Run { let text: String; let color: Int }
func line(_ runs: [Run], _ f: CTFont, kern: CGFloat = 0, alpha: CGFloat = 1) -> CTLine {
    let s = NSMutableAttributedString()
    for r in runs {
        s.append(NSAttributedString(string: r.text, attributes: [
            NSAttributedString.Key(kCTFontAttributeName as String): f,
            NSAttributedString.Key(kCTForegroundColorAttributeName as String): rgb(r.color, alpha),
            NSAttributedString.Key(kCTKernAttributeName as String): kern,
        ]))
    }
    return CTLineCreateWithAttributedString(s)
}
func width(_ l: CTLine) -> CGFloat { CGFloat(CTLineGetTypographicBounds(l, nil, nil, nil)) }
// Draws at (x, baseline) in top-left coordinates. align: 0 left, 1 centre, 2 right.
func draw(_ ctx: CGContext, _ l: CTLine, _ x: CGFloat, _ baseline: CGFloat, align: Int = 0) {
    let w = width(l)
    let x0 = align == 0 ? x : align == 1 ? x - w / 2 : x - w
    ctx.textPosition = CGPoint(x: x0, y: HF - baseline)
    CTLineDraw(l, ctx)
}
func text(_ ctx: CGContext, _ s: String, _ f: CTFont, _ c: Int, _ x: CGFloat, _ y: CGFloat, align: Int = 0, alpha: CGFloat = 1, kern: CGFloat = 0) {
    draw(ctx, line([Run(text: s, color: c)], f, kern: kern, alpha: alpha), x, y, align: align)
}
// Rect in top-left coordinates.
func rect(_ x: CGFloat, _ y: CGFloat, _ w: CGFloat, _ h: CGFloat) -> CGRect { CGRect(x: x, y: HF - y - h, width: w, height: h) }
func roundRect(_ ctx: CGContext, _ r: CGRect, _ rad: CGFloat, fill: CGColor?, stroke: CGColor?, lw: CGFloat = 2) {
    let p = CGPath(roundedRect: r, cornerWidth: rad, cornerHeight: rad, transform: nil)
    if let f = fill { ctx.addPath(p); ctx.setFillColor(f); ctx.fillPath() }
    if let s = stroke { ctx.addPath(p); ctx.setStrokeColor(s); ctx.setLineWidth(lw); ctx.strokePath() }
}
func check(_ ctx: CGContext, _ cx: CGFloat, _ cy: CGFloat, _ s: CGFloat, _ c: CGColor) {
    ctx.setStrokeColor(c); ctx.setLineWidth(s * 0.16); ctx.setLineCap(.round); ctx.setLineJoin(.round)
    ctx.move(to: CGPoint(x: cx - s * 0.38, y: HF - cy))
    ctx.addLine(to: CGPoint(x: cx - s * 0.1, y: HF - (cy + s * 0.3)))
    ctx.addLine(to: CGPoint(x: cx + s * 0.42, y: HF - (cy - s * 0.32)))
    ctx.strokePath()
}

// Colours a line of Dovy code: annotations, keywords, types, function names.
let keywords: Set<String> = ["trait", "class", "fun", "let", "return", "shared", "value", "annotation"]
func colour(_ code: String) -> [Run] {
    var runs: [Run] = []
    var word = ""
    func flush() {
        guard !word.isEmpty else { return }
        let c: Int
        if word.hasPrefix("@") { c = ann }
        else if keywords.contains(word) { c = kw }
        else if word.first!.isUppercase { c = ty }
        else { c = plain }
        runs.append(Run(text: word, color: c)); word = ""
    }
    for ch in code {
        if ch.isLetter || ch.isNumber || ch == "@" || ch == "_" { word.append(ch) }
        else { flush(); runs.append(Run(text: String(ch), color: plain)) }
    }
    flush()
    // function names: the word right before "(" after "fun "
    var out: [Run] = []
    for (i, r) in runs.enumerated() {
        if r.color == plain, i + 1 < runs.count, runs[i + 1].text == "(", r.text.first?.isLetter == true,
           i >= 2, runs[i - 2].text == "fun" { out.append(Run(text: r.text, color: fn)) } else { out.append(r) }
    }
    return out
}
func prefix(_ runs: [Run], _ n: Int) -> [Run] {
    var left = n; var out: [Run] = []
    for r in runs where left > 0 { let p = String(r.text.prefix(left)); left -= p.count; out.append(Run(text: p, color: r.color)) }
    return out
}
let titleX: CGFloat = mobile ? 90 : 105
let label = "AI BENCHMARK"
let green = 0x7FE0A8, amber = 0xF5A65B, torchInk = 0x6B7F99
let WF = CGFloat(W)

// The moments of the voice (seconds after it starts).
let tLess = 5.3, tFaster = 6.1                       // desktop only: the two reasons
let tCPU = mobile ? 5.2 : 7.7, tUpTo = 13.4          // "On the CPU", "up to eighteen times" (desktop only)
let tGPU = mobile ? 10.0 : 16.5                       // "On the GPU"
let tGain = mobile ? 14.7 : 21.3, tSlow = mobile ? 15.5 : 23.3
let tMem = mobile ? 16.6 : 24.8                      // "thirty percent less memory"

// CPU, small models, peak memory while training in MB (bench/PERF.md, 21 December 2026).
let models: [(String, Double, Double)] = [("Perceptron", 60, 785), ("Image classifier", 157, 789), ("Transformer", 44, 798)]
// GENTA on an Apple M5 Pro, Dovy-AI on Metal against PyTorch on MPS: seconds for one training update, and peak
// memory during the updates in GB (site/suites/dovy-ai.json).
let tasks: [(String, Double, Double, String, Double, Double, String)] = [
    ("Arithmetic", 0.34, 0.78, "2.3× faster", 2.49, 3.30, "25% less"),
    ("Vocabulary", 0.65, 0.55, "1.2× slower", 3.07, 3.16, "3% less"),
    ("Speech to text", 0.70, 3.14, "4.5× faster", 2.85, 3.53, "19% less"),
    ("Audio", 2.09, 7.23, "3.5× faster", 4.33, 5.22, "17% less"),
    ("Video", 2.32, 6.33, "2.7× faster", 4.68, 6.70, "30% less"),
]

func header(_ ctx: CGContext) {
    if !mobile {
        ctx.setFillColor(rgb(0x27CEDE)); ctx.fill(rect(100, 168, 1302, 4))
        text(ctx, label, font(mono, 28), labelInk, 1806, 112, align: 2, kern: 1.3)
    } else {
        text(ctx, label, font(mono, 31), labelInk, 930, 210, align: 2, kern: 1.5)
    }
}
func caption(_ ctx: CGContext, _ lines: [String], _ a: CGFloat) {
    if mobile {
        let f = font(med, 46)
        for (i, l) in lines.enumerated() { text(ctx, l, f, capInk, WF / 2, 1470 + CGFloat(i) * 60, align: 1, alpha: a) }
    } else {
        let f = font(med, 38)
        let base: CGFloat = lines.count == 1 ? 955 : 926
        for (i, l) in lines.enumerated() { text(ctx, l, f, capInk, 960, base + CGFloat(i) * 57, align: 1, alpha: a) }
    }
}
// The caption that is current at time t, cross-faded at each change. Times are seconds after the voice starts.
func captions(_ ctx: CGContext, _ t: Double, _ list: [(Double, [String])]) {
    let s = t - v
    var k = 0
    for (i, c) in list.enumerated() where s >= c.0 { k = i }
    let fadeIn = k == 0 ? ease((t - 0.3) / 0.5) : ease((s - list[k].0) / 0.25)
    caption(ctx, list[k].1, CGFloat(fadeIn))
}
// The title is the question, then each answer as the voice gives it; under it, what was measured.
// Wherever GENTA is named, its page is on screen.
let gentaLink = "dovy.cc/genta.html"
let gentaLine = mobile ? "GPU · GENTA · " + gentaLink : "GPU · GENTA, a research AI model"
let phases: [(Double, String, String, String)] = [
    (-9, "Why rewrite", "in Dovy-AI?", ""),
    (tCPU, "12× less", "memory.", "CPU · small models"),
    (tGPU, "Up to 4.5×", "faster.", gentaLine),
    (tMem, "Up to 30%", "less memory.", gentaLine),
]
func title(_ ctx: CGContext, _ t: Double) {
    let s = t - v
    for (i, p) in phases.enumerated() {
        if i == 0 { continue }
        let fin = ease((s - p.0) / 0.35)
        let fout = i + 1 < phases.count ? 1 - ease((s - phases[i + 1].0 + 0.05) / 0.2) : 1
        let a = CGFloat(fin * fout), r = CGFloat((1 - fin) * 18)
        if a <= 0.001 { continue }
        if mobile {
            text(ctx, p.1, font(bold, 100), white, WF / 2, 444 + r, align: 1, alpha: a)
            text(ctx, p.2, font(bold, 100), teal, WF / 2, 556 + r, align: 1, alpha: a)
            text(ctx, p.3, font(mono, 30), green, WF / 2, 640 + r, align: 1, alpha: a)
        } else {
            text(ctx, p.1, font(bold, 106), white, titleX, 452 + r, alpha: a)
            text(ctx, p.2, font(bold, 106), teal, titleX, 567 + r, alpha: a)
            text(ctx, p.3, font(mono, 34), green, titleX, 660 + r, alpha: a)
            if i >= 2 { text(ctx, gentaLink, font(mono, 34), teal, titleX, 712 + r, alpha: a) }
            if i == 1 {
                let (ua, ur) = appear(t, v + tUpTo, 0.3)
                text(ctx, "up to 18×", font(mono, 34), green, titleX, 712 + ur, alpha: a * ua)
            }
        }
    }
}
// The question's picture: the same small model in PyTorch, an arrow, then in Dovy-AI. Side by side on desktop, one
// above the other on mobile. PyTorch comes first, then the arrow, then Dovy, which stays at least a second before
// the charts. Both programs were run (PyTorch 2.x, Dovy 0.5.1) with x and y defined above the lines shown.
let str = 0x9BE28A, num = 0xF5A65B
func K(_ s: String) -> Run { Run(text: s, color: kw) }
func P(_ s: String) -> Run { Run(text: s, color: plain) }
func S(_ s: String) -> Run { Run(text: s, color: str) }
func D(_ s: String) -> Run { Run(text: s, color: num) }
func T(_ s: String) -> Run { Run(text: s, color: ty) }
let torchCode: [[Run]] = [
    [K("import"), P(" torch")],
    [K("from"), P(" torch "), K("import"), P(" nn")],
    [],
    [P("model = nn.Sequential(")],
    [P("    nn.Linear("), D("784"), P(", "), D("256"), P("), nn.ReLU(),")],
    [P("    nn.Linear("), D("256"), P(", "), D("10"), P("),")],
    [P(")")],
    [P("opt = torch.optim.Adam(model.parameters(), lr="), D("1e-3"), P(")")],
    [],
    [K("for"), P(" step "), K("in"), P(" range("), D("100"), P("):")],
    [P("    loss = nn.functional.cross_entropy(model(x), y)")],
    [P("    opt.zero_grad()")],
    [P("    loss.backward()")],
    [P("    opt.step()")],
]
let dovyCode: [[Run]] = [
    [K("import"), P(" ml.{Sequential, Linear, ReLU, Adam, crossEntropy}")],
    [],
    [K("let"), P(" net = "), T("Sequential"), P("([")],
    [P("    "), T("Linear"), P("("), D("784"), P(", "), D("256"), P("), "), T("ReLU"), P("(), "), T("Linear"), P("("), D("256"), P(", "), D("10"), P("),")],
    [P("])")],
    [K("let"), P(" adam = "), T("Adam"), P("(net.parameters(), rate = f32("), D("1e-3"), P("))")],
    [],
    [K("for"), P(" step "), K("in"), P(" "), D("0"), P("..<"), D("100"), P(" {")],
    [P("    "), K("let"), P(" loss = crossEntropy(net.forward(x), y)")],
    [P("    net.backward(loss.grad)")],
    [P("    adam.step()")],
    [P("}")],
]
func window(_ ctx: CGContext, _ t: Double, _ a: CGFloat, _ x0: CGFloat, _ y0: CGFloat, _ w: CGFloat, _ h: CGFloat,
            _ file: String, _ tag: String, _ tagInk: Int, _ code: [[Run]], _ t0: Double, _ each: Double,
            _ f: CTFont, _ lh: CGFloat, _ top: CGFloat) {
    let (wa, wr) = appear(t, t0, 0.35)
    if wa * a <= 0.001 { return }
    let y = y0 + wr
    ctx.setAlpha(wa * a)
    roundRect(ctx, rect(x0, y, w, h), 18, fill: rgb(cardFill), stroke: rgb(cardLine))
    for (i, c) in [0xFF5F57, 0xFEBC2E, 0x28C840].enumerated() {
        ctx.setFillColor(rgb(c)); ctx.fillEllipse(in: rect(x0 + 26 + CGFloat(i) * 21, y + top * 0.42, 12, 12))
    }
    ctx.setAlpha(1)
    text(ctx, file, font(mono, 18), muted, x0 + 104, y + top * 0.42 + 12, alpha: wa * a)
    text(ctx, tag, font(semi, 20), tagInk, x0 + w - 28, y + top * 0.42 + 12, align: 2, alpha: wa * a)
    for (i, runs) in code.enumerated() where !runs.isEmpty {
        let la = CGFloat(ease((t - t0 - 0.2 - Double(i) * each) / 0.25))
        if la <= 0 { continue }
        draw(ctx, line(runs, f, alpha: wa * a * la), x0 + 30, y + top + 30 + CGFloat(i) * lh)
    }
}
// An arrow from (x1, y1) to (x2, y2), in the frame's own coordinates (y down).
func arrow(_ ctx: CGContext, _ x1: CGFloat, _ y1: CGFloat, _ x2: CGFloat, _ y2: CGFloat, _ a: CGFloat) {
    if a <= 0.001 { return }
    ctx.setAlpha(a)
    ctx.setStrokeColor(rgb(teal)); ctx.setLineWidth(6); ctx.setLineCap(.round); ctx.setLineJoin(.round)
    let dx = x2 - x1, dy = y2 - y1, len = max(1, (dx * dx + dy * dy).squareRoot())
    let ux = dx / len, uy = dy / len, hx = x2 - ux * 20, hy = y2 - uy * 20
    ctx.move(to: CGPoint(x: x1, y: HF - y1)); ctx.addLine(to: CGPoint(x: x2, y: HF - y2))
    ctx.move(to: CGPoint(x: hx - uy * 14, y: HF - (hy + ux * 14))); ctx.addLine(to: CGPoint(x: x2, y: HF - y2))
    ctx.addLine(to: CGPoint(x: hx + uy * 14, y: HF - (hy - ux * 14)))
    ctx.strokePath()
    ctx.setAlpha(1)
}
func compare(_ ctx: CGContext, _ t: Double) {
    let s = t - v
    let out = CGFloat(1 - ease((s - tCPU + 0.55) / 0.3))
    if out <= 0.001 { return }
    let (ha, hr) = appear(t, 0.05, 0.5)
    // When each part comes: PyTorch at once, the arrow at "From PyTorch, to", Dovy at "Dovy-AI".
    let tTorch = 0.3, tArrow = v + (mobile ? 1.9 : 2.5), tDovy = v + (mobile ? 2.4 : 3.2)
    let each = mobile ? 0.07 : 0.09
    let (aa, ar) = appear(t, tArrow, 0.35)
    if mobile {
        text(ctx, "Why rewrite in Dovy-AI?", font(bold, 74), white, WF / 2, 420 + hr, align: 1, alpha: ha * out)
        let f = font(mono, 23), lh: CGFloat = 28
        window(ctx, t, out, 40, 470, 1000, 452, "train.py", "PyTorch", muted, torchCode, tTorch, each, f, lh, 46)
        arrow(ctx, 540, 932 - 14 + ar, 540, 966 + ar, aa * out)
        window(ctx, t, out, 40, 978, 1000, 396, "train.dovy", "Dovy-AI", teal, dovyCode, tDovy, each, f, lh, 46)
    } else {
        text(ctx, "Why rewrite in Dovy-AI?", font(bold, 66), white, titleX, 268 + hr, alpha: ha * out)
        // The two reasons, on the heading's line, each as the voice says it.
        let items: [(String, Double, CGFloat)] = [("Less memory", tLess, 1130), ("Faster training", tFaster, 1470)]
        for it in items {
            let (a, r) = appear(t, v + it.1, 0.35)
            if a * out <= 0.001 { continue }
            ctx.setAlpha(a * out)
            check(ctx, it.2 + 14, 256 + r, 30, rgb(green))
            text(ctx, it.0, font(mono, 32), green, it.2 + 46, 266 + r)
            ctx.setAlpha(1)
        }
        let f = font(mono, 21), lh: CGFloat = 30
        window(ctx, t, out, 100, 306, 780, 492, "train.py", "PyTorch", muted, torchCode, tTorch, each, f, lh, 52)
        arrow(ctx, 896 - 10 + ar, 552, 944 + ar, 552, aa * out)
        window(ctx, t, out, 960, 306, 860, 492, "train.dovy", "Dovy-AI", teal, dovyCode, tDovy, each, f, lh, 52)
    }
}

func chart(_ ctx: CGContext, _ t: Double, _ x0: CGFloat, _ y0: CGFloat, _ cw: CGFloat, _ ch: CGFloat) {
    let (ca, cr) = appear(t, v + tCPU - 0.25, 0.4)
    if ca <= 0 { return }
    let s = t - v
    let y = y0 + cr
    ctx.setAlpha(ca)
    roundRect(ctx, rect(x0, y, cw, ch), 18, fill: rgb(cardFill), stroke: rgb(cardLine))
    let hf = font(mono, 19), vf = font(mono, 20), ff = font(mono, mobile ? 15 : 15.5)
    // While the question is asked the card holds the PyTorch code a reader would have to rewrite.
    // The CPU chart comes when the code has left, and leaves as the GPU one comes.
    let cpu = CGFloat(ease((s - tCPU + 0.15) / 0.3)) * CGFloat(1 - ease((s - tGPU + 0.1) / 0.3))
    let gpu = CGFloat(ease((s - tGPU - 0.15) / 0.4))
    let m = CGFloat(ease((s - tMem) / 0.6))                 // 0 while the GPU chart shows time, 1 for memory

    // CPU: three small models, peak memory.
    if cpu > 0.001 {
        text(ctx, "CPU · small models · peak memory while training · lower is better", hf, muted, x0 + 30, y + 44, alpha: ca * cpu)
        let labelW: CGFloat = mobile ? 280 : 250
        let bx = x0 + 30 + labelW, bw = cw - labelW - 60 - 170
        let rowH = (ch - 110) / 3
        for (i, (name, dovy, torch)) in models.enumerated() {
            let ry = y + 78 + CGFloat(i) * rowH
            let (ra, _) = appear(t, v + tCPU - 0.3 + Double(i) * 0.3, 0.4)
            if ra <= 0 { continue }
            let a = ca * ra * cpu
            text(ctx, name, font(semi, 27), white, x0 + 30, ry + 38, alpha: a)
            let g = CGFloat(ease((s - tCPU - Double(i) * 0.3) / 0.9))
            let dw = max(8, bw * CGFloat(dovy / 800) * g), tw = max(8, bw * CGFloat(torch / 800) * g)
            ctx.setAlpha(a)
            roundRect(ctx, rect(bx, ry + 12, dw, 26), 4, fill: rgb(teal), stroke: nil)
            roundRect(ctx, rect(bx, ry + 50, tw, 26), 4, fill: rgb(torchInk), stroke: nil)
            ctx.setAlpha(ca)
            text(ctx, String(format: "Dovy-AI %.0f MB", dovy), font(mono, 21), plain, bx + dw + 12, ry + 33, alpha: a)
            text(ctx, String(format: "PyTorch %.0f MB", torch), font(mono, 21), plain, bx + tw + 12, ry + 71, alpha: a)
            let (xa, _) = appear(t, v + tCPU + 1.8 + Double(i) * 0.3, 0.3)
            text(ctx, String(format: "%.0f× less", torch / dovy), font(semi, 24), green, x0 + cw - 26, ry + 33, align: 2, alpha: a * xa)
        }
        text(ctx, "CPU · PyTorch 2.16, 4 threads · mean of 5 runs · bench/PERF.md 2026-12-21", ff, muted, x0 + 30, y + ch - 20, alpha: ca * cpu)
    }

    // GPU: GENTA's five tasks, time for one update, then peak memory.
    if gpu > 0.001 {
        text(ctx, "GPU · GENTA · time for one training update · lower is better", hf, muted, x0 + 30, y + 44, alpha: ca * gpu * (1 - m))
        text(ctx, "GPU · GENTA · peak memory while training · lower is better", hf, muted, x0 + 30, y + 44, alpha: ca * gpu * m)
        let labelW: CGFloat = mobile ? 250 : 230
        let bx = x0 + 30 + labelW, bw = cw - labelW - 60 - (mobile ? 250 : 240)
        let rowH = (ch - 118) / CGFloat(tasks.count)
        for (i, k) in tasks.enumerated() {
            let ry = y + 70 + CGFloat(i) * rowH
            let (ra, _) = appear(t, v + tGPU + Double(i) * 0.2, 0.4)
            if ra <= 0 { continue }
            let a = ca * ra * gpu
            text(ctx, k.0, font(semi, 25), white, x0 + 30, ry + 36, alpha: a)
            let g = CGFloat(ease((s - tGPU - 0.3 - Double(i) * 0.2) / 0.9))
            let dw = max(8, bw * g * (CGFloat(k.1 / 7.23) * (1 - m) + CGFloat(k.4 / 6.70) * m))
            let tw = max(8, bw * g * (CGFloat(k.2 / 7.23) * (1 - m) + CGFloat(k.5 / 6.70) * m))
            ctx.setAlpha(a)
            roundRect(ctx, rect(bx, ry + 6, dw, 22), 4, fill: rgb(teal), stroke: nil)
            roundRect(ctx, rect(bx, ry + 36, tw, 22), 4, fill: rgb(torchInk), stroke: nil)
            ctx.setAlpha(ca)
            text(ctx, String(format: "Dovy-AI %.2f s", k.1), vf, plain, bx + dw + 12, ry + 24, alpha: a * (1 - m))
            text(ctx, String(format: "PyTorch %.2f s", k.2), vf, plain, bx + tw + 12, ry + 54, alpha: a * (1 - m))
            text(ctx, String(format: "Dovy-AI %.2f GB", k.4), vf, plain, bx + dw + 12, ry + 24, alpha: a * m)
            text(ctx, String(format: "PyTorch %.2f GB", k.5), vf, plain, bx + tw + 12, ry + 54, alpha: a * m)
            // The gain: the slower task waits for "four tasks out of five" and is drawn in amber.
            let slow = k.1 > k.2
            let (xa, _) = appear(t, v + (slow ? tSlow : tGain + Double(i) * 0.15), 0.3)
            let gf = font(semi, 23)
            text(ctx, k.3, gf, slow ? amber : green, x0 + cw - 26, ry + 24, align: 2, alpha: a * xa * (1 - m))
            text(ctx, k.6, gf, green, x0 + cw - 26, ry + 24, align: 2, alpha: a * xa * m)
        }
        text(ctx, mobile ? "Apple M5 Pro · Dovy-AI on Metal, PyTorch 2.16 on MPS · same model and data · " + gentaLink
                         : "Apple M5 Pro · Metal against MPS (PyTorch 2.16) · same model, batch, seed and data",
             ff, muted, x0 + 30, y + ch - 20, alpha: ca * gpu)
    }
    ctx.setAlpha(1)
}

func scene(_ ctx: CGContext, _ t: Double) {
    title(ctx, t)
    compare(ctx, t)
    if mobile {
        chart(ctx, t, 40, 700, 1000, 620)
        captions(ctx, t, [
            (-9, ["But why would someone rewrite", "a model? From PyTorch, to Dovy-AI?"]),
            (5.0, ["On the CPU: 12× less memory", "on average, and no warm-up."]),
            (9.9, ["On the GPU, GENTA, a research", "general-purpose AI model,"]),
            (14.2, ["trains up to 4.5× faster,"]),
            (16.5, ["with up to 30% less memory."]),
        ])
    } else {
        chart(ctx, t, 860, 270, 960, 520)
        captions(ctx, t, [
            (-9, ["But why would someone rewrite a whole model?", "From PyTorch, to Dovy-AI?"]),
            (4.5, ["Simple: less memory, and faster training."]),
            (7.4, ["On the CPU, the same small models need 12 times", "less memory than PyTorch on average,"]),
            (13.3, ["and up to 18 times less, with no warm-up."]),
            (16.4, ["And on the GPU, GENTA,", "a research general-purpose AI model,"]),
            (20.5, ["trains 2 to 4.5 times faster", "on four tasks out of five,"]),
            (24.7, ["with up to 30% less memory."]),
        ])
    }
}

let cs = CGColorSpace(name: CGColorSpace.sRGB)!
for i in 0..<frames {
    let t = Double(i) / fps
    let ctx = CGContext(data: nil, width: W, height: H, bitsPerComponent: 8, bytesPerRow: 0, space: cs,
                        bitmapInfo: CGImageAlphaInfo.premultipliedLast.rawValue)!
    ctx.draw(plate, in: CGRect(x: 0, y: 0, width: W, height: H))
    header(ctx)
    scene(ctx, t)
    let img = ctx.makeImage()!
    let url = URL(fileURLWithPath: String(format: "%@/%05d.png", outDir, i))
    let dest = CGImageDestinationCreateWithURL(url as CFURL, "public.png" as CFString, 1, nil)!
    CGImageDestinationAddImage(dest, img, nil); CGImageDestinationFinalize(dest)
}
