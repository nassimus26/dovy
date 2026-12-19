// Renders the two "Services" scenes of the presentation, frame by frame, over a
// clean background plate, in the look of the other scenes.
// Args: scene(a|b|ma|mb) plate.png outDir frames fps [voiceStart1 voiceStart2]
import AppKit
import CoreText

let args = CommandLine.arguments
let scene = args[1], platePath = args[2], outDir = args[3]
let frames = Int(args[4])!, fps = Double(args[5])!
let v1 = Double(args[6])!, v2 = Double(args[7])!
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
let keywords: Set<String> = ["trait", "class", "fun", "let", "return", "shared", "value"]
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

// Layout constants, desktop and mobile.
let titleX: CGFloat = mobile ? 90 : 105
let label = "SERVICES"

func header(_ ctx: CGContext) {
    // progress bar as it stood when the scene began
    if !mobile {
        ctx.setFillColor(rgb(0x27CEDE)); ctx.fill(rect(100, 168, 703, 4))
        text(ctx, label, font(mono, 28), labelInk, 1806, 112, align: 2, kern: 1.3)
    } else {
        text(ctx, label, font(mono, 31), labelInk, 930, 210, align: 2, kern: 1.5)
    }
}
func caption(_ ctx: CGContext, _ lines: [String], _ a: CGFloat) {
    if mobile {
        let f = font(med, 42)
        for (i, l) in lines.enumerated() { text(ctx, l, f, capInk, CGFloat(W) / 2, 1640 + CGFloat(i) * 60, align: 1, alpha: a) }
    } else {
        let f = font(med, 38)
        let base: CGFloat = lines.count == 1 ? 955 : 926
        for (i, l) in lines.enumerated() { text(ctx, l, f, capInk, 960, base + CGFloat(i) * 57, align: 1, alpha: a) }
    }
}
func title(_ ctx: CGContext, _ t: Double, _ l1: String, _ l2: String) {
    let (a, r) = appear(t, 0.05, 0.5)
    if mobile {
        text(ctx, l1, font(bold, 100), white, CGFloat(W) / 2, 444 + r, align: 1, alpha: a)
        text(ctx, l2, font(bold, 100), teal, CGFloat(W) / 2, 556 + r, align: 1, alpha: a)
    } else {
        text(ctx, l1, font(bold, 106), white, titleX, 452 + r, alpha: a)
        text(ctx, l2, font(bold, 106), teal, titleX, 567 + r, alpha: a)
    }
}

