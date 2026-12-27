// Renders the "Safety" scenes of the presentation, frame by frame, over a clean background plate:
// "a" (desktop: fast usually means unsafe, C writes past its array, the figures, what U.S. agencies ask),
// "b" (desktop: in Dovy safety is the language, six bug classes), "m" (mobile, both in one).
// Args: scene(a, b or m) plate.png outDir frames fps voiceStart fontsDir
import AppKit
import CoreText

let args = CommandLine.arguments
let scene = args[1], platePath = args[2], outDir = args[3]
let frames = Int(args[4])!, fps = Double(args[5])!
let v = Double(args[6])!
let mobile = scene == "m"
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
let keywords: Set<String> = ["fun", "let", "var", "int", "void", "async"]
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



let green = 0x7FE0A8, amber = 0xF5A65B, red = 0xFF7A7A
let label = "SAFETY"
let WF = CGFloat(W)

func header(_ ctx: CGContext) {
    if !mobile {
        // The progress line: these scenes sit about 37 s and 64 s into a video of about 9 min 45 s.
        ctx.setFillColor(rgb(0x27CEDE)); ctx.fill(rect(100, 168, scene == "a" ? 110 : 188, 4))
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
// The caption that is current at time t (seconds after the voice starts), cross-faded at each change.
func captions(_ ctx: CGContext, _ t: Double, _ list: [(Double, [String])]) {
    let s = t - v
    var k = 0
    for (i, c) in list.enumerated() where s >= c.0 { k = i }
    let since = s - list[k].0
    let fadeIn = k == 0 ? ease((t - 0.3) / 0.5) : ease(since / 0.25)
    caption(ctx, list[k].1, CGFloat(fadeIn))
}
func title(_ ctx: CGContext, _ l1: String, _ l2: String, _ c2: Int, _ a: CGFloat, _ r: CGFloat) {
    if a <= 0 { return }
    if mobile {
        text(ctx, l1, font(bold, 92), white, WF / 2, 444 + r, align: 1, alpha: a)
        text(ctx, l2, font(bold, 100), c2, WF / 2, 556 + r, align: 1, alpha: a)
    } else {
        text(ctx, l1, font(bold, 80), white, 105, 452 + r, alpha: a)
        text(ctx, l2, font(bold, 80), c2, 105, 562 + r, alpha: a)
    }
}

let cCode = ["int main(void) {", "    int seats[4] = {1, 2, 3, 4};", "    int seat = 7;", "    seats[seat] = 0;", "}"]
let dCode = ["fun main() {", "    var seats = [1, 2, 3, 4]", "    let seat = 7", "    seats[seat] = 0", "}"]

// A code card whose lines type in from `from` (absolute time); line `mark` lights up at `markAt` in colour `mc`.
func codeCard(_ ctx: CGContext, _ t: Double, _ name: String, _ code: [String], _ x0: CGFloat, _ y0: CGFloat, _ cw: CGFloat,
              fs: CGFloat, lh: CGFloat, at: Double, from: Double, mark: Int, markAt: Double, mc: Int, alpha: CGFloat = 1) {
    let (ca, cr) = appear(t, at, 0.5)
    if ca <= 0 || alpha <= 0 { return }
    ctx.setAlpha(ca * alpha)
    let y = y0 + cr, ch = 58 + 22 + lh * CGFloat(code.count) + 16
    roundRect(ctx, rect(x0, y, cw, ch), 18, fill: rgb(cardFill), stroke: rgb(cardLine))
    for (i, c) in [0xFF5F57, 0xFEBC2E, 0x28C840].enumerated() {
        ctx.setFillColor(rgb(c)); ctx.fillEllipse(in: rect(x0 + 26 + CGFloat(i) * 26, y + 22, 14, 14))
    }
    text(ctx, name, font(mono, fs * 0.85), muted, x0 + cw / 2, y + 36, align: 1)
    ctx.setFillColor(rgb(cardLine)); ctx.fill(rect(x0, y + 58, cw, 2))
    var typed = Int(max(0, t - from) * 60)
    for (i, l) in code.enumerated() {
        let by = y + 58 + 22 + lh * CGFloat(i + 1) - lh * 0.25
        if i == mark {
            let (ha, _) = appear(t, markAt, 0.3)
            if ha > 0 {
                ctx.setFillColor(rgb(mc, 0.15 * ha)); ctx.fill(rect(x0 + 14, by - lh * 0.78, cw - 28, lh))
                ctx.setFillColor(rgb(mc, ha)); ctx.fill(rect(x0 + 14, by - lh * 0.78, 4, lh))
            }
        }
        if typed > 0 { draw(ctx, line(prefix(colour(l), typed), font(mono, fs)), x0 + 34, by) }
        typed -= l.count
    }
    ctx.setAlpha(1)
}
func cardHeight(_ n: Int, _ lh: CGFloat) -> CGFloat { 58 + 22 + lh * CGFloat(n) + 16 }

// Eight memory cells: four of the array, four of something else. In C the write lands in the last one.
func cells(_ ctx: CGContext, _ t: Double, _ x0: CGFloat, _ y0: CGFloat, _ cw: CGFloat, at: Double, hitAt: Double, alpha: CGFloat = 1) {
    let (a, r) = appear(t, at, 0.4)
    if a <= 0 || alpha <= 0 { return }
    ctx.setAlpha(a * alpha)
    let gap: CGFloat = mobile ? 10 : 12, w = (cw - gap * 7) / 8, h: CGFloat = mobile ? 62 : 58, y = y0 + r + 34
    let lf = font(mono, mobile ? 21 : 19)
    text(ctx, "seats", lf, teal, x0, y - 12)
    text(ctx, "something else in memory", lf, muted, x0 + 4 * (w + gap), y - 12)
    let (ha, _) = appear(t, hitAt, 0.25)
    for i in 0..<8 {
        let x = x0 + CGFloat(i) * (w + gap)
        let hit = i == 7 && ha > 0
        roundRect(ctx, rect(x, y, w, h), 9, fill: rgb(hit ? red : i < 4 ? teal : cardLine, hit ? 0.30 * ha + 0.1 : i < 4 ? 0.16 : 0.35),
                  stroke: rgb(hit ? red : i < 4 ? teal : cardLine), lw: hit ? 3 : 2)
        let s = i < 4 ? String(i + 1) : hit ? "0" : "··"
        text(ctx, s, font(mono, mobile ? 25 : 23), hit ? red : i < 4 ? white : muted, x + w / 2, y + h / 2 + 8, align: 1)
    }
    if ha > 0 {
        text(ctx, "seats[7] = 0   compiles, runs, corrupts memory", font(mono, mobile ? 21 : 19), red, x0 + cw, y + h + 30, align: 2, alpha: ha)
    }
    ctx.setAlpha(1)
}
// The run-time failure of the Dovy program, as `dovy run` prints it.
func failure(_ ctx: CGContext, _ t: Double, _ x0: CGFloat, _ y0: CGFloat, _ cw: CGFloat, at: Double) {
    let (a, r) = appear(t, at, 0.35)
    if a <= 0 { return }
    ctx.setAlpha(a)
    let fs: CGFloat = mobile ? 25 : 21, y = y0 + r, h: CGFloat = mobile ? 100 : 82
    roundRect(ctx, rect(x0, y, cw, h), 14, fill: rgb(0x050D18), stroke: rgb(amber), lw: 2.5)
    draw(ctx, line([Run(text: "failure: ", color: amber), Run(text: "index out of range", color: white)], font(mono, fs)), x0 + 24, y + h * 0.42)
    text(ctx, "  at main  seats.dovy:4", font(mono, fs), muted, x0 + 24, y + h * 0.42 + fs * 1.45)
    text(ctx, "stopped: nothing else is touched", font(mono, fs * 0.85), green, x0 + cw - 24, y + h * 0.42, align: 2)
    ctx.setAlpha(1)
}
func tile(_ ctx: CGContext, _ t: Double, _ x: CGFloat, _ y0: CGFloat, _ w: CGFloat, _ h: CGFloat, _ name: String, _ verdict: String,
          _ c: Int, at: Double, out: Double = 1e9, big: Bool = false) {
    let (a, r) = appear(t, at, 0.35)
    let o = CGFloat(1 - ease((t - out) / 0.3))
    if a <= 0 || o <= 0 { return }
    ctx.setAlpha(a * o)
    let y = y0 + r
    roundRect(ctx, rect(x, y, w, h), 14, fill: rgb(cardFill), stroke: rgb(c), lw: 2.5)
    if big {
        text(ctx, name, font(bold, mobile ? 58 : 56), c, x + 22, y + h * 0.5 + 20)
        let nw = width(line([Run(text: name, color: c)], font(bold, mobile ? 58 : 56)))
        let parts = verdict.components(separatedBy: "\n")
        for (i, p) in parts.enumerated() {
            text(ctx, p, font(med, mobile ? 27 : 24), i == 0 ? white : muted, x + 22 + nw + 20, y + h * 0.5 - 4 + CGFloat(i) * 32)
        }
    } else {
        check(ctx, x + 34, y + h / 2, mobile ? 30 : 26, rgb(c))
        text(ctx, name, font(semi, mobile ? 32 : 27), white, x + 62, y + h / 2 - (mobile ? 2 : 1))
        text(ctx, verdict, font(mono, mobile ? 21 : 17), c, x + 62, y + h / 2 + (mobile ? 30 : 25))
    }
    ctx.setAlpha(1)
}

func sceneA(_ ctx: CGContext, _ t: Double) {
    let (a, r) = appear(t, 0.05, 0.5)
    title(ctx, "Fast usually", "means unsafe.", red, a, r)
    let x0: CGFloat = 860, y0: CGFloat = 229, cw: CGFloat = 960, lh: CGFloat = 33
    codeCard(ctx, t, "seats.c", cCode, x0, y0, cw, fs: 23, lh: lh, at: 0.25, from: v + 1.6, mark: 3, markAt: v + 3.3, mc: red)
    cells(ctx, t, x0, y0 + cardHeight(5, lh) + 14, cw, at: v + 3.3, hitAt: v + 4.5)
    let zy: CGFloat = 660, tw: CGFloat = 470, th: CGFloat = 150
    tile(ctx, t, x0, zy, tw, th, "~70%", "Microsoft\nof its CVEs each year", red, at: v + 9.2, out: v + 13.8, big: true)
    tile(ctx, t, x0 + tw + 20, zy, tw, th, "~70%", "Chromium\nof high-severity bugs", red, at: v + 11.8, out: v + 13.8, big: true)
    // The tools C and C++ have: real, and optional.
    let (ta, tr) = appear(t, v + 14.2, 0.35)
    let to = CGFloat(1 - ease((t - (v + 19.3)) / 0.3))
    if ta > 0 && to > 0 {
        ctx.setAlpha(ta * to)
        roundRect(ctx, rect(x0, zy + tr, cw, th), 14, fill: rgb(cardFill), stroke: rgb(amber), lw: 2.5)
        text(ctx, "Sanitizers  ·  hardening flags  ·  smart pointers", font(semi, 30), white, x0 + 26, zy + tr + 58)
        let (oa, _) = appear(t, v + 16.9, 0.3)
        text(ctx, "optional: every team must choose to turn them on", font(mono, 22), amber, x0 + 26, zy + tr + 108, alpha: oa)
        ctx.setAlpha(1)
    }
    let docs: [(String, String, Double)] = [
        ("White House, 2024", "memory-safe languages for new software", 19.6),
        ("CISA and FBI, 2025", "new critical products in C or C++: “dangerous”", 20.7),
        ("NSA and CISA, 2025", "write new code in a memory-safe language", 21.4),
    ]
    for (i, d) in docs.enumerated() {
        let (da, dr) = appear(t, v + d.2, 0.35)
        if da <= 0 { continue }
        let y = zy - 6 + CGFloat(i) * 58 + dr
        ctx.setAlpha(da)
        roundRect(ctx, rect(x0, y, cw, 50), 12, fill: rgb(cardFill), stroke: rgb(cardLine))
        text(ctx, d.0, font(semi, 24), teal, x0 + 22, y + 33)
        text(ctx, d.1, font(med, 24), white, x0 + 300, y + 33)
        ctx.setAlpha(1)
    }
    captions(ctx, t, [
        (-9, ["In C, this line writes past the end of its array,", "and the program runs on with corrupted memory."]),
        (8.0, ["About 70% of the serious vulnerabilities", "that Microsoft and Chromium report are bugs like this."]),
        (13.9, ["C and C++ have tools against them,", "but every team must choose to turn them on."]),
        (19.3, ["The White House, CISA and the NSA ask that", "new software be written in memory-safe languages."]),
    ])
}

func sceneB(_ ctx: CGContext, _ t: Double) {
    let (a, r) = appear(t, 0.05, 0.5)
    if !mobile {
        text(ctx, "Safety is", font(bold, 80), white, 105, 400 + r, alpha: a)
        text(ctx, "the language,", font(bold, 80), white, 105, 500 + r, alpha: a)
        text(ctx, "not a tool.", font(bold, 80), teal, 105, 600 + r, alpha: a)
    }
    let x0: CGFloat = 860, y0: CGFloat = 229, cw: CGFloat = 960, lh: CGFloat = 33
    codeCard(ctx, t, "seats.dovy", dCode, x0, y0, cw, fs: 23, lh: lh, at: 0.25, from: 0.6, mark: 3, markAt: v + 3.2, mc: amber)
    failure(ctx, t, x0, y0 + cardHeight(5, lh) + 14, cw, at: v + 3.8)
    let gy = y0 + cardHeight(5, lh) + 14 + 82 + 16, tw: CGFloat = 470, th: CGFloat = 72
    let grid: [(String, String, Int, Double)] = [
        ("Out-of-bounds write", "stopped at the write", amber, 3.9),
        ("Use after free", "cannot be written", green, 6.6),
        ("Null", "does not compile", green, 8.8),
        ("Data race", "does not compile", green, 9.75),
        ("Uninitialized value", "does not compile", green, 10.7),
        ("Integer overflow", "checked in every build", amber, 15.0),
    ]
    for (i, g) in grid.enumerated() {
        tile(ctx, t, x0 + CGFloat(i % 2) * (tw + 20), gy + CGFloat(i / 2) * (th + 12), tw, th, g.0, g.1, g.2, at: v + g.3)
    }
    let ticks: [(String, Double)] = [("No garbage collector", 18.2), ("No borrow checker", 19.5), ("C and C++ stay, behind unsafe", 20.9)]
    for (i, k) in ticks.enumerated() {
        let (ka, kr) = appear(t, v + k.1, 0.35)
        if ka <= 0 { continue }
        let y = 690 + CGFloat(i) * 50 + kr
        ctx.setAlpha(ka)
        check(ctx, 122, y - 10, 30, rgb(teal))
        text(ctx, k.0, font(med, 32), white, 156, y)
        ctx.setAlpha(1)
    }
    captions(ctx, t, [
        (-9, ["In Dovy, safety is the language, not a tool."]),
        (3.0, ["The same mistake stops at the write,", "and nothing else is touched."]),
        (6.4, ["A use after free cannot be written."]),
        (8.6, ["A null value, a data race, or a value read before it is set:", "all of them are stopped by the compiler."]),
        (14.75, ["Integer overflow is checked in every build."]),
        (17.5, ["No garbage collector, no borrow checker.", "Your C and C++ libraries stay, behind unsafe."]),
    ])
}

func sceneM(_ ctx: CGContext, _ t: Double) {
    let sw = v + 4.3            // the moment the voice turns from C to Dovy
    let out = CGFloat(1 - ease((t - sw) / 0.3))
    let (a, r) = appear(t, 0.05, 0.5)
    title(ctx, "Fast usually", "means unsafe.", red, a * out, r)
    let (a2, r2) = appear(t, sw + 0.15, 0.4)
    title(ctx, "Safe", "by default.", teal, a2, r2)
    let x0: CGFloat = 50, y0: CGFloat = 650, cw: CGFloat = 980, lh: CGFloat = 34
    codeCard(ctx, t, "seats.c", cCode, x0, y0, cw, fs: 26, lh: lh, at: 0.25, from: 0.6, mark: 3, markAt: v + 2.6, mc: red, alpha: out)
    cells(ctx, t, x0, y0 + cardHeight(5, lh) + 16, cw, at: v + 2.3, hitAt: v + 3.0, alpha: out)
    codeCard(ctx, t, "seats.dovy", dCode, x0, y0, cw, fs: 26, lh: lh, at: sw + 0.15, from: 0, mark: 3, markAt: v + 5.1, mc: amber)
    failure(ctx, t, x0, y0 + cardHeight(5, lh) + 22, cw, at: v + 5.2)
    let gy = y0 + cardHeight(5, lh) + 22 + 100 + 22, th: CGFloat = 92
    let rows: [(String, String, Int, Double)] = [
        ("Null errors", "do not compile", green, 6.6),
        ("Data races", "do not compile", green, 7.5),
        ("Integer overflow", "checked in every build", amber, 9.4),
    ]
    for (i, g) in rows.enumerated() { tile(ctx, t, x0, gy + CGFloat(i) * (th + 14), cw, th, g.0, g.1, g.2, at: v + g.3) }
    captions(ctx, t, [
        (-9, ["In C, this write", "corrupts memory."]),
        (4.3, ["In Dovy it stops cleanly."]),
        (6.4, ["Null errors and data races do not compile.", "Overflow is always checked."]),
        (11.3, ["Safe by default,", "with no garbage collector."]),
    ])
}

let cs = CGColorSpace(name: CGColorSpace.sRGB)!
for i in 0..<frames {
    let t = Double(i) / fps
    let ctx = CGContext(data: nil, width: W, height: H, bitsPerComponent: 8, bytesPerRow: 0, space: cs,
                        bitmapInfo: CGImageAlphaInfo.premultipliedLast.rawValue)!
    ctx.draw(plate, in: CGRect(x: 0, y: 0, width: W, height: H))
    header(ctx)
    if scene == "a" { sceneA(ctx, t) } else if scene == "b" { sceneB(ctx, t) } else { sceneM(ctx, t) }
    let img = ctx.makeImage()!
    let url = URL(fileURLWithPath: String(format: "%@/%05d.png", outDir, i))
    let dest = CGImageDestinationCreateWithURL(url as CFURL, "public.png" as CFString, 1, nil)!
    CGImageDestinationAddImage(dest, img, nil); CGImageDestinationFinalize(dest)
}
