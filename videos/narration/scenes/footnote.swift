// Draws the corrected footnote of the "Pages like PHP" card as a transparent 1920x1080 overlay: a patch of the
// card's colour over the old line and the new line on it. Args: out.png fontsDir
import AppKit
import CoreText
let a = CommandLine.arguments
CTFontManagerRegisterFontsForURL(URL(fileURLWithPath: a[2] + "/RedHatMono.ttf") as CFURL, .process, nil)
let W = 1920, H = 1080
let cs = CGColorSpace(name: CGColorSpace.sRGB)!
let ctx = CGContext(data: nil, width: W, height: H, bitsPerComponent: 8, bytesPerRow: 0, space: cs, bitmapInfo: CGImageAlphaInfo.premultipliedLast.rawValue)!
func rgb(_ h: Int) -> CGColor { CGColor(srgbRed: CGFloat((h >> 16) & 255) / 255, green: CGFloat((h >> 8) & 255) / 255, blue: CGFloat(h & 255) / 255, alpha: 1) }
ctx.setFillColor(rgb(0x0A1625)); ctx.fill(CGRect(x: 1022, y: H - 692 - 30, width: 790, height: 30))
let s = NSAttributedString(string: "dovy.cc’s script demos run on shared hosting this way · dovy.cc/dovy-vs-php.html", attributes: [
    NSAttributedString.Key(kCTFontAttributeName as String): CTFontCreateWithName("RedHatMono-Regular" as CFString, 16, nil),
    NSAttributedString.Key(kCTForegroundColorAttributeName as String): rgb(0x7C8AA3)])
ctx.textPosition = CGPoint(x: 1028, y: H - 712)
CTLineDraw(CTLineCreateWithAttributedString(s), ctx)
let dest = CGImageDestinationCreateWithURL(URL(fileURLWithPath: a[1]) as CFURL, "public.png" as CFString, 1, nil)!
CGImageDestinationAddImage(dest, ctx.makeImage()!, nil); CGImageDestinationFinalize(dest)