// Scene A: Spring Boot next to Dovy.
let rows: [(String, String, Double)] = mobile ? [
    ("Dependency injection", "@Component · wire<T>()", 1.6),
    ("Spring Data", "@Repository", 3.05),
    ("Hibernate relations", "@HasMany · @BelongsTo", 4.0),
    ("Transactions", "@Transactional", 4.75),
    ("application.yml", "typed config, checked", 5.3),
    ("MapStruct", "@Mapper", 5.9),
] : [
    ("Dependency injection", "@Component · wire<T>()", 3.9),
    ("Spring Data", "@Repository", 5.4),
    ("Hibernate relations", "@HasMany · @BelongsTo", 6.4),
    ("Transactions", "@Transactional", 8.1),
    ("application.yml", "typed config, checked", 9.1),
    ("MapStruct", "@Mapper", 10.8),
]
func sceneA(_ ctx: CGContext, _ t: Double) {
    title(ctx, t, "Coming from", "Spring Boot?")
    let x0: CGFloat = mobile ? 30 : 860, y0: CGFloat = mobile ? 680 : 229
    let cw: CGFloat = mobile ? 1020 : 960, ch: CGFloat = mobile ? 820 : 590
    let (ca, cr) = appear(t, 0.25, 0.5)
    ctx.setAlpha(ca)
    roundRect(ctx, rect(x0, y0 + cr, cw, ch), 18, fill: rgb(cardFill), stroke: rgb(cardLine))
    let pad: CGFloat = 36, col2: CGFloat = mobile ? x0 + 430 : x0 + 410
    let hf = font(mono, mobile ? 28 : 24)
    text(ctx, "Spring Boot", hf, muted, x0 + pad, y0 + cr + 56, kern: 1)
    text(ctx, "Dovy", hf, teal, col2, y0 + cr + 56, kern: 1)
    ctx.setFillColor(rgb(cardLine)); ctx.fill(rect(x0, y0 + cr + 80, cw, 2))
    ctx.setAlpha(1)
    let step: CGFloat = mobile ? 96 : 64
    let lf = font(med, mobile ? 35 : 31), rf = font(mono, mobile ? 29 : 28)
    for (i, (l, r, at)) in rows.enumerated() {
        let (a, rise) = appear(t, v1 + at - 0.15, 0.35)
        if a <= 0 { continue }
        let y = y0 + (mobile ? 160 : 134) + CGFloat(i) * step + rise
        ctx.setAlpha(a)
        text(ctx, l, lf, muted, x0 + pad, y)
        draw(ctx, line(r.hasPrefix("@") ? colour(r) : [Run(text: r, color: plain)], rf), col2, y)
        check(ctx, x0 + cw - 44, y - 10, mobile ? 30 : 26, rgb(teal))
        if i < rows.count - 1 { ctx.setFillColor(rgb(cardLine, 0.55)); ctx.fill(rect(x0 + pad, y + (mobile ? 34 : 22), cw - 2 * pad, 1)) }
        ctx.setAlpha(1)
    }
    // footer: generated at compile time
    let (fa, fr) = appear(t, v2 - 0.1, 0.45)
    if fa > 0 {
        ctx.setAlpha(fa)
        let fy = y0 + ch - (mobile ? 46 : 52) + fr
        ctx.setFillColor(rgb(teal, 0.10)); ctx.fill(rect(x0 + 2, y0 + ch - (mobile ? 96 : 92), cw - 4, mobile ? 94 : 90))
        text(ctx, "Generated when you compile · no container · no reflection", font(mono, mobile ? 27 : 25), teal, x0 + cw / 2, fy, align: 1)
        ctx.setAlpha(1)
    }
    let c1 = mobile ? ["Spring Boot's building blocks,", "generated when you compile."]
        : t < v2 - 0.2 ? ["Dependency injection, repositories, relations,", "transactions, configuration and mappers."]
                       : ["All generated when you compile:", "no container, no reflection at run time."]
    caption(ctx, c1, CGFloat(ease((t - 0.3) / 0.5)))
}

