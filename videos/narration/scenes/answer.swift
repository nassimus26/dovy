// Renders the answer to the opening question (desktop "a", mobile "m"), frame by frame, over a clean background
// plate: "Dovy refuses to choose". The Dovy code of the opening on one card, the benchmark's first rows on another,
// under the headline "Readable code. Native speed." said as a statement. The desktop scene ends on who Dovy is for,
// as the "Meet Dovy" scene it replaces did. The numbers are the speed index of the benchmark scene that follows
// (Dovy 100, C 86, Rust 81, Python 4; dovy.cc/#benchmarks, December 2026).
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


let WF = CGFloat(W)
let green = 0x7FE0A8
func K(_ s: String) -> Run { Run(text: s, color: kw) }
func P(_ s: String) -> Run { Run(text: s, color: plain) }
func T(_ s: String) -> Run { Run(text: s, color: ty) }
func F(_ s: String) -> Run { Run(text: s, color: fn) }
let label = "THE LANGUAGE"

// Seconds after the voice starts.
// 27 December 2026, the slogan "Power, clarity or speed? Dovy refuses to choose.": the headline asks the question
// with the voice, then states the three as the voice gives them.
// The slogan, question and answer, is now the first slide of the video (`opening.swift`): this scene neither asks
// nor answers it again. The headline is the statement from the start, and the voice goes from "Meet Dovy." to what
// Dovy is.
let tAsk = -9.0, tAsk2 = -9.0, tState = -9.0
let tRead = mobile ? 2.8 : 2.6      // "easy to read": the code card lights
let tFast = mobile ? 5.05 : 6.3     // "the speed of C" / "first in our benchmark": the bars
let tWho: [Double] = [8.4, 9.65, 10.9, 12.4]   // desktop: mathematicians, data scientists, AI developers, many others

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
func card(_ ctx: CGContext, _ x: CGFloat, _ y: CGFloat, _ w: CGFloat, _ h: CGFloat, _ a: CGFloat, glow: CGFloat = 0) {
    ctx.setAlpha(a)
    roundRect(ctx, rect(x, y, w, h), 18, fill: rgb(cardFill), stroke: rgb(cardLine))
    if glow > 0 { roundRect(ctx, rect(x, y, w, h), 18, fill: nil, stroke: rgb(teal, glow), lw: 3) }
    ctx.setAlpha(1)
}
let code: [[Run]] = [
    [K("fun"), P(" "), F("names"), P("(users: "), T("List"), P("<"), T("User"), P(">) =")],
    [P("    users."), F("filter"), P(" { it."), Run(text: "active", color: teal), P(" }."), F("map"), P(" { it."), Run(text: "name", color: teal), P(" }")],
]
func codeCard(_ ctx: CGContext, _ t: Double, _ x: CGFloat, _ y0: CGFloat, _ w: CGFloat, _ h: CGFloat) {
    let (a, r) = appear(t, 0.0, 0.4)
    if a <= 0 { return }
    let y = y0 + r, s = t - v
    let glow = CGFloat(ease((s - tRead) / 0.3)) * CGFloat(1 - ease((s - tFast) / 0.4))
    card(ctx, x, y, w, h, a, glow: glow)
    ctx.setAlpha(a)
    for (i, c) in [0xFF5F57, 0xFEBC2E, 0x28C840].enumerated() {
        ctx.setFillColor(rgb(c)); ctx.fillEllipse(in: rect(x + 28 + CGFloat(i) * 22, y + 26, 13, 13))
    }
    ctx.setAlpha(1)
    text(ctx, "users.dovy", font(mono, mobile ? 22 : 19), muted, x + 110, y + 39, alpha: a)
    text(ctx, "Dovy", font(semi, mobile ? 26 : 22), teal, x + w - 34, y + 40, align: 2, alpha: a)
    let size: CGFloat = mobile ? 31 : 28, lh: CGFloat = mobile ? 50 : 44
    let f = font(mono, size)
    for (i, runs) in code.enumerated() { draw(ctx, line(runs, f, alpha: a), x + 40, y + (mobile ? 122 : 104) + CGFloat(i) * lh) }
}
let rows: [(String, Int, Int)] = [("Dovy", 100, teal), ("C", 86, 0x7CC4FF), ("Rust", 81, 0xB79CFF), ("Python", 4, 0xF5C451)]
func benchCard(_ ctx: CGContext, _ t: Double, _ x: CGFloat, _ y0: CGFloat, _ w: CGFloat, _ h: CGFloat) {
    let s = t - v
    let (a, r) = appear(t, v + tFast - 0.2, 0.4)
    if a <= 0 { return }
    let y = y0 + r
    card(ctx, x, y, w, h, a, glow: CGFloat(1 - ease((s - tFast - 1.6) / 0.5)) * a)
    let nameF = font(semi, mobile ? 30 : 25), numF = font(mono, mobile ? 28 : 24)
    let bx = x + (mobile ? 190 : 170), bw = w - (mobile ? 320 : 290), step: CGFloat = mobile ? 56 : 46   // 56: the mobile card must hold four lines of small print (the link sat on its edge)
    let top = y + (mobile ? 78 : 58)
    for (i, row) in rows.enumerated() {
        let yy = top + CGFloat(i) * step
        let grow = CGFloat(ease((s - tFast - 0.1 - Double(i) * 0.12) / 0.7))
        text(ctx, row.0, nameF, i == 0 ? white : (i == 3 ? 0xF5C451 : capInk), bx - 22, yy + 9, align: 2, alpha: a)
        roundRect(ctx, rect(bx, yy - 8, bw, mobile ? 16 : 13), 7, fill: rgb(0x1A2C44, a), stroke: nil)
        let wv = max(bw * CGFloat(row.1) / 100 * grow, 10 * grow)
        if wv > 0 { roundRect(ctx, rect(bx, yy - 8, wv, mobile ? 16 : 13), 7, fill: rgb(row.2, a), stroke: nil) }
        text(ctx, String(row.1), numF, i == 0 ? teal : (i == 3 ? 0xF5C451 : muted), bx + bw + 24, yy + 9, alpha: a)
    }
    let noteF = font(med, mobile ? 23 : 19)
    let ny = top + CGFloat(rows.count) * step + (mobile ? 20 : 8)
    if mobile {
        text(ctx, "Speed index  ·  higher is faster", noteF, muted, x + w / 2, ny, align: 1, alpha: a)
        text(ctx, "24 programs  ·  9 languages  ·  Linux x86-64", noteF, muted, x + w / 2, ny + 32, align: 1, alpha: a)
        text(ctx, "Rust excludes regex  ·  Dec 2026", noteF, muted, x + w / 2, ny + 64, align: 1, alpha: a)
        text(ctx, "dovy.cc/#benchmarks", noteF, teal, x + w / 2, ny + 96, align: 1, alpha: a)
    } else {
        text(ctx, "Speed index  ·  higher is faster  ·  24 programs, 9 languages", noteF, muted, x + 40, ny, alpha: a)
        text(ctx, "dovy.cc/#benchmarks", noteF, teal, x + w - 40, ny, align: 2, alpha: a)
    }
}
let who = ["Mathematicians", "Data scientists", "AI developers", "And many others"]
func chips(_ ctx: CGContext, _ t: Double) {
    let x0: CGFloat = 101, total: CGFloat = 1719, gap: CGFloat = 24
    let cw = (total - gap * 3) / 4, y0: CGFloat = 770, ch: CGFloat = 70
    for (i, name) in who.enumerated() {
        let (a, r) = appear(t, v + tWho[i] - 0.15, 0.35)
        if a <= 0 { continue }
        let x = x0 + CGFloat(i) * (cw + gap), y = y0 + r
        ctx.setAlpha(a)
        roundRect(ctx, rect(x, y, cw, ch), 12, fill: rgb(cardFill), stroke: rgb(0x2C7C93))
        check(ctx, x + 38, y + ch / 2, 22, rgb(teal))
        ctx.setAlpha(1)
        text(ctx, name, font(semi, 30), white, x + 70, y + 46, alpha: a)
    }
}
func scene(_ ctx: CGContext, _ t: Double) {
    let s = t - v
    let (ta, tr) = appear(t, 0.05, 0.4)
    let ask1 = appear(t, v + tAsk - 0.1, 0.35)
    let ask2 = appear(t, v + tAsk2 - 0.1, 0.35)
    let st = CGFloat(ease((s - tState) / 0.35))
    if mobile {
        text(ctx, "Power, clarity", font(bold, 96), white, WF / 2, 400 + ask1.1, align: 1, alpha: ask1.0 * (1 - st))
        text(ctx, "or speed?", font(bold, 96), teal, WF / 2, 512 + ask2.1, align: 1, alpha: ask2.0 * (1 - st))
        text(ctx, "Power. Clarity.", font(bold, 96), white, WF / 2, 400, align: 1, alpha: st)
        text(ctx, "Speed.", font(bold, 96), teal, WF / 2, 512, align: 1, alpha: st)
        codeCard(ctx, t, 40, 620, 1000, 290)
        benchCard(ctx, t, 40, 930, 1000, 440)
        text(ctx, "Meet Dovy.", font(bold, 56), teal, WF / 2, 300 + tr, align: 1, alpha: ta)
        captions(ctx, t, [
            (-9, ["Meet Dovy."]),
            (1.4, ["Simple to write, easy to read,", "and fully powerful."]),
            (tFast, ["First in our benchmark,"]),
            (6.65, ["ahead of C, Rust, and Python."]),
        ])
    } else {
        text(ctx, "Meet Dovy.", font(bold, 46), teal, 102, 276 + tr, alpha: ta)
        text(ctx, "Power, clarity", font(bold, 84), white, 101, 380 + ask1.1, alpha: ask1.0 * (1 - st))
        text(ctx, "or speed?", font(bold, 84), teal, 101, 486 + ask2.1, alpha: ask2.0 * (1 - st))
        text(ctx, "Power. Clarity.", font(bold, 84), white, 101, 380, alpha: st)
        text(ctx, "Speed.", font(bold, 84), teal, 101, 486, alpha: st)
        let both = appear(t, v + 1.5, 0.4)
        text(ctx, "All three.", font(semi, 40), muted, 104, 570 + both.1, alpha: both.0)
        codeCard(ctx, t, 900, 212, 920, 232)
        benchCard(ctx, t, 900, 468, 920, 272)
        chips(ctx, t)
        captions(ctx, t, [
            (-9, ["Meet Dovy."]),
            (1.5, ["Simple to write and easy to read, with the full", "power of a systems language, and the speed of C."]),
            (8.1, ["Built for mathematicians, data scientists,", "AI developers, and many others."]),
        ])
    }
    _ = s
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
