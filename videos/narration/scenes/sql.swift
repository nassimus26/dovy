// Renders the second half of the "SQL checks at compile time" scene (desktop "a", mobile "m"), frame by frame, over
// a clean background plate: a query is typed with a misspelt column, the editor underlines the word in the query and
// lists the problem, before anything is compiled. The first half of the scene is the original footage. The code and
// the message are what `dovy check` and the language server (`dovy lsp`) give for this project, on the word `custmer`
// (the language server from Dovy 0.5.2 on).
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

let titleX: CGFloat = mobile ? 90 : 101
let label = "REPOSITORY QUERIES"
let green = 0x7FE0A8, str = 0x9BE28A, num = 0xF5A65B, comment = 0x6F8AA8, red = 0xFF6B6B
let WF = CGFloat(W)
func K(_ s: String) -> Run { Run(text: s, color: kw) }
func P(_ s: String) -> Run { Run(text: s, color: plain) }
func T(_ s: String) -> Run { Run(text: s, color: ty) }
func A(_ s: String) -> Run { Run(text: s, color: ann) }
func S(_ s: String) -> Run { Run(text: s, color: str) }

// Seconds after the voice starts.
let tType = -0.25                      // the query starts being typed
let tTyped = mobile ? 1.3 : 1.4       // ... and is whole
let tMark = mobile ? 1.8 : 1.9        // "underlines"
let tList = mobile ? 2.2 : 2.4        // the problem is listed
let tBefore = mobile ? 2.7 : 3.3      // "before you even compile"
let tFix = mobile ? 3.6 : 6.8         // "suggests the fix"

