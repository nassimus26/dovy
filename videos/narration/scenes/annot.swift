// Renders the "annotations" scene of the presentation (desktop "a", mobile "m"), frame by frame, over a clean
// background plate: Lombok's equivalents (no getters or setters, @Data, @Builder), then how the code an annotation
// generates is seen (`dovy expand`) and reached by the debugger. The code and the two outputs were run on Dovy
// 0.5.1. The debugger stops in a generated method by name; it cannot step line by line inside it, so never draw that.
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
let label = "ANNOTATIONS"
let green = 0x7FE0A8, str = 0x9BE28A, num = 0xF5A65B, comment = 0x6F8AA8
let WF = CGFloat(W)

// The moments of the voice (seconds after it starts).
let tR: [Double] = mobile ? [3.0, 4.7, 7.3, 10.7] : [6.0, 10.0, 15.1, 19.9, 23.1]
let reasons: [String] = mobile
    ? ["No getters or setters", "@Data: ==, hash, print, copy", "dovy expand shows the code", "The debugger stops in it"]
    : ["No getters or setters", "@Data: ==, hash, print, copy", "@Builder", "dovy expand shows the code", "The debugger stops in it"]
let tOwn = mobile ? 7.2 : 16.5        // "your own annotation": the card turns to the generated code
let tDbg = mobile ? 10.6 : 23.0       // "the debugger"

