// The first two slides of both videos, redrawn on 27 December 2026 at the owner's request: "show a more unreadable
// code of rust" and "a more readable dovy version". The task is the same in both, the names of the active users; the
// Rust is written as a library author writes it (any iterable, with its lifetime), the Dovy is two lines. Both were
// compiled and run that day (rustc: ["ada"]; dovy: [ada]). The owner then reminded that Dovy "is not about
// readability only": the slides ask "Power and speed, but at what cost?" and "Or clarity, with nothing given up?"
// (`make_opening.py`). Last form: three slides in 14.3 s (429 frames), the slogan first; see `tRust`, `tDovy`.
// opening a|m plate.png outDir frames fps 0 fontsDir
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


let WF = CGFloat(W)
let orange = 0xFF8A3D, blue = 0x7AA2F7, field = 0x5FE0B0, lineInk = 0x1F3A5A
func K(_ s: String) -> Run { Run(text: s, color: blue) }
func P(_ s: String) -> Run { Run(text: s, color: plain) }
func T(_ s: String) -> Run { Run(text: s, color: ty) }
func F(_ s: String) -> Run { Run(text: s, color: orange) }
func D(_ s: String) -> Run { Run(text: s, color: field) }
func C(_ s: String) -> Run { Run(text: s, color: teal) }
func V(_ s: String) -> Run { Run(text: s, color: fn) }

// Colours a line of Rust: a comment, keywords, lifetimes, types, and the names that are called.
let rustWords: Set<String> = ["fn", "let", "mut", "for", "in", "if", "pub", "where"]
func rustLine(_ code: String) -> [Run] {
    var body = code, note = ""
    if let r = code.range(of: "//") { body = String(code[..<r.lowerBound]); note = String(code[r.lowerBound...]) }
    var runs: [Run] = []
    var word = ""
    func flush(_ next: Character?) {
        guard !word.isEmpty else { return }
        let c: Int
        if word.hasPrefix("'") { c = orange }
        else if rustWords.contains(word) { c = blue }
        else if word.first!.isUppercase { c = ty }
        else if next == "(" { c = orange }
        else if word == "str" { c = ty }
        else { c = plain }
        runs.append(Run(text: word, color: c)); word = ""
    }
    for ch in body {
        if ch.isLetter || ch.isNumber || ch == "_" || (ch == "'" && word.isEmpty) { word.append(ch) }
        else { flush(ch); runs.append(Run(text: String(ch), color: plain)) }
    }
    flush(nil)
    if !note.isEmpty { runs.append(Run(text: note, color: 0xFFD27A)) }   // bright: the comments are the point of the slide
    return runs
}
// What a Rust developer keeps in mind while writing it (the owner, 27 December 2026: "show in the code snippet the
// constraints taken into consideration when a developer codes, mainly borrowing"): who owns the list, that the users
// are borrowed and not moved, that only one mutable reference exists at a time, that the names must not outlive the
// users (the lifetime 'a), and that the result is moved to the caller. Compiled and run with rustc: ["ada"].
let rustWide = [
    "fn names<'a>(users: &'a [User]) -> Vec<&'a str> {",
    "    let mut out: Vec<&'a str> = Vec::new();   // owner",
    "    let sink: &mut Vec<&'a str> = &mut out;   // one &mut at a time",
    "    for user in users.iter() {                // borrowed, not moved",
    "        if user.active {",
    "            sink.push(user.name.as_str());    // must not outlive 'a",
    "        }",
    "    }",
    "    out                                       // moved to the caller",
    "}",
]
let rustTall = [
    "fn names<'a>(users: &'a [User])",
    "    -> Vec<&'a str> {",
    "    // owner",
    "    let mut out: Vec<&'a str> = Vec::new();",
    "    // one &mut at a time",
    "    let sink: &mut Vec<&'a str> = &mut out;",
    "    // borrowed, not moved",
    "    for user in users.iter() {",
    "        if user.active {",
    "            // must not outlive 'a",
    "            sink.push(user.name.as_str());",
    "        }",
    "    }",
    "    // moved to the caller",
    "    out",
    "}",
]
let rust: [[Run]] = (mobile ? rustTall : rustWide).map(rustLine)
let dovy: [[Run]] = [
    [Run(text: "fun", color: kw), P(" "), V("names"), P("(users: "), T("List"), P("<"), T("User"), P(">) =")],
    [P("    users."), V("filter"), P(" { it."), C("active"), P(" }."), V("map"), P(" { it."), C("name"), P(" }")],
]
func count(_ ls: [[Run]]) -> Int { ls.reduce(0) { $0 + $1.reduce(0) { $0 + $1.text.count } } }

// Three slides, one idea each, said once (the owner refused two faster cuts: "the first 10 sec of the video are the
// most important", "you tried to compress many things in a super short time", and the dilemma was heard twice):
//   0 - tRust   the slogan, question then answer;
//   tRust - tDovy   what power and speed cost in Rust: the code typed in 2.6 s, then held 1.5 s (the owner found
//                   the 4.7 s without a voice after "come at a cost" a long pause: "just reduce it");
//   tDovy - end     the same function in Dovy.
let tRust = 4.6, tDovy = 9.1      // 429 frames = 14.3 s in all
let label = "ACTIVE USER NAMES"

