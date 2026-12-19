import AppKit
CTFontManagerRegisterFontsForURL(URL(fileURLWithPath: "/private/tmp/claude-501/s/710323530167/scratchpad/fonts/RedHatDisplay.ttf") as CFURL, .process, nil)
let a = CommandLine.arguments
let patch = NSImage(contentsOfFile: a[1])!.cgImage(forProposedRect: nil, context: nil, hints: nil)!
let W = patch.width, H = patch.height
func mk(_ s: String, _ size: CGFloat) -> CTLine {
    CTLineCreateWithAttributedString(NSAttributedString(string: s, attributes: [
        NSAttributedString.Key(kCTFontAttributeName as String): CTFontCreateWithName("RedHatDisplay-Medium" as CFString, size, nil),
        NSAttributedString.Key(kCTForegroundColorAttributeName as String): CGColor(srgbRed: 0.953, green: 0.984, blue: 1, alpha: 1)]))
}
// size so the old first line measures 726 px, as in the video
let ref = "Dovy and all it builds: one static file,"
var size: CGFloat = 40
let w0 = CTLineGetTypographicBounds(mk(ref, 40), nil, nil, nil); size = 40 * 726 / CGFloat(w0)
print("size", size)
let ctx = CGContext(data: nil, width: W, height: H, bitsPerComponent: 8, bytesPerRow: 0, space: CGColorSpace(name: CGColorSpace.sRGB)!, bitmapInfo: CGImageAlphaInfo.premultipliedLast.rawValue)!
ctx.draw(patch, in: CGRect(x: 0, y: 0, width: W, height: H))
let lines = Array(a[3...]); let base: [CGFloat] = [Double(a[2])!, Double(a[2])! + 59].map { CGFloat($0) }
for (i, s) in lines.enumerated() {
    let l = mk(s, size); let w = CGFloat(CTLineGetTypographicBounds(l, nil, nil, nil))
    ctx.textPosition = CGPoint(x: CGFloat(W) / 2 - w / 2, y: CGFloat(H) - base[i]); CTLineDraw(l, ctx)
}
let d = CGImageDestinationCreateWithURL(URL(fileURLWithPath: a[1].replacingOccurrences(of: ".png", with: "_text.png")) as CFURL, "public.png" as CFString, 1, nil)!
CGImageDestinationAddImage(d, ctx.makeImage()!, nil); CGImageDestinationFinalize(d)
