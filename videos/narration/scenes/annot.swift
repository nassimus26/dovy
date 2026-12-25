// Renders the "annotations" scene of the presentation (desktop "a", mobile "m"), frame by frame, over a clean
// background plate: Lombok's equivalents (no getters or setters, @Data, @Builder), then debugging into the code an
// annotation generates: a breakpoint on `@Builder`, the generated file opening, stepping line by line in `build()`
// with its variables, and stepping out to the program's file. The stops, lines and values are what lldb gave on the
// compiler of Dovy 0.5.2 for this program. `==` and `hash` of @Data have no code to step: never draw that.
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
let tR: [Double] = mobile ? [3.1, 4.8, 7.3, 9.5] : [6.0, 10.0, 14.8, 17.6, 22.3]
let reasons: [String] = mobile
    ? ["No getters or setters", "@Data: ==, hash, print, copy", "Breakpoint on the annotation", "Step through generated code"]
    : ["No getters or setters", "@Data: ==, hash, print, copy", "@Builder", "Breakpoint on the annotation", "Step through generated code"]
let tBp = mobile ? 7.5 : 17.8         // "a breakpoint": the dot on the line of @Builder
let tGen = mobile ? 9.5 : 20.2        // "the debugger opens": the generated file
let tOut = mobile ? 99.0 : 25.7       // "step out": back in the program's file
// When the debugger is on each line of build() in the generated file.
let steps: [(Double, Int)] = mobile
    ? [(9.9, 12), (10.6, 13), (11.1, 16), (11.6, 17), (12.3, 20)]
    : [(20.6, 12), (22.6, 13), (23.1, 16), (23.6, 17), (24.3, 20)]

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
func P(_ s: String) -> Run { Run(text: s, color: plain) }
func S(_ s: String) -> Run { Run(text: s, color: str) }
func D(_ s: String) -> Run { Run(text: s, color: num) }
func C(_ s: String) -> Run { Run(text: s, color: comment) }
// Colours a line of Dovy code, strings included.
let words2: Set<String> = ["class", "fun", "let", "return", "value", "pub", "var", "if", "null", "self"]
func code(_ text: String) -> [Run] {
    var runs: [Run] = []
    var word = "", inString = false
    func flush() {
        guard !word.isEmpty else { return }
        let c = word.hasPrefix("@") ? ann : words2.contains(word) ? kw : word.first!.isUppercase ? ty : plain
        runs.append(Run(text: word, color: c)); word = ""
    }
    for ch in text {
        if inString { word.append(ch); if ch == "\"" { runs.append(Run(text: word, color: str)); word = ""; inString = false }; continue }
        if ch == "\"" { flush(); word = "\""; inString = true }
        else if ch.isLetter || ch.isNumber || ch == "@" || ch == "_" { word.append(ch) }
        else { flush(); runs.append(Run(text: String(ch), color: plain)) }
    }
    flush()
    return runs
}
// customer.dovy, whole, and lines 9 to 21 of customer.generated.dovy, as the build writes them.
let program: [String] = [
    "@Data",
    "@Builder",
    "class Customer(pub var id: Int, pub var name: String)",
    "",
    "fun main() {",
    "    let made = Customer.builder().id(1).name(\"Grace\").build()",
    "    let a = made.ok() ?? Customer(0, \"none\")",
    "    let b = a.copy(name = \"Ada\")",
    "    print(a)",
    "    print(a == b)",
    "}",
]
let generatedFrom = 9
let generated: [String] = [
    "    pub fun id(value: Int): CustomerBuilder = self.copy(__id = value)",
    "    pub fun name(value: String): CustomerBuilder = self.copy(__name = value)",
    "    pub fun build(): Result<Customer, BuildError> {",
    "        let __v_id = __id",
    "        if __v_id == null {",
    "            return Err(BuildError.MissingField(\"id\"))",
    "        }",
    "        let __v_name = __name",
    "        if __v_name == null {",
    "            return Err(BuildError.MissingField(\"name\"))",
    "        }",
    "        return Ok(Customer(id = __v_id, name = __v_name))",
    "    }",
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
// A file in the editor: numbered lines, the line the debugger is on (`current`, 0 for none) and a breakpoint.
func file(_ ctx: CGContext, _ texts: [String], _ first: Int, _ f: CTFont, _ size: CGFloat, _ x: CGFloat, _ y: CGFloat, _ w: CGFloat,
          _ lh: CGFloat, _ a: CGFloat, current: Int, currentAlpha: CGFloat, breakpoint: Int, breakAlpha: CGFloat) {
    if a <= 0.001 { return }
    let gutter: CGFloat = mobile ? 52 : 56
    for (i, l) in texts.enumerated() {
        let n = first + i, by = y + CGFloat(i) * lh
        if n == current && currentAlpha > 0 {
            ctx.setFillColor(rgb(0x30D0E4, 0.16 * a * currentAlpha)); ctx.fill(rect(x - 14, by - size * 0.98, w + 14, lh))
            ctx.setFillColor(rgb(0x30D0E4, a * currentAlpha)); ctx.fill(rect(x - 14, by - size * 0.98, 4, lh))
        }
        if n == breakpoint && breakAlpha > 0 {
            ctx.setFillColor(rgb(0xFF5F57, a * breakAlpha))
            let d = size * 0.62 * (0.6 + 0.4 * breakAlpha)
            ctx.fillEllipse(in: rect(x - 6 - d / 2 + 6, by - size * 0.34 - d / 2, d, d))
        }
        text(ctx, String(n), f, comment, x + gutter - 18, by, align: 2, alpha: a * (n == breakpoint && breakAlpha > 0.5 ? 0 : 0.9))
        if !l.isEmpty {
            // A line longer than the window is cut at its edge, as an editor cuts it.
            ctx.saveGState(); ctx.clip(to: rect(x - 20, by - lh, w + 20, lh * 2))
            draw(ctx, line(code(l), f, alpha: a), x + gutter, by)
            ctx.restoreGState()
        }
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
    // The program, then the generated file while the debugger is in it, then the program again.
    let inGen = CGFloat(ease((s - tGen) / 0.3) * (1 - ease((s - tOut) / 0.3)))
    let inOwn = 1 - CGFloat(ease((s - tGen + 0.25) / 0.25)) + CGFloat(ease((s - tOut - 0.05) / 0.3))
    text(ctx, "customer.dovy", font(mono, 19), muted, x0 + 110, y + 39, alpha: ca * min(1, inOwn))
    draw(ctx, line([Run(text: "customer.generated.dovy", color: teal), Run(text: "   written by the build", color: comment)], font(mono, 19), alpha: ca * inGen), x0 + 110, y + 39)
    let size: CGFloat = mobile ? 22 : 22, lh: CGFloat = mobile ? 32 : 30
    let f = font(mono, size), cx = x0 + 30, cy = y + 96
    let dot = CGFloat(ease((s - tBp) / 0.3))
    let back = CGFloat(ease((s - tOut - 0.15) / 0.3))
    file(ctx, program, 1, f, size, cx, cy + (mobile ? 30 : 16), cw - 60, lh + (mobile ? 6 : 4), ca * min(1, inOwn),
         current: 6, currentAlpha: back, breakpoint: 2, breakAlpha: dot)
    var now = 0
    for (at, n) in steps where s >= at { now = n }
    file(ctx, generated, generatedFrom, f, size, cx, cy, cw - 60, lh, ca * inGen,
         current: now, currentAlpha: 1, breakpoint: 0, breakAlpha: 0)
    // The variables of build(), once the line that sets each has run.
    if inGen > 0 {
        let vy = cy + CGFloat(generated.count) * lh + (mobile ? 26 : 22)
        ctx.setStrokeColor(rgb(cardLine, ca * inGen)); ctx.setLineWidth(1.5)
        ctx.move(to: CGPoint(x: x0 + 30, y: HF - (vy - 30))); ctx.addLine(to: CGPoint(x: x0 + cw - 30, y: HF - (vy - 30))); ctx.strokePath()
        text(ctx, "VARIABLES", font(mono, 17), muted, cx, vy + 2, alpha: ca * inGen, kern: 1.2)
        let a1 = CGFloat(ease((s - steps[1].0) / 0.3)), a2 = CGFloat(ease((s - steps[3].0) / 0.3))
        let vf = font(mono, mobile ? 22 : 21)
        draw(ctx, line([P("__v_id"), C(" = "), D("1")], vf, alpha: ca * inGen * a1), cx + 150, vy + 3)
        draw(ctx, line([P("__v_name"), C(" = "), S("\"Grace\"")], vf, alpha: ca * inGen * a2), cx + 340, vy + 3)
    }
}

func scene(_ ctx: CGContext, _ t: Double) {
    title(ctx, t)
    if mobile {
        card(ctx, t, 40, 630, 1000, 590)
        ticks(ctx, t, 150, 1274, 43, 28)
        captions(ctx, t, [
            (-9, ["Tired of writing getters,", "setters and equals?"]),
            (3.0, ["Dovy needs no getters, and the", "Data annotation writes the rest."]),
            (7.2, ["Put a breakpoint on an annotation,"]),
            (9.4, ["and the debugger steps through the", "code it generated, line by line."]),
        ])
    } else {
        ticks(ctx, t, titleX, 612, 47, 31)
        card(ctx, t, 860, 250, 960, 560)
        captions(ctx, t, [
            (-9, ["Tired of writing getters, setters and equals?", "Or of guessing what an annotation generated?"]),
            (5.9, ["Dovy reads fields directly:", "no getters, no setters."]),
            (9.7, ["The Data annotation gives a class equality,", "hashing, printing and copy."]),
            (14.7, ["Builder adds a builder.", "And nothing is hidden:"]),
            (17.5, ["put a breakpoint on the annotation, and the", "debugger opens the code it generated."]),
            (22.2, ["Step through it line by line,", "watch the variables,"]),
            (25.2, ["then step out, back to your own file."]),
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
