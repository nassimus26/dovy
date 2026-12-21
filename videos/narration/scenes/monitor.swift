// Renders the "Monitoring" scene of the presentation (desktop "a", mobile "ma"), frame by frame,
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

let titleX: CGFloat = mobile ? 90 : 105
let label = "MONITORING"
let green = 0x7FE0A8, amber = 0xF5A65B, violet = 0xB4A2FF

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
        text(ctx, "See inside.", font(bold, 100), white, CGFloat(W) / 2, 444 + r, align: 1, alpha: a)
        text(ctx, "Live.", font(bold, 100), teal, CGFloat(W) / 2, 556 + r, align: 1, alpha: a)
    } else {
        text(ctx, "See inside.", font(bold, 106), white, titleX, 452 + r, alpha: a)
        text(ctx, "Live.", font(bold, 106), teal, titleX, 567 + r, alpha: a)
    }
}

// A smooth, deterministic wobble for live-looking numbers and curves.
func wob(_ x: Double, _ seed: Double) -> Double {
    sin(x * 1.7 + seed) * 0.5 + sin(x * 3.1 + seed * 2.3) * 0.3 + sin(x * 7.3 + seed * 0.7) * 0.2
}
func fmtInt(_ v: Int) -> String {
    let f = NumberFormatter(); f.numberStyle = .decimal; f.groupingSeparator = ","; return f.string(from: NSNumber(value: v))!
}

