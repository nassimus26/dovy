// text OUT W H [font|size|left or center|x|baseline|text]...: lines of text on a clear picture.
import AppKit
let a = CommandLine.arguments
let W = Int(a[2])!, H = Int(a[3])!
let ctx = CGContext(data: nil, width: W, height: H, bitsPerComponent: 8, bytesPerRow: 0, space: CGColorSpace(name: CGColorSpace.sRGB)!, bitmapInfo: CGImageAlphaInfo.premultipliedLast.rawValue)!
for s in a[4...] {
    let p = s.components(separatedBy: "|")
    let l = CTLineCreateWithAttributedString(NSAttributedString(string: p[5], attributes: [
        NSAttributedString.Key(kCTFontAttributeName as String): CTFontCreateWithName(p[0] as CFString, CGFloat(Double(p[1])!), nil),
        NSAttributedString.Key(kCTForegroundColorAttributeName as String): CGColor(srgbRed: 0.965, green: 0.985, blue: 1, alpha: 1)]))
    let w = CGFloat(CTLineGetTypographicBounds(l, nil, nil, nil)), x = CGFloat(Double(p[3])!)
    print(p[5], Int(w))
    ctx.textPosition = CGPoint(x: p[2] == "center" ? x - w / 2 : x, y: CGFloat(H) - CGFloat(Double(p[4])!)); CTLineDraw(l, ctx)
}
let d = CGImageDestinationCreateWithURL(URL(fileURLWithPath: a[1]) as CFURL, "public.png" as CFString, 1, nil)!
CGImageDestinationAddImage(d, ctx.makeImage()!, nil); CGImageDestinationFinalize(d)
