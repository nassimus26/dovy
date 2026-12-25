// Renders the "GPU benchmark" scene of the presentation (desktop "a", mobile "m"), frame by frame, over a clean
// background plate: why rewrite a model from PyTorch to Dovy-AI, then GENTA's time and peak memory, task by task.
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
let label = "GPU BENCHMARK"
let green = 0x7FE0A8, amber = 0xF5A65B, torchInk = 0x6B7F99
let WF = CGFloat(W)

// The moments of the voice (seconds after it starts): the two reasons, the model, the figures, the turn to memory.
let tFast = mobile ? 3.4 : 4.9, tPeak = mobile ? 4.7 : 6.0
let tModel = mobile ? 6.6 : 7.8, tBars = mobile ? 3.4 : 12.4
let tGain = mobile ? 8.2 : 17.8, tSlow = mobile ? 9.6 : 19.8, tMem = mobile ? 11.2 : 21.6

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
        ctx.setFillColor(rgb(0x27CEDE)); ctx.fill(rect(100, 168, 1320, 4))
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
func title(_ ctx: CGContext, _ t: Double) {
    let (a, r) = appear(t, 0.05, 0.5)
    if mobile {
        text(ctx, "Why rewrite", font(bold, 100), white, WF / 2, 444 + r, align: 1, alpha: a)
        text(ctx, "in Dovy-AI?", font(bold, 100), teal, WF / 2, 556 + r, align: 1, alpha: a)
    } else {
        text(ctx, "Why rewrite", font(bold, 106), white, titleX, 452 + r, alpha: a)
        text(ctx, "in Dovy-AI?", font(bold, 106), teal, titleX, 567 + r, alpha: a)
    }
}
// The two reasons, under the title, each as the voice says it.
func reasons(_ ctx: CGContext, _ t: Double) {
    let items: [(String, Double)] = [("Faster training", tFast), ("Lower memory peak", tPeak)]
    for (i, it) in items.enumerated() {
        let (a, r) = appear(t, v + it.1, 0.35)
        if a <= 0 { continue }
        ctx.setAlpha(a)
        if mobile {
            let l = line([Run(text: it.0, color: green)], font(mono, 30))
            let w = width(l) + 44, x = WF / 2 + (i == 0 ? -w - 14 : 14)
            check(ctx, x + 14, 630 + r, 28, rgb(green))
            draw(ctx, l, x + 40, 640 + r)
        } else {
            let y = 660 + CGFloat(i) * 58 + r
            check(ctx, titleX + 16, y - 12, 34, rgb(green))
            text(ctx, it.0, font(mono, 38), green, titleX + 52, y)
        }
        ctx.setAlpha(1)
    }
}