func header(_ ctx: CGContext) {
    if !mobile {
        ctx.setFillColor(rgb(0x27CEDE)); ctx.fill(rect(100, 168, 700, 4))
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
func captions(_ ctx: CGContext, _ t: Double, _ list: [(Double, [String])]) {
    let s = t - v
    var k = 0
    for (i, c) in list.enumerated() where s >= c.0 { k = i }
    let fadeIn = k == 0 ? ease((t - 0.15) / 0.4) : ease((s - list[k].0) / 0.25)
    caption(ctx, list[k].1, CGFloat(fadeIn))
}
func title(_ ctx: CGContext) {
    // As in the first half of the scene, already on screen: it does not move.
    if mobile {
        text(ctx, "SQL checks", font(bold, 96), white, WF / 2, 444, align: 1)
        text(ctx, "at compile time.", font(bold, 96), teal, WF / 2, 556, align: 1)
    } else {
        text(ctx, "SQL checks", font(bold, 80), white, titleX, 436)
        text(ctx, "at compile time.", font(bold, 80), teal, titleX, 555)
    }
}
let reasons = ["Table names", "Column names", mobile ? "In the editor, before the build" : "In your editor, before the build"]
func ticks(_ ctx: CGContext, _ t: Double, _ x: CGFloat, _ y0: CGFloat, _ step: CGFloat, _ size: CGFloat) {
    let at = [v - 0.3, v - 0.1, v + tBefore]
    for (i, name) in reasons.enumerated() {
        let (a, r) = appear(t, at[i], 0.35)
        if a <= 0 { continue }
        ctx.setAlpha(a)
        let y = y0 + CGFloat(i) * step + r
        check(ctx, x + 16, y - size * 0.32, size * 0.9, rgb(green))
        text(ctx, name, font(mono, size), green, x + 50, y)
        ctx.setAlpha(1)
    }
}
let before: [[Run]] = [
    [A("@Table"), P("("), S("\"orders\""), P(")")],
    [K("value"), P(" "), T("Order"), P("("), A("@Id"), P(" id: "), T("Int"), P(", customer: "), T("String"), P(", total: "), T("Int"), P(")")],
    [],
    [A("@Repository")],
    [K("trait"), P(" "), T("OrderRepo"), P(" : "), T("Crud"), P("<"), T("Order"), P(", "), T("Int"), P("> {")],
]
let queryHead: [Run] = [P("    "), A("@Query"), P("(")]
let sqlText = "\"select * from orders where custmer = ?\""
let after: [[Run]] = [
    [P("    "), K("fun"), P(" "), Run(text: "byCustomer", color: fn), P("(name: "), T("String"), P("): "), T("Result"), P("<"), T("List"), P("<"), T("Order"), P(">>")],
    [P("}")],
]
func squiggle(_ ctx: CGContext, _ x0: CGFloat, _ x1: CGFloat, _ y: CGFloat, _ p: CGFloat) {
    ctx.setStrokeColor(rgb(red)); ctx.setLineWidth(mobile ? 3 : 2.6); ctx.setLineCap(.round); ctx.setLineJoin(.round)
    let end = x0 + (x1 - x0) * p
    var x = x0, up = true
    ctx.move(to: CGPoint(x: x, y: HF - y))
    while x < end {
        x = min(end, x + 6)
        ctx.addLine(to: CGPoint(x: x, y: HF - (y + (up ? -5 : 0)))); up.toggle()
    }
    ctx.strokePath()
}
func editor(_ ctx: CGContext, _ t: Double, _ x0: CGFloat, _ y0: CGFloat, _ cw: CGFloat, _ ch: CGFloat) {
    let (ca, cr) = appear(t, 0.0, 0.4)
    if ca <= 0 { return }
    let y = y0 + cr, s = t - v
    ctx.setAlpha(ca)
    roundRect(ctx, rect(x0, y, cw, ch), 18, fill: rgb(cardFill), stroke: rgb(cardLine))
    for (i, c) in [0xFF5F57, 0xFEBC2E, 0x28C840].enumerated() {
        ctx.setFillColor(rgb(c)); ctx.fillEllipse(in: rect(x0 + 28 + CGFloat(i) * 22, y + 26, 13, 13))
    }
    ctx.setAlpha(1)
    text(ctx, "orders.dovy", font(mono, 19), muted, x0 + 110, y + 39, alpha: ca)
    // Once the problem is found the file's name is red, as an editor marks a file with an error.
    let marked = CGFloat(ease((s - tMark) / 0.3))
    if marked > 0 { ctx.setFillColor(rgb(red, ca * marked)); ctx.fillEllipse(in: rect(x0 + 250, y + 28, 10, 10)) }
    let size: CGFloat = mobile ? 25 : 22, lh: CGFloat = mobile ? 37 : 33
    let f = font(mono, size), cx = x0 + 34, cy = y + 96
    for (i, runs) in before.enumerated() where !runs.isEmpty { draw(ctx, line(runs, f, alpha: ca), cx, cy + CGFloat(i) * lh) }
    // The query, typed.
    let qy = cy + 5 * lh
    let typed = Int(Double(sqlText.count) * clamp((s - tType) / (tTyped - tType)))
    let head = line(queryHead, f, alpha: ca)
    draw(ctx, head, cx, qy)
    let hx = cx + width(head)
    let shown = String(sqlText.prefix(typed))
    let sl = line([S(shown)], f, alpha: ca)
    draw(ctx, sl, hx, qy)
    if typed >= sqlText.count { text(ctx, ")", f, plain, hx + width(sl), qy, alpha: ca) }
    else if Int(t * 2.5) % 2 == 0 { ctx.setFillColor(rgb(white, ca)); ctx.fill(rect(hx + width(sl) + 2, qy - size * 0.85, 2.5, size * 1.05)) }
    for (i, runs) in after.enumerated() { draw(ctx, line(runs, f, alpha: ca), cx, qy + CGFloat(i + 1) * lh) }
    // The word the schema does not know, underlined in the query.
    let cw1 = width(line([S("m")], f))
    let k = CGFloat(sqlText.distance(from: sqlText.startIndex, to: sqlText.range(of: "custmer")!.lowerBound))
    let ux = hx + k * cw1
    let up = CGFloat(ease((s - tMark) / 0.35))
    if up > 0 { squiggle(ctx, ux, ux + 7 * cw1, qy + 9, up) }
    // The problem, listed under the code as the editor lists it.
    let pa = CGFloat(ease((s - tList) / 0.35))
    if pa > 0 {
        let py = qy + 3 * lh + (mobile ? 8 : 4)
        ctx.setStrokeColor(rgb(cardLine, ca * pa)); ctx.setLineWidth(1.5)
        ctx.move(to: CGPoint(x: x0 + 30, y: HF - (py - 26))); ctx.addLine(to: CGPoint(x: x0 + cw - 30, y: HF - (py - 26))); ctx.strokePath()
        let pf = font(mono, mobile ? 23 : 20), plh: CGFloat = mobile ? 36 : 31
        text(ctx, "PROBLEMS  1", font(mono, mobile ? 19 : 17), muted, cx, py + 4, alpha: ca * pa, kern: 1.2)
        ctx.setFillColor(rgb(red, ca * pa)); ctx.fillEllipse(in: rect(cx, py + plh - 12 + 8, 13, 13))
        draw(ctx, line([P("the table `orders` has no column `"), Run(text: "custmer", color: red), P("`;")], pf, alpha: ca * pa), cx + 26, py + plh + 8)
        let fix = CGFloat(ease((s - tFix) / 0.3))
        let c2 = fix > 0.5 ? green : plain
        draw(ctx, line([Run(text: "did you mean `", color: c2), Run(text: "customer", color: fix > 0.5 ? green : plain), Run(text: "`?", color: c2)], pf, alpha: ca * pa), cx + 26, py + 2 * plh + 8)
        text(ctx, "orders.dovy", font(mono, mobile ? 19 : 17), muted, x0 + cw - 34, py + 4, align: 2, alpha: ca * pa)
    }
}

func scene(_ ctx: CGContext, _ t: Double) {
    title(ctx)
    if mobile {
        editor(ctx, t, 40, 630, 1000, 560)
        ticks(ctx, t, 150, 1262, 46, 28)
        captions(ctx, t, [
            (-9, ["Misspell a column, and your", "editor underlines it,"]),
            (2.6, ["before you even compile."]),
        ])
    } else {
        ticks(ctx, t, titleX, 640, 47, 30)
        editor(ctx, t, 860, 262, 960, 530)
        captions(ctx, t, [
            (-9, ["Misspell a column, and your editor", "underlines it in the query,"]),
            (3.2, ["before you even compile."]),
            (5.5, ["It names the table, and suggests the fix."]),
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