// The live console of `dovy monitor`, in a terminal card.
func monitorCard(_ ctx: CGContext, _ t: Double, _ x0: CGFloat, _ y0: CGFloat, _ cw: CGFloat, _ ch: CGFloat, flameAt: Double, webAt: Double) {
    let (ca, cr) = appear(t, 0.25, 0.5)
    if ca <= 0 { return }
    ctx.setAlpha(ca)
    let y = y0 + cr
    let k: CGFloat = mobile ? 1.12 : 1.0
    roundRect(ctx, rect(x0, y, cw, ch), 18, fill: rgb(cardFill), stroke: rgb(cardLine))
    for (i, c) in [0xFF5F57, 0xFEBC2E, 0x28C840].enumerated() {
        ctx.setFillColor(rgb(c)); ctx.fillEllipse(in: rect(x0 + 26 + CGFloat(i) * 26, y + 22, 14, 14))
    }
    let cmd = "dovy monitor orders-service"
    let n = Int(Double(cmd.count) * clamp((t - 0.5) / 0.9))
    draw(ctx, line([Run(text: "$ ", color: muted), Run(text: String(cmd.prefix(n)), color: plain)], font(mono, 22 * k)), x0 + 120, y + 37)
    let (wa, _) = appear(t, webAt, 0.35)
    if wa > 0 {
        ctx.setAlpha(ca * wa)
        let bw: CGFloat = 230, bx = x0 + cw - bw - 22
        roundRect(ctx, rect(bx, y + 13, bw, 34), 17, fill: rgb(teal, 0.12), stroke: rgb(teal, 0.8), lw: 1.5)
        text(ctx, "terminal · --web", font(mono, 19), teal, bx + bw / 2, y + 36, align: 1)
        ctx.setAlpha(ca)
    }
    ctx.setFillColor(rgb(cardLine)); ctx.fill(rect(x0, y + 58, cw, 2))
    let tabs = ["Overview", "Memory", "Tasks", "Profiler"]
    let active = t < flameAt - 0.2 ? 0 : 3
    var tx = x0 + 30
    for (i, tb) in tabs.enumerated() {
        let l = line([Run(text: tb, color: i == active ? white : muted)], font(semi, 22 * k))
        draw(ctx, l, tx, y + 98)
        if i == active { ctx.setFillColor(rgb(teal)); ctx.fill(rect(tx, y + 109, width(l), 3)) }
        tx += width(l) + 36
    }
    let tt = max(0, t - 0.8)
    let stats: [(String, String, Int)] = [
        ("CPU", String(format: "%.0f%%", 14 + 4 * wob(tt, 1)), teal),
        ("Memory", String(format: "%.1f MB", 38.2 + 1.6 * wob(tt * 0.6, 2)), green),
        ("Fibers", fmtInt(10_480 + Int(260 * wob(tt, 3))), violet),
        ("Requests/s", fmtInt(8_930 + Int(410 * wob(tt * 1.3, 4))), amber),
    ]
    let sw = (cw - 60) / 4
    for (i, (key, v, c)) in stats.enumerated() {
        let sx = x0 + 30 + CGFloat(i) * sw
        text(ctx, key, font(mono, 18 * k), muted, sx, y + 152 * k)
        text(ctx, v, font(semi, 34 * k), c, sx, y + 196 * k)
    }
    let gx = x0 + 30, gw = cw - 60
    let gy = y + 226 * k, gh = ch - 226 * k - 26
    // live charts, fading out when the profiler opens
    let fa = CGFloat(1 - ease((t - flameAt + 0.2) / 0.35))
    if fa > 0 {
        ctx.setAlpha(ca * fa)
        roundRect(ctx, rect(gx, gy, gw, gh), 10, fill: rgb(0x0E1D30), stroke: nil)
        for q in 1..<4 { ctx.setFillColor(rgb(cardLine, 0.5)); ctx.fill(rect(gx, gy + gh * CGFloat(q) / 4, gw, 1)) }
        for (seed, c, base, amp) in [(2.0, green, 0.50, 0.15), (4.0, amber, 0.27, 0.10)] {
            let p = CGMutablePath()
            for j in 0...90 {
                let u = Double(j) / 90
                let v = base + amp * wob(tt * 0.9 + u * 6, seed)
                let q = CGPoint(x: gx + CGFloat(u) * gw, y: HF - (gy + gh * CGFloat(1 - v)))
                if j == 0 { p.move(to: q) } else { p.addLine(to: q) }
            }
            ctx.addPath(p); ctx.setStrokeColor(rgb(c)); ctx.setLineWidth(3); ctx.strokePath()
        }
        text(ctx, "memory", font(mono, 17 * k), green, gx + 14, gy + 27)
        text(ctx, "requests/s", font(mono, 17 * k), amber, gx + 110 * k, gy + 27)
        text(ctx, "last 60 s", font(mono, 17 * k), muted, gx + gw - 14, gy + 27, align: 2)
        ctx.setAlpha(ca)
    }
    // the profiler: a flame graph that fills in, its hottest frame marked
    let (fa2, _) = appear(t, flameAt, 0.4)
    if fa2 > 0 {
        ctx.setAlpha(ca * fa2)
        let rowH: CGFloat = 36 * k, gap: CGFloat = 4
        let frames: [(Int, CGFloat, CGFloat, String, Int)] = [
            (0, 0, 1, "main", 0x3B5878),
            (1, 0, 0.78, "http.serve", 0x2F6E8E), (1, 0.8, 0.2, "scheduler", 0x3B5878),
            (2, 0, 0.62, "orders.place", 0x2A8BA6), (2, 0.64, 0.14, "json.write", 0x2F6E8E),
            (3, 0, 0.47, "db.query", 0xE0904E), (3, 0.49, 0.13, "Order.from", 0x2A8BA6),
            (4, 0, 0.31, "sql.encode", 0xC9774A),
        ]
        let fill = clamp((t - flameAt) / 1.2)
        let bottom = gy + gh - 6
        text(ctx, "CPU profile · flame graph", font(mono, 17 * k), muted, gx + 4, gy + 22)
        for (d, st, w, name, c) in frames {
            let ww = gw * w * CGFloat(ease(fill * 1.2 - Double(d) * 0.08))
            if ww < 4 { continue }
            let fx = gx + gw * st, fy = bottom - CGFloat(d + 1) * (rowH + gap)
            let hot = name == "db.query" && t > flameAt + 1.3
            roundRect(ctx, rect(fx, fy, ww - 3, rowH), 6, fill: rgb(c), stroke: hot ? rgb(0xFFD08A) : nil, lw: 2.5)
            if ww > CGFloat(name.count) * 12 * k + 22 { text(ctx, name, font(mono, 18 * k), 0xF5FBFF, fx + 10, fy + rowH * 0.68) }
        }
        let (ha, _) = appear(t, flameAt + 1.3, 0.3)
        if ha > 0 {
            ctx.setAlpha(ca * fa2 * ha)
            text(ctx, "db.query · 47% of CPU", font(semi, 22 * k), 0xFFD08A, gx + gw - 6, bottom - 4 * (rowH + gap) - 12, align: 2)
        }
    }
    ctx.setAlpha(1)
}