func chart(_ ctx: CGContext, _ t: Double, _ x0: CGFloat, _ y0: CGFloat, _ cw: CGFloat, _ ch: CGFloat) {
    let (ca, cr) = appear(t, v + (mobile ? -0.25 : tModel), 0.5)
    if ca <= 0 { return }
    ctx.setAlpha(ca)
    let y = y0 + cr
    roundRect(ctx, rect(x0, y, cw, ch), 18, fill: rgb(cardFill), stroke: rgb(cardLine))
    // 0 while the chart shows time, 1 once it shows memory.
    let m = CGFloat(ease((t - v - tMem) / 0.6))
    let hf = font(mono, 19)
    text(ctx, "GENTA · time for one training update · lower is better", hf, muted, x0 + 30, y + 44, alpha: ca * (1 - m))
    text(ctx, "GENTA · peak memory while training · lower is better", hf, muted, x0 + 30, y + 44, alpha: ca * m)
    let labelW: CGFloat = mobile ? 250 : 230
    let bx = x0 + 30 + labelW, bw = cw - labelW - 60 - (mobile ? 250 : 240)
    let rowH = (ch - 118) / CGFloat(tasks.count)
    let vf = font(mono, 20)
    for (i, k) in tasks.enumerated() {
        let ry = y + 70 + CGFloat(i) * rowH
        let (ra, _) = appear(t, v + tBars - 0.4 + Double(i) * 0.25, 0.4)
        if ra <= 0 { continue }
        ctx.setAlpha(ca * ra)
        text(ctx, k.0, font(semi, 25), white, x0 + 30, ry + 36)
        let g = CGFloat(ease((t - v - tBars - Double(i) * 0.25) / 0.9))
        let dw = max(8, bw * g * (CGFloat(k.1 / 7.23) * (1 - m) + CGFloat(k.4 / 6.70) * m))
        let tw = max(8, bw * g * (CGFloat(k.2 / 7.23) * (1 - m) + CGFloat(k.5 / 6.70) * m))
        roundRect(ctx, rect(bx, ry + 6, dw, 22), 4, fill: rgb(teal), stroke: nil)
        roundRect(ctx, rect(bx, ry + 36, tw, 22), 4, fill: rgb(torchInk), stroke: nil)
        text(ctx, String(format: "Dovy-AI %.2f s", k.1), vf, plain, bx + dw + 12, ry + 24, alpha: ca * ra * (1 - m))
        text(ctx, String(format: "PyTorch %.2f s", k.2), vf, plain, bx + tw + 12, ry + 54, alpha: ca * ra * (1 - m))
        text(ctx, String(format: "Dovy-AI %.2f GB", k.4), vf, plain, bx + dw + 12, ry + 24, alpha: ca * ra * m)
        text(ctx, String(format: "PyTorch %.2f GB", k.5), vf, plain, bx + tw + 12, ry + 54, alpha: ca * ra * m)
        // The gain: the slower task waits for "four tasks out of five" and is drawn in amber.
        let slow = k.1 > k.2
        let (xa, _) = appear(t, v + (slow ? tSlow : tGain + Double(i) * 0.15), 0.3)
        if xa > 0 {
            let gf = font(semi, 23)
            text(ctx, k.3, gf, slow ? amber : green, x0 + cw - 26, ry + 24, align: 2, alpha: ca * ra * xa * (1 - m))
            text(ctx, k.6, gf, green, x0 + cw - 26, ry + 24, align: 2, alpha: ca * ra * xa * m)
        }
        ctx.setAlpha(ca)
    }
    text(ctx, mobile ? "Apple M5 Pro · Dovy-AI on Metal, PyTorch 2.16 on MPS · same model and data"
                     : "Apple M5 Pro · Metal against MPS (PyTorch 2.16) · same model, batch, seed and data · dovy.cc/genta",
         font(mono, mobile ? 15 : 15.5), muted, x0 + 30, y + ch - 20)
    ctx.setAlpha(1)
}

func scene(_ ctx: CGContext, _ t: Double) {
    title(ctx, t)
    reasons(ctx, t)
    if mobile {
        chart(ctx, t, 40, 700, 1000, 620)
        captions(ctx, t, [
            (-9, ["Why rewrite a model", "from PyTorch to Dovy-AI?"]),
            (3.2, ["Faster training,", "and a lower memory peak."]),
            (6.4, ["GENTA, rewritten: up to 4.5× faster", "on the same GPU,"]),
            (11.0, ["with up to 30% less memory."]),
        ])
    } else {
        chart(ctx, t, 860, 270, 960, 520)
        captions(ctx, t, [
            (-9, ["But why would anyone rewrite a whole model", "from PyTorch to Dovy-AI?"]),
            (3.9, ["Simple: faster training, and a lower memory peak."]),
            (7.6, ["Take GENTA, a model that learns", "text, speech, audio and video."]),
            (12.3, ["Rewritten in Dovy-AI and measured on the same Apple GPU,"]),
            (16.5, ["one training update runs 2 to 4.5 times faster", "on four tasks out of five,"]),
            (21.5, ["and its memory peak is up to 30% lower."]),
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