func header(_ ctx: CGContext, _ t: Double) {
    if !mobile {
        ctx.setFillColor(rgb(lineInk)); ctx.fill(rect(100, 169, 1720, 3))
        ctx.setFillColor(rgb(0x27CEDE)); ctx.fill(rect(100, 168, 6, 4))
        text(ctx, t < tRust ? "THE LANGUAGE" : label, font(mono, 28), labelInk, 1806, 112, align: 2, kern: 1.3)
    } else {
        text(ctx, t < tRust ? "THE LANGUAGE" : label, font(mono, 31), labelInk, 930, 210, align: 2, kern: 1.5)
    }
}
func caption(_ ctx: CGContext, _ lines: [String], _ a: CGFloat) {
    if mobile {
        let f = font(med, 46)
        for (i, l) in lines.enumerated() { text(ctx, l, f, capInk, WF / 2, 1560 + CGFloat(i) * 62, align: 1, alpha: a) }
    } else {
        text(ctx, lines.joined(separator: " "), font(med, 38), capInk, 960, 955, align: 1, alpha: a)
    }
}
// A code window: its title bar, then `lines` typed from `start` over `d` seconds, with the cursor.
func window(_ ctx: CGContext, _ t: Double, _ a: CGFloat, file: String, lang: String, langInk: Int,
            lines: [[Run]], size: CGFloat, lh: CGFloat, start: Double, d: Double,
            x: CGFloat, y: CGFloat, w: CGFloat, h: CGFloat, top: CGFloat) {
    ctx.setAlpha(a)
    roundRect(ctx, rect(x, y, w, h), 26, fill: rgb(cardFill), stroke: rgb(cardLine), lw: 3)
    ctx.setFillColor(rgb(cardLine)); ctx.fill(rect(x, y + 97, w, 2))
    for (i, c) in [0xFF6B6B, 0xFF9F43, 0x5FE0B0].enumerated() {
        ctx.setFillColor(rgb(c)); ctx.fillEllipse(in: rect(x + 38 + CGFloat(i) * 30, y + 40, 18, 18))
    }
    ctx.setAlpha(1)
    text(ctx, file, font(mono, 28), muted, x + 164, y + 59, alpha: a)
    text(ctx, lang, font(bold, 32), langInk, x + w - 40, y + 60, align: 2, alpha: a)
    let total = count(lines)
    var left = Int(Double(total) * clamp((t - start) / d))
    let f = font(mono, size)
    var cx = x + 40, cy = y + 97 + top
    for (i, runs) in lines.enumerated() {
        let n = runs.reduce(0) { $0 + $1.text.count }
        let shown = prefix(runs, left)
        let l = line(shown, f, alpha: a)
        let yy = y + 97 + top + CGFloat(i) * lh
        draw(ctx, l, x + 40, yy)
        if left > 0 { cx = x + 40 + width(l); cy = yy }
        left -= min(left, n)
        if left == 0 && shown.reduce(0, { $0 + $1.text.count }) < n { break }
    }
    // The cursor, while typing and for a moment after.
    if t >= start && t < start + d + 0.5 {
        ctx.setFillColor(rgb(orange, a * 0.9)); ctx.fill(rect(cx + 3, cy - size * 0.82, 3, size))
    }
}
func prefix(_ runs: [Run], _ n: Int) -> [Run] {
    var left = n; var out: [Run] = []
    for r in runs where left > 0 { let p = String(r.text.prefix(left)); left -= p.count; out.append(Run(text: p, color: r.color)) }
    return out
}
func scene(_ ctx: CGContext, _ t: Double) {
    // Each slide fades into the next in 0.24 s.
    let x1 = CGFloat(clamp((t - (tRust - 0.12)) / 0.24)), x2 = CGFloat(clamp((t - (tDovy - 0.12)) / 0.24))
    let s0 = 1 - x1, a = x1 * (1 - x2), b = x2
    let ask = appear(t, 0.3, 0.4), ans = appear(t, 2.5, 0.4)          // the question, then "Dovy refuses to choose."
    let hard = appear(t, tRust + 2.0, 0.35)                           // "come at a cost"
    let nat = appear(t, tDovy + 1.9, 0.35)                            // "takes two lines"
    let free = appear(t, tDovy + 2.2, 0.35), safe = appear(t, tDovy + 3.2, 0.35)   // "and stays memory-safe"
    if s0 > 0 {
        let said = t < 2.45 ? ["Power, clarity, or speed?"] : ["Dovy refuses to choose."]
        if mobile {
            text(ctx, "Power, clarity", font(bold, 118), white, WF / 2, 760 + ask.1, align: 1, alpha: s0 * ask.0)
            text(ctx, "or speed?", font(bold, 118), white, WF / 2, 900 + ask.1, align: 1, alpha: s0 * ask.0)
            text(ctx, "Dovy refuses", font(bold, 100), teal, WF / 2, 1110 + ans.1, align: 1, alpha: s0 * ans.0)
            text(ctx, "to choose.", font(bold, 100), teal, WF / 2, 1230 + ans.1, align: 1, alpha: s0 * ans.0)
        } else {
            text(ctx, "Power, clarity or speed?", font(bold, 112), white, 960, 480 + ask.1, align: 1, alpha: s0 * ask.0)
            text(ctx, "Dovy refuses to choose.", font(bold, 96), teal, 960, 640 + ans.1, align: 1, alpha: s0 * ans.0)
        }
        caption(ctx, said, s0 * ask.0)
    }
    if mobile {
        text(ctx, "Power. Speed.", font(bold, 104), white, WF / 2, 436, align: 1, alpha: a)
        text(ctx, "At a cost.", font(bold, 104), orange, WF / 2, 552 + hard.1, align: 1, alpha: a * hard.0)
        text(ctx, "Same function.", font(bold, 104), white, WF / 2, 436, align: 1, alpha: b)
        text(ctx, "Two lines.", font(bold, 104), teal, WF / 2, 552 + nat.1, align: 1, alpha: b * nat.0)
        if a > 0 {
            window(ctx, t, a, file: "users.rs", lang: "Rust", langInk: orange, lines: rust, size: 29, lh: 43,
                   start: tRust + 0.4, d: 2.6, x: 50, y: 630, w: 980, h: 830, top: 58)
            caption(ctx, ["In Rust, power and speed", "come at a cost."], a)
        }
        if b > 0 {
            window(ctx, t, b, file: "users.dovy", lang: "Dovy", langInk: teal, lines: dovy, size: 31, lh: 62,
                   start: tDovy + 0.4, d: 1.6, x: 50, y: 630, w: 980, h: 300, top: 84)
            // What the Rust slide asked of its writer, and Dovy does not (the owner: "so people understand Dovy's
            // freedom from these constraints"). Dovy has no lifetimes to write and no borrow checker.
            // "No GC" at the owner's request: the README states memory safety "with no garbage collector".
            text(ctx, "No lifetimes. No borrow checker. No GC.", font(semi, 45), teal, WF / 2, 1030 + free.1, align: 1, alpha: b * free.0)
            text(ctx, "Still fast and memory-safe.", font(bold, 58), white, WF / 2, 1120 + safe.1, align: 1, alpha: b * safe.0)
            caption(ctx, ["In Dovy, the same function takes", "two lines, and stays fast and memory-safe."], b)
        }
    } else {
        text(ctx, "Power. Speed.", font(bold, 84), white, 101, 462, alpha: a)
        text(ctx, "At a cost.", font(bold, 84), orange, 101, 560 + hard.1, alpha: a * hard.0)
        text(ctx, "Same function.", font(bold, 78), white, 101, 462, alpha: b)
        text(ctx, "Two lines.", font(bold, 84), teal, 101, 560 + nat.1, alpha: b * nat.0)
        if a > 0 {
            window(ctx, t, a, file: "users.rs", lang: "Rust", langInk: orange, lines: rust, size: 25, lh: 47,
                   start: tRust + 0.4, d: 2.6, x: 730, y: 200, w: 1092, h: 626, top: 62)
            caption(ctx, ["In Rust, power and speed come at a cost."], a)
        }
        if b > 0 {
            window(ctx, t, b, file: "users.dovy", lang: "Dovy", langInk: teal, lines: dovy, size: 35, lh: 70,
                   start: tDovy + 0.4, d: 1.6, x: 730, y: 330, w: 1092, h: 300, top: 84)
            text(ctx, "No lifetimes. No borrow checker. No GC.", font(semi, 44), teal, 1276, 712 + free.1, align: 1, alpha: b * free.0)
            text(ctx, "Still fast and memory-safe.", font(bold, 50), white, 1276, 786 + safe.1, align: 1, alpha: b * safe.0)
            caption(ctx, ["In Dovy, the same function takes two lines, and stays fast and memory-safe."], b)
        }
    }
}

let cs = CGColorSpace(name: CGColorSpace.sRGB)!
for i in 0..<frames {
    let t = Double(i) / fps
    let ctx = CGContext(data: nil, width: W, height: H, bitsPerComponent: 8, bytesPerRow: 0, space: cs,
                        bitmapInfo: CGImageAlphaInfo.premultipliedLast.rawValue)!
    ctx.draw(plate, in: CGRect(x: 0, y: 0, width: W, height: H))
    header(ctx, t)
    scene(ctx, t)
    let img = ctx.makeImage()!
    let url = URL(fileURLWithPath: String(format: "%@/%05d.png", outDir, i))
    let dest = CGImageDestinationCreateWithURL(url as CFURL, "public.png" as CFString, 1, nil)!
    CGImageDestinationAddImage(dest, img, nil); CGImageDestinationFinalize(dest)
}
