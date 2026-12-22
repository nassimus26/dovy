// Renders the "Security" scene of the presentation (desktop "a", mobile "ma"), frame by frame,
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
let label = "SECURITY"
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
        text(ctx, "Who is calling?", font(bold, 92), white, CGFloat(W) / 2, 444 + r, align: 1, alpha: a)
        text(ctx, "Checked.", font(bold, 100), teal, CGFloat(W) / 2, 556 + r, align: 1, alpha: a)
    } else {
        text(ctx, "Who is calling?", font(bold, 84), white, titleX, 452 + r, alpha: a)
        text(ctx, "Checked.", font(bold, 84), teal, titleX, 567 + r, alpha: a)
    }
}

let code: [String] = [
    "@Controller(\"/orders\")",
    "@Auth",
    "shared class OrderApi(orders: OrderRepo) {",
    "    @Get(\"/{id}\")",
    "    @Allow(owner = \"order.customerId\")",
    "    fun find(id: Int): Order?",
    "",
    "    @Post(\"/{id}/refund\")",
    "    @Auth(role = \"support\")",
    "    fun refund(id: Int, by: Principal): Receipt",
    "}",
]
// Lines that light up, and when (seconds after the first voice starts).
let marks: [(Int, Double)] = [(1, 1.2), (8, 9.6), (4, 11.2)]

func codeCard(_ ctx: CGContext, _ t: Double, _ x0: CGFloat, _ y0: CGFloat, _ cw: CGFloat, _ ch: CGFloat, fs: CGFloat, lh: CGFloat) {
    let (ca, cr) = appear(t, 0.25, 0.5)
    if ca <= 0 { return }
    ctx.setAlpha(ca)
    let y = y0 + cr
    roundRect(ctx, rect(x0, y, cw, ch), 18, fill: rgb(cardFill), stroke: rgb(cardLine))
    for (i, c) in [0xFF5F57, 0xFEBC2E, 0x28C840].enumerated() {
        ctx.setFillColor(rgb(c)); ctx.fillEllipse(in: rect(x0 + 26 + CGFloat(i) * 26, y + 22, 14, 14))
    }
    text(ctx, "orders.dovy", font(mono, fs * 0.85), muted, x0 + cw / 2, y + 36, align: 1)
    ctx.setFillColor(rgb(cardLine)); ctx.fill(rect(x0, y + 58, cw, 2))
    for (i, l) in code.enumerated() {
        let by = y + 58 + 22 + lh * CGFloat(i + 1) - lh * 0.25
        if let m = marks.first(where: { $0.0 == i }) {
            let (ha, _) = appear(t, v1 + m.1 * k1, 0.3)
            if ha > 0 {
                ctx.setFillColor(rgb(teal, 0.13 * ha)); ctx.fill(rect(x0 + 14, by - lh * 0.78, cw - 28, lh))
                ctx.setFillColor(rgb(teal, ha)); ctx.fill(rect(x0 + 14, by - lh * 0.78, 4, lh))
            }
        }
        draw(ctx, line(colour(l), font(mono, fs)), x0 + 34, by)
    }
    ctx.setAlpha(1)
}

func answerCard(_ ctx: CGContext, _ t: Double, _ x0: CGFloat, _ y0: CGFloat, _ cw: CGFloat, fs: CGFloat, lh: CGFloat) {
    let (a, r) = appear(t, v2 - 0.1, 0.35)
    if a > 0 {
        ctx.setAlpha(a)
        let y = y0 + r
        let ch = 62 + lh * 2 + 10
        roundRect(ctx, rect(x0, y, cw, ch), 16, fill: rgb(cardFill), stroke: rgb(red), lw: 2.5)
        draw(ctx, line([Run(text: "error: ", color: red), Run(text: "GET /orders/stats has no rule", color: white)], font(semi, fs * 1.15)), x0 + 24, y + 44)
        text(ctx, "add @Auth, @Allow or @Public", font(mono, fs), muted, x0 + 24, y + 62 + lh * 0.8)
        text(ctx, "it does not compile", font(mono, fs * 0.85), red, x0 + cw - 24, y + 44, align: 2)
        ctx.setAlpha(1)
    }
    if mobile { return }
    let tiles: [(String, String, Int, Double)] = [
        ("Sign-in", "sessions · JWT · OAuth", teal, 4.6),
        ("Passkeys", "API keys · one-time codes", green, 5.2),
        ("On by default", "CSRF · CORS · headers", amber, 6.6),
    ]
    let tw: CGFloat = 306, th: CGFloat = 100, gap: CGFloat = 21
    for (i, (tt, sub, c, at)) in tiles.enumerated() {
        let (ta, tr) = appear(t, v2 + at - 0.1, 0.35)
        if ta <= 0 { continue }
        let x = x0 + CGFloat(i) * (tw + gap), y = y0 + 62 + lh * 2 + 10 + 18 + tr
        ctx.setAlpha(ta)
        roundRect(ctx, rect(x, y, tw, th), 14, fill: rgb(cardFill), stroke: rgb(c), lw: 2.5)
        text(ctx, tt, font(semi, 29), white, x + 18, y + 43)
        text(ctx, sub, font(mono, 17), c, x + 18, y + 78)
        ctx.setAlpha(1)
    }
}

func scene(_ ctx: CGContext, _ t: Double) {
    title(ctx, t)
    if mobile {
        codeCard(ctx, t, 50, 650, 980, 58 + 22 + 34 * CGFloat(code.count) + 16, fs: 24, lh: 34)
        answerCard(ctx, t, 50, 1150, 980, fs: 25, lh: 38)
        let c = t < v2 - 0.2 ? ["Sign-in, roles and ownership rules,", "built in."] : ["A route without a rule", "does not compile."]
        caption(ctx, c, CGFloat(ease((t - 0.3) / 0.5)))
    } else {
        let x0: CGFloat = 860, y0: CGFloat = 229, cw: CGFloat = 960
        let shrink = CGFloat(ease((t - v2 + 0.4) / 0.45))
        let fs: CGFloat = 23 - 7 * shrink, lh: CGFloat = 33 - 12 * shrink
        let ch = 58 + 22 + lh * CGFloat(code.count) + 16
        codeCard(ctx, t, x0, y0, cw, ch, fs: fs, lh: lh)
        answerCard(ctx, t, x0, y0 + 58 + 22 + 21 * CGFloat(code.count) + 16 + 18, cw, fs: 21, lh: 30)
        let c: [String] = t < v1 + 8.3 * k1 ? ["Sign in with sessions, tokens, Google", "or your company's login, passkeys or API keys."]
            : t < v2 - 0.2 ? ["A rule on every route:", "a role, or a check that the caller owns the data."]
            : t < v2 + 4.4 ? ["A route without a rule does not compile:", "never public by accident."]
            : ["CSRF protection, CORS and security headers", "are on by default."]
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
