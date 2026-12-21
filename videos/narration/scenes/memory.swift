// Renders the "AI benchmark" memory scene of the presentation (desktop "a", mobile "ma"), frame by frame,
// over a clean background plate, in the look of the other scenes.
// Args: scene(a or ma) plate.png outDir frames fps voiceStart1 voiceStart2 [stretch]
import AppKit
import CoreText

let args = CommandLine.arguments
let scene = args[1], platePath = args[2], outDir = args[3]
let frames = Int(args[4])!, fps = Double(args[5])!
let v1 = Double(args[6])!, v2 = Double(args[7])!
// Optional: stretches the moments inside the first line (for a longer narration, such as the Arabic one).
let k1 = args.count > 8 ? Double(args[8])! : 1.0
let mobile = scene.hasPrefix("m")

for f in ["RedHatDisplay.ttf", "RedHatMono.ttf"] {
    CTFontManagerRegisterFontsForURL(URL(fileURLWithPath: "/private/tmp/claude-501/s/710323530167/scratchpad/fonts/" + f) as CFURL, .process, nil)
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
let green = 0x7FE0A8, amber = 0xF5A65B, red = 0xFF7A7A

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
        for (i, l) in lines.enumerated() { text(ctx, l, f, capInk, CGFloat(W) / 2, 1425 + CGFloat(i) * 60, align: 1, alpha: a) }
    } else {
        let f = font(med, 38)
        let base: CGFloat = lines.count == 1 ? 955 : 926
        for (i, l) in lines.enumerated() { text(ctx, l, f, capInk, 960, base + CGFloat(i) * 57, align: 1, alpha: a) }
    }
}
func title(_ ctx: CGContext, _ t: Double) {
    let (a, r) = appear(t, 0.05, 0.5)
    if mobile {
        text(ctx, "12× less", font(bold, 100), white, CGFloat(W) / 2, 444 + r, align: 1, alpha: a)
        text(ctx, "memory.", font(bold, 100), teal, CGFloat(W) / 2, 556 + r, align: 1, alpha: a)
    } else {
        text(ctx, "12× less", font(bold, 106), white, titleX, 452 + r, alpha: a)
        text(ctx, "memory.", font(bold, 106), teal, titleX, 567 + r, alpha: a)
    }
}

let models: [(String, Double, Double)] = [
    ("Perceptron", 60.5, 785.2),
    ("Image classifier", 156.8, 788.7),
    ("Transformer", 43.7, 797.8),
]
func chart(_ ctx: CGContext, _ t: Double, _ x0: CGFloat, _ y0: CGFloat, _ cw: CGFloat, _ ch: CGFloat) {
    let (ca, cr) = appear(t, 0.25, 0.5)
    if ca <= 0 { return }
    ctx.setAlpha(ca)
    let y = y0 + cr
    roundRect(ctx, rect(x0, y, cw, ch), 18, fill: rgb(cardFill), stroke: rgb(cardLine))
    let k: CGFloat = mobile ? 1.0 : 1.0
    text(ctx, "peak memory while training · lower is better", font(mono, 19 * k), muted, x0 + 30, y + 44)
    let labelW: CGFloat = mobile ? 280 : 250
    let bx = x0 + 30 + labelW, bw = cw - labelW - 60 - 170
    let rowH = (ch - 110) / 3
    for (i, (name, dovy, torch)) in models.enumerated() {
        let ry = y + 78 + CGFloat(i) * rowH
        let (ra, _) = appear(t, 0.6 + Double(i) * 0.35, 0.4)
        if ra <= 0 { continue }
        ctx.setAlpha(ca * ra)
        text(ctx, name, font(semi, 27), white, x0 + 30, ry + 38)
        let g = CGFloat(ease((t - 0.8 - Double(i) * 0.35) / 0.9))
        let dw = max(8, bw * CGFloat(dovy / 800) * g), tw = max(8, bw * CGFloat(torch / 800) * g)
        roundRect(ctx, rect(bx, ry + 12, dw, 26), 4, fill: rgb(teal), stroke: nil)
        text(ctx, String(format: "Dovy %.0f MB", dovy), font(mono, 21), plain, bx + dw + 12, ry + 33)
        roundRect(ctx, rect(bx, ry + 50, tw, 26), 4, fill: rgb(0x6B7F99), stroke: nil)
        text(ctx, String(format: "PyTorch %.0f MB", torch), font(mono, 21), plain, bx + tw + 12, ry + 71)
        let (xa, _) = appear(t, 2.2 + Double(i) * 0.3, 0.3)
        if xa > 0 {
            ctx.setAlpha(ca * ra * xa)
            text(ctx, String(format: "%.0f× less", torch / dovy), font(semi, 24), green, x0 + cw - 26, ry + 33, align: 2)
        }
        ctx.setAlpha(ca)
    }
    text(ctx, "CPU · PyTorch 2.16, 4 threads · mean of 5 runs · bench/PERF.md 2026-12-21", font(mono, mobile ? 15 : 16), muted, x0 + 30, y + ch - 22)
    ctx.setAlpha(1)
}

func scene(_ ctx: CGContext, _ t: Double) {
    title(ctx, t)
    let (ba, br) = appear(t, v2, 0.35)
    if mobile {
        chart(ctx, t, 40, 700, 1000, 560)
        if ba > 0 { text(ctx, "up to 18× on the transformer", font(mono, 30), green, CGFloat(W) / 2, 640 + br, align: 1, alpha: ba) }
        caption(ctx, ["12× less memory than PyTorch", "on average. No warm-up."], CGFloat(ease((t - 0.3) / 0.5)))
    } else {
        chart(ctx, t, 860, 270, 960, 520)
        if ba > 0 { text(ctx, "up to 18×", font(mono, 40), green, titleX, 660 + br, alpha: ba) }
        let c = t < v2 + 2.2 ? ["Same models, twelve times less memory than PyTorch", "on average, and up to eighteen times less,"]
            : ["with no warm-up:", "each model is one small native executable."]
        caption(ctx, c, CGFloat(ease((t - 0.3) / 0.5)))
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