let tiles: [(String, String, Int, Double)] = [
    ("/metrics", "Prometheus format", 0x4FC3F7, 0.3),
    ("@Timed", "counters · histograms", 0xE5C07B, 2.3),
    ("Tests", "time · allocations · memory", 0x7FE0A8, 4.3),
]
func scene(_ ctx: CGContext, _ t: Double) {
    title(ctx, t)
    if mobile {
        monitorCard(ctx, t, 50, 680, 980, 540, flameAt: v1 + 3.2 * k1, webAt: 999)
        let (a, r) = appear(t, v2 - 0.1, 0.35)
        if a > 0 {
            ctx.setAlpha(a)
            roundRect(ctx, rect(50, 1245 + r, 980, 100), 14, fill: rgb(cardFill), stroke: rgb(green), lw: 2.5)
            text(ctx, "Performance tests", font(semi, 36), white, 80, 1308 + r)
            text(ctx, "time · memory", font(mono, 27), green, 1000, 1306 + r, align: 2)
            ctx.setAlpha(1)
        }
        let c = t < v2 - 0.2 ? ["Memory, fibers, the slowest code:", "live, in a running program."] : ["And tests check", "speed and memory."]
        caption(ctx, c, CGFloat(ease((t - 0.3) / 0.5)))
    } else {
        let x0: CGFloat = 860, y0: CGFloat = 229, cw: CGFloat = 960
        let shrink = CGFloat(ease((t - v2 + 0.3) / 0.45))
        monitorCard(ctx, t, x0, y0, cw, 590 - shrink * 132, flameAt: v1 + 7.3 * k1, webAt: v1 + 10.4 * k1)
        let tw: CGFloat = 306, th: CGFloat = 112, gap: CGFloat = 21
        for (i, (tt, sub, c, at)) in tiles.enumerated() {
            let (a, r) = appear(t, v2 + at - 0.1, 0.35)
            if a <= 0 { continue }
            let x = x0 + CGFloat(i) * (tw + gap), y = y0 + 590 - th + r
            ctx.setAlpha(a)
            roundRect(ctx, rect(x, y, tw, th), 14, fill: rgb(cardFill), stroke: rgb(c), lw: 2.5)
            let f = tt == "Tests" ? font(semi, 31) : font(mono, 30)
            draw(ctx, line(tt.hasPrefix("@") ? colour(tt) : [Run(text: tt, color: white)], f), x + 18, y + 47)
            text(ctx, sub, font(mono, sub.count > 22 ? 16.5 : 19), c, x + 18, y + 86)
            ctx.setAlpha(1)
        }
        let c: [String] = t < v1 + 10.2 * k1 ? ["dovy monitor attaches to any running program:", "memory, fibers and the slowest code, live."]
            : t < v2 - 0.2 ? ["No restart, no agent:", "in the terminal or in the browser."]
            : t < v2 + 4.0 ? ["Every program publishes its metrics", "in the Prometheus format."]
            : ["Tests check time, allocations and memory:", "a slowdown fails the build."]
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