func header(_ ctx: CGContext) {
    if !mobile {
        ctx.setFillColor(rgb(0x27CEDE)); ctx.fill(rect(100, 168, 230, 4))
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
func A(_ s: String) -> Run { Run(text: s, color: ann) }
func S(_ s: String) -> Run { Run(text: s, color: str) }
func D(_ s: String) -> Run { Run(text: s, color: num) }
func C(_ s: String) -> Run { Run(text: s, color: comment) }
func G(_ s: String) -> Run { Run(text: s, color: green) }
let classCode: [[Run]] = [
    [A("@Data")],
    [A("@Builder")],
    [K("class"), P(" "), T("Customer"), P("(id: "), T("Int"), P(", "), K("pub var"), P(" name: "), T("String"), P(")")],
    [],
    [K("let"), P(" a = Customer("), D("1"), P(", "), S("\"Ada\""), P(")")],
    [P("a.name = "), S("\"Grace\""), P("             "), C("// no setter")],
    [K("let"), P(" b = a.copy(name = "), S("\"Lin\""), P(")")],
    [P("print(a == b)                "), C("// false")],
    [P("print(a)   "), C("// Customer(id=1, name=Grace)")],
]
let expandOut: [[Run]] = [
    [G("$ "), P("dovy expand customer.dovy")],
    [C("// Generated by @Describe")],
    [K("extend"), P(" "), T("Customer"), P(" {")],
    [P("    "), K("fun"), P(" describe(): "), T("String"), P(" {")],
    [P("        "), K("let"), P(" head = "), S("\"a Customer\"")],
    [P("        "), K("let"), P(" tail = "), S("\"id, name\"")],
    [P("        "), K("return"), P(" head + "), S("\" with \""), P(" + tail")],
    [P("    }")],
    [P("}")],
]
let debugOut: [[Run]] = [
    [G("(lldb) "), P("breakpoint set -r Customer.describe")],
    [G("* frame #0: "), P("Customer.describe at customer.dovy:15")],
    [C("  frame #1: main at customer.dovy:22")],
]

func title(_ ctx: CGContext, _ t: Double) {
    let (a, r) = appear(t, 0.05, 0.5)
    if mobile {
        text(ctx, "Less boilerplate.", font(bold, 96), white, WF / 2, 444 + r, align: 1, alpha: a)
        text(ctx, "Nothing hidden.", font(bold, 96), teal, WF / 2, 556 + r, align: 1, alpha: a)
    } else {
        text(ctx, "Less boilerplate.", font(bold, 88), white, titleX, 420 + r, alpha: a)
        text(ctx, "Nothing hidden.", font(bold, 88), teal, titleX, 520 + r, alpha: a)
    }
}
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
func lines(_ ctx: CGContext, _ code: [[Run]], _ f: CTFont, _ x: CGFloat, _ y: CGFloat, _ lh: CGFloat, _ a: CGFloat, _ t0: Double, _ t: Double, _ each: Double) {
    if a <= 0.001 { return }
    for (i, runs) in code.enumerated() where !runs.isEmpty {
        let la = CGFloat(ease((t - t0 - Double(i) * each) / 0.3))
        if la <= 0 { continue }
        draw(ctx, line(runs, f, alpha: a * la), x, y + CGFloat(i) * lh)
    }
}
func card(_ ctx: CGContext, _ t: Double, _ x0: CGFloat, _ y0: CGFloat, _ cw: CGFloat, _ ch: CGFloat) {
    let (ca, cr) = appear(t, 0.25, 0.5)
    if ca <= 0 { return }
    let y = y0 + cr, s = t - v
    ctx.setAlpha(ca)
    roundRect(ctx, rect(x0, y, cw, ch), 18, fill: rgb(cardFill), stroke: rgb(cardLine))
    for (i, c) in [0xFF5F57, 0xFEBC2E, 0x28C840].enumerated() {
        ctx.setFillColor(rgb(c)); ctx.fillEllipse(in: rect(x0 + 28 + CGFloat(i) * 22, y + 26, 13, 13))
    }
    ctx.setAlpha(1)
    // First the class, then what a hand-written annotation generated, then the debugger in it.
    let second = CGFloat(ease((s - tOwn) / 0.3)), first = CGFloat(1 - ease((s - tOwn + 0.3) / 0.3))
    text(ctx, "customer.dovy", font(mono, 19), muted, x0 + 110, y + 39, alpha: ca * first)
    text(ctx, "terminal", font(mono, 19), muted, x0 + 110, y + 39, alpha: ca * second)
    let f = font(mono, mobile ? 25 : 24), lh: CGFloat = mobile ? 36 : 33
    lines(ctx, classCode, f, x0 + 34, y + 96, lh, ca * first, 0.5, t, 0.2)
    let f2 = font(mono, mobile ? 25 : 22), lh2: CGFloat = mobile ? 35 : 29
    lines(ctx, expandOut, f2, x0 + 34, y + 92, lh2, ca * second, v + tOwn + 0.4, t, 0.16)
    let dy = y + 92 + 9 * lh2 + (mobile ? 40 : 30)
    let da = CGFloat(ease((s - tDbg) / 0.3))
    if da > 0 {
        ctx.setAlpha(ca * da)
        ctx.setStrokeColor(rgb(cardLine)); ctx.setLineWidth(1.5)
        ctx.move(to: CGPoint(x: x0 + 30, y: HF - (dy - 30))); ctx.addLine(to: CGPoint(x: x0 + cw - 30, y: HF - (dy - 30))); ctx.strokePath()
        ctx.setAlpha(1)
        lines(ctx, debugOut, f2, x0 + 34, dy + 6, lh2, ca * da, v + tDbg, t, 0.25)
    }
}

func scene(_ ctx: CGContext, _ t: Double) {
    title(ctx, t)
    if mobile {
        card(ctx, t, 40, 630, 1000, 560)
        ticks(ctx, t, 150, 1244, 43, 28)
        captions(ctx, t, [
            (-9, ["Tired of writing getters,", "setters and equals?"]),
            (2.9, ["Dovy needs no getters, and the", "Data annotation writes the rest."]),
            (7.2, ["Dovy expand prints what your", "own annotations generate,"]),
            (10.5, ["and the debugger stops in it."]),
        ])
    } else {
        ticks(ctx, t, titleX, 612, 47, 31)
        card(ctx, t, 860, 270, 960, 520)
        captions(ctx, t, [
            (-9, ["Tired of writing getters, setters and equals?", "Or of guessing what an annotation generated?"]),
            (5.9, ["Dovy reads fields directly:", "no getters, no setters."]),
            (9.9, ["The Data annotation gives a class equality,", "hashing, printing and copy."]),
            (15.0, ["Builder adds a builder."]),
            (16.5, ["And when you write your own annotation,", "nothing is hidden:"]),
            (19.8, ["the dovy expand command prints", "the code it generates,"]),
            (23.0, ["and the debugger stops in it, by name."]),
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