// Scene B: the code, then what each part gives.
let code = [
    "@Repository",
    "trait OrderRepo : Crud<Order, Int> {",
    "    fun findByCustomerId(id: Int): Result<List<Order>>",
    "}",
    "@Component",
    "class Checkout(orders: OrderRepo, mapper: OrderMapper) {",
    "    @Transactional",
    "    fun place(cart: Cart): Result<OrderDto> {",
    "        let order = orders.insert(Order.from(cart))?",
    "        return Ok(mapper.toDto(order))",
    "    }",
    "}",
]
let tiles: [(String, String, Int, Double, Bool)] = [   // title, sub, colour, at, second voice line
    ("@Component", "wired when you compile", 0x34E4E5, 3.5, false),
    ("@Repository", "SQL from method names", 0x82AAFF, 6.3, false),
    ("@Transactional", "commit or roll back", 0xB4A2FF, 8.3, false),
    ("Relations", "no lazy loads, no N+1", 0x7FE0A8, 0.2, true),
    ("@Mapper", "unmapped field = error", 0xF5A65B, 6.0, true),
    ("Config", "typed, checked at build", 0x4FC3F7, 7.3, true),
]
func sceneB(_ ctx: CGContext, _ t: Double) {
    title(ctx, t, "Wired by", "the compiler.")
    let x0: CGFloat = mobile ? 50 : 860, y0: CGFloat = mobile ? 540 : 229
    let cw: CGFloat = mobile ? 980 : 960
    let codeH: CGFloat = mobile ? 560 : 405
    let (ca, cr) = appear(t, 0.25, 0.5)
    ctx.setAlpha(ca)
    roundRect(ctx, rect(x0, y0 + cr, cw, codeH), 18, fill: rgb(cardFill), stroke: rgb(cardLine))
    for (i, c) in [0xFF5F57, 0xFEBC2E, 0x28C840].enumerated() {
        ctx.setFillColor(rgb(c)); ctx.fillEllipse(in: rect(x0 + 26 + CGFloat(i) * 26, y0 + cr + 22, 14, 14))
    }
    text(ctx, "checkout.dovy", font(mono, 22), 0x6B7F99, x0 + 120, y0 + cr + 36)
    ctx.setAlpha(1)
    let cf = font(mono, mobile ? 26.5 : 23)
    let pitch: CGFloat = mobile ? 38 : 28.5
    let cx = x0 + (mobile ? 22 : 30), cy = y0 + (mobile ? 100 : 82)
    // highlights in step with the voice
    let marks: [(Int, Double, Double)] = [(5, v1 + 1.9, v1 + 4.6), (2, v1 + 4.6, v1 + 9.4), (6, v1 + 8.0, v1 + 9.4)]
    for (ln, a, b) in marks {
        let h = CGFloat(min(ease((t - a) / 0.3), ease((b - t) / 0.3)))
        if h > 0 { ctx.setFillColor(rgb(teal, 0.13 * h)); ctx.fill(rect(x0 + 4, cy + CGFloat(ln) * pitch - pitch * 0.74, cw - 8, pitch)) }
    }
    let total = code.reduce(0) { $0 + $1.count }
    let typed = Int(Double(total) * clamp((t - 0.5) / 3.6))
    var left = typed
    for (i, l) in code.enumerated() where left > 0 {
        let n = min(left, l.count); left -= n
        draw(ctx, line(prefix(colour(l), n), cf), cx, cy + CGFloat(i) * pitch)
    }
    // tiles: two rows of three
    let tw: CGFloat = mobile ? 310 : 306, th: CGFloat = mobile ? 150 : 86, gap: CGFloat = mobile ? 25 : 21
    let ty0 = y0 + codeH + (mobile ? 30 : 16)
    for (i, (tt, sub, c, at, second)) in tiles.enumerated() {
        let (a, r) = appear(t, (second ? v2 : v1) + at - 0.1, 0.35)
        if a <= 0 { continue }
        let col = CGFloat(i % 3), row = CGFloat(i / 3)
        let x = x0 + col * (tw + gap), y = ty0 + row * (th + (mobile ? 25 : 10)) + r
        ctx.setAlpha(a)
        roundRect(ctx, rect(x, y, tw, th), 14, fill: rgb(cardFill), stroke: rgb(c), lw: 2.5)
        draw(ctx, line(tt.hasPrefix("@") ? [Run(text: tt, color: white)] : [Run(text: tt, color: white)], font(semi, mobile ? 36 : 29)), x + 18, y + (mobile ? 62 : 38))
        text(ctx, sub, font(mono, mobile ? 23 : 18.5), c, x + 18, y + (mobile ? 112 : 68))
        ctx.setAlpha(1)
    }
    let c1 = t < v2 - 0.2 ? ["A constructor lists what a service needs;", "a method's name becomes checked SQL."]
                          : ["Relations load only what you ask for,", "and mappings are checked when you compile."]
    caption(ctx, c1, CGFloat(ease((t - 0.3) / 0.5)))
}

let cs = CGColorSpace(name: CGColorSpace.sRGB)!
for i in 0..<frames {
    let t = Double(i) / fps
    let ctx = CGContext(data: nil, width: W, height: H, bitsPerComponent: 8, bytesPerRow: 0, space: cs,
                        bitmapInfo: CGImageAlphaInfo.premultipliedLast.rawValue)!
    ctx.draw(plate, in: CGRect(x: 0, y: 0, width: W, height: H))
    header(ctx)
    if scene.hasSuffix("a") { sceneA(ctx, t) } else { sceneB(ctx, t) }
    let img = ctx.makeImage()!
    let url = URL(fileURLWithPath: String(format: "%@/%05d.png", outDir, i))
    let dest = CGImageDestinationCreateWithURL(url as CFURL, "public.png" as CFString, 1, nil)!
    CGImageDestinationAddImage(dest, img, nil); CGImageDestinationFinalize(dest)
}
