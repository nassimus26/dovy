// Renders the "math and data science" scene of the presentation (desktop "a", mobile "m"), frame by frame, over a
// clean background plate: why a mathematician or a data scientist should use Dovy, as a question and four reasons.
// It replaces the "Write math as it reads" and "Data science, typed" scenes. The code shown runs on Dovy 0.5.1 and
// prints the two values in its comments.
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
let label = "MATH · DATA SCIENCE"
let green = 0x7FE0A8, str = 0x9BE28A, num = 0xF5A65B, comment = 0x6F8AA8
let WF = CGFloat(W)

// The moments of the voice (seconds after it starts): the four reasons, then each tool as it is named.
let tR: [Double] = mobile ? [3.8, 5.2, 6.5, 8.2] : [4.1, 8.9, 12.1, 15.6]
let reasons: [String] = mobile
    ? ["Reads like math", "Native speed", "Checked before it runs", "pandas · plots · Jupyter"]
    : ["Reads like the math", "Native speed", "Checked before it runs", "Your tools stay"]
let tools: [(String, Double)] = [("NumPy", 17.3), ("pandas", 18.1), ("SciPy", 18.8), ("matplotlib", 19.6), ("Jupyter", 20.4)]

func header(_ ctx: CGContext) {
    if !mobile {
        ctx.setFillColor(rgb(0x27CEDE)); ctx.fill(rect(100, 168, 380, 4))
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
func K(_ s: String) -> Run { Run(text: s, color: kw) }
func P(_ s: String) -> Run { Run(text: s, color: plain) }
func T(_ s: String) -> Run { Run(text: s, color: ty) }
func D(_ s: String) -> Run { Run(text: s, color: num) }
func C(_ s: String) -> Run { Run(text: s, color: comment) }
let dovyCode: [[Run]] = [
    [K("import"), P(" tensor.{Tensor, matrix, vector}")],
    [],
    [K("let"), P(" a: "), T("Tensor<f64>"), P(" = matrix([["), D("4.0"), P(", "), D("1.0"), P("], ["), D("2.0"), P(", "), D("3.0"), P("]])")],
    [K("let"), P(" x: "), T("Tensor<f64>"), P(" = vector(["), D("1.0"), P(", "), D("2.0"), P("])")],
    [K("let"), P(" y = a @ x + "), D("0.5"), P(" * x")],
    [K("let"), P(" residual = y - a.t @ x")],
    [P("print(y)                       "), C("// [6.5, 9]")],
    [P("print(residual.mean().item())  "), C("// 0.25")],
]

func title(_ ctx: CGContext, _ t: Double) {
    let (a, r) = appear(t, 0.05, 0.5)
    if mobile {
        text(ctx, "Why Dovy for", font(bold, 100), white, WF / 2, 444 + r, align: 1, alpha: a)
        text(ctx, "math and data?", font(bold, 100), teal, WF / 2, 556 + r, align: 1, alpha: a)
    } else {
        text(ctx, "Why Dovy for", font(bold, 100), white, titleX, 440 + r, alpha: a)
        text(ctx, "math and data?", font(bold, 100), teal, titleX, 550 + r, alpha: a)
    }
}
// One tick per reason, as the voice gives it.
func ticks(_ ctx: CGContext, _ t: Double, _ x: CGFloat, _ y0: CGFloat, _ step: CGFloat, _ size: CGFloat) {
    for (i, name) in reasons.enumerated() {
        let (a, r) = appear(t, v + tR[i], 0.35)
        if a <= 0 { continue }
        ctx.setAlpha(a)
        let y = y0 + CGFloat(i) * step + r
        check(ctx, x + 16, y - size * 0.32, size * 0.9, rgb(green))
        text(ctx, name, font(mono, size), green, x + 50, y)
        ctx.setAlpha(1)
    }
}
func card(_ ctx: CGContext, _ t: Double, _ x0: CGFloat, _ y0: CGFloat, _ cw: CGFloat, _ ch: CGFloat) {
    let (ca, cr) = appear(t, 0.25, 0.5)
    if ca <= 0 { return }
    let y = y0 + cr
    ctx.setAlpha(ca)
    roundRect(ctx, rect(x0, y, cw, ch), 18, fill: rgb(cardFill), stroke: rgb(cardLine))
    for (i, c) in [0xFF5F57, 0xFEBC2E, 0x28C840].enumerated() {
        ctx.setFillColor(rgb(c)); ctx.fillEllipse(in: rect(x0 + 28 + CGFloat(i) * 22, y + 26, 13, 13))
    }
    ctx.setAlpha(1)
    text(ctx, "model.dovy", font(mono, 19), muted, x0 + 110, y + 39, alpha: ca)
    text(ctx, "Dovy", font(mono, 19), muted, x0 + cw - 30, y + 39, align: 2, alpha: ca)
    let f = font(mono, mobile ? 25.5 : 24), lh: CGFloat = mobile ? 37 : 33
    for (i, runs) in dovyCode.enumerated() where !runs.isEmpty {
        let la = CGFloat(ease((t - 0.5 - Double(i) * 0.2) / 0.3))
        if la <= 0 { continue }
        draw(ctx, line(runs, f, alpha: ca * la), x0 + 34, y + 96 + CGFloat(i) * lh)
    }
    if mobile {
        ctx.setStrokeColor(rgb(cardLine)); ctx.setLineWidth(1.5)
        ctx.move(to: CGPoint(x: x0 + 30, y: CGFloat(H) - (y + 392))); ctx.addLine(to: CGPoint(x: x0 + cw - 30, y: CGFloat(H) - (y + 392))); ctx.strokePath()
        ticks(ctx, t, x0 + 24, y + 446, 46, 29)
    } else {
        // The tools that stay, each as it is named.
        let (ha, _) = appear(t, v + tR[3], 0.3)
        text(ctx, "your tools stay, typed", font(mono, 19), muted, x0 + 34, y + 408, alpha: ca * ha)
        var x = x0 + 34
        for (name, at) in tools {
            let l = line([Run(text: name, color: white)], font(semi, 25))
            let w = width(l) + 44
            let (a, r) = appear(t, v + at, 0.3)
            if a > 0 {
                ctx.setAlpha(a)
                roundRect(ctx, rect(x, y + 432 + r, w, 52), 12, fill: rgb(0x10233A), stroke: rgb(teal, 0.55))
                draw(ctx, l, x + 22, y + 466 + r)
                ctx.setAlpha(1)
            }
            x += w + 14
        }
    }
}

func scene(_ ctx: CGContext, _ t: Double) {
    title(ctx, t)
    if mobile {
        card(ctx, t, 40, 700, 1000, 620)
        captions(ctx, t, [
            (-9, ["Why should a mathematician use Dovy?", "Or a data scientist?"]),
            (3.6, ["Math that reads like math,", "at native speed,"]),
            (6.4, ["checked before it runs."]),
            (8.0, ["And you keep pandas, plots", "and Jupyter."]),
        ])
    } else {
        ticks(ctx, t, titleX, 650, 52, 33)
        card(ctx, t, 860, 270, 960, 520)
        captions(ctx, t, [
            (-9, ["So why should a mathematician use Dovy?", "Or a data scientist?"]),
            (4.0, ["Because the math reads like the math:", "matrices, operators and statistics."]),
            (8.8, ["Because it runs at native speed, loops included."]),
            (12.0, ["Because every notebook cell is type-checked", "before it runs."]),
            (15.5, ["And because you keep your tools: NumPy, pandas,", "SciPy, matplotlib and Jupyter."]),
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
