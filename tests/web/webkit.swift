// Copyright (c) 2026 Nassim MOUALEK
// SPDX-License-Identifier: MIT OR Apache-2.0

// A window of WebKit, the engine of Safari, on a Mac, driven by `page.mjs`:
// `webkit WIDTH HEIGHT`. It reads one JSON request a line, `{"id": 1, "do":
// "load", ...}`, and answers `{"id": 1, "value": ...}` or `{"id": 1,
// "error": "..."}`. The pointer's and the keyboard's events are given to
// the view itself, so nothing else on the screen gets them.
import Cocoa
import WebKit

let size = CGSize(width: Double(CommandLine.arguments[1])!, height: Double(CommandLine.arguments[2])!)

func answer(_ id: Int, _ key: String, _ value: Any) {
    let data = try! JSONSerialization.data(withJSONObject: ["id": id, key: value], options: [.fragmentsAllowed])
    FileHandle.standardOutput.write(data + Data([10]))
}

// Keeps WebKit drawing in a window that is not the front one.
class Window: NSWindow {
    override var canBecomeKey: Bool { true }
    override var isKeyWindow: Bool { true }
    override var occlusionState: NSWindow.OcclusionState { .visible }
}

// `CGWindowListCreateImage`, which newer SDKs do not declare; a program may
// take the picture of its own windows.
typealias Shown = @convention(c) (CGRect, UInt32, UInt32, UInt32) -> Unmanaged<CGImage>?
let shown = unsafeBitCast(dlsym(UnsafeMutableRawPointer(bitPattern: -2), "CGWindowListCreateImage"), to: Shown.self)

class Host: NSObject, NSApplicationDelegate {
    var window: Window!
    var view: WKWebView!

    func applicationDidFinishLaunching(_: Notification) {
        // What goes wrong in the page, for `errors` of `page.mjs`.
        let configuration = WKWebViewConfiguration()
        configuration.userContentController.addUserScript(WKUserScript(source: """
            window.wrong = [];
            addEventListener("error", (e) => wrong.push(String(e.error ?? e.message)));
            addEventListener("unhandledrejection", (e) => wrong.push(String(e.reason)));
            const { error, warn } = console;
            console.error = (...a) => { wrong.push(a.join(" ")); error(...a); };
            window.warned = [];
            console.warn = (...a) => { warned.push(a.join(" ")); warn(...a); };
            """, injectionTime: .atDocumentStart, forMainFrameOnly: true))
        view = WKWebView(frame: CGRect(origin: .zero, size: size), configuration: configuration)
        window = Window(contentRect: CGRect(origin: CGPoint(x: 40, y: 40), size: size), styleMask: [.borderless], backing: .buffered, defer: false)
        window.contentView = view
        window.orderBack(nil)
        window.makeFirstResponder(view)
        Thread.detachNewThread {
            while let line = readLine() {
                let m = try! JSONSerialization.jsonObject(with: Data(line.utf8)) as! [String: Any]
                DispatchQueue.main.async { self.run(m) }
            }
            exit(0)
        }
    }

    // The view gets the event, since the window of a program that is not
    // the active one keeps the first click for itself.
    func mouse(_ type: NSEvent.EventType, _ m: [String: Any]) -> NSEvent {
        // The window's origin is at the bottom.
        let at = CGPoint(x: m["x"] as! Double, y: size.height - (m["y"] as! Double))
        return NSEvent.mouseEvent(
            with: type, location: at, modifierFlags: [], timestamp: ProcessInfo.processInfo.systemUptime,
            windowNumber: window.windowNumber, context: nil, eventNumber: 0, clickCount: 1, pressure: 1)!
    }

    func run(_ m: [String: Any]) {
        let id = m["id"] as! Int
        switch m["do"] as! String {
        case "load":
            view.load(URLRequest(url: URL(string: m["url"] as! String)!))
        case "js":
            view.callAsyncJavaScript("return await (\(m["code"] as! String))", in: nil, in: .page) { r in
                switch r {
                case .success(let v): answer(id, "value", v)
                case .failure(let e as NSError):
                    answer(id, "error", (e.userInfo["WKJavaScriptExceptionMessage"] as? String) ?? "\(e)")
                }
            }
            return
        case "click":
            view.mouseDown(with: mouse(.leftMouseDown, m))
            view.mouseUp(with: mouse(.leftMouseUp, m))
        case "wheel":
            let e = CGEvent(scrollWheelEvent2Source: nil, units: .pixel, wheelCount: 1, wheel1: Int32(-(m["dy"] as! Double)), wheel2: 0, wheel3: 0)!
            view.scrollWheel(with: NSEvent(cgEvent: e)!)
        case "key":
            func event(_ type: NSEvent.EventType) -> NSEvent {
                let text = m["text"] as! String
                return NSEvent.keyEvent(
                    with: type, location: .zero, modifierFlags: [], timestamp: ProcessInfo.processInfo.systemUptime,
                    windowNumber: window.windowNumber, context: nil, characters: text, charactersIgnoringModifiers: text,
                    isARepeat: false, keyCode: UInt16(m["code"] as! Int))!
            }
            view.keyDown(with: event(.keyDown))
            view.keyUp(with: event(.keyUp))
        case "text":
            (view as Any as! NSTextInputClient).insertText(m["text"] as! String, replacementRange: NSRange(location: NSNotFound, length: 0))
        case "compose":
            let s = m["text"] as! String
            (view as Any as! NSTextInputClient).setMarkedText(
                s, selectedRange: NSRange(location: s.utf16.count, length: 0), replacementRange: NSRange(location: NSNotFound, length: 0))
        case "picture":
            // What the window server shows of this window: a snapshot of the
            // view leaves WebGPU's canvases black.
            guard let image = shown(CGRect.null, 1 << 3, UInt32(window.windowNumber), 1 << 0)?.takeRetainedValue() else {
                return answer(id, "error", "the window has no picture")
            }
            let png = NSBitmapImageRep(cgImage: image).representation(using: .png, properties: [:])!
            answer(id, "value", png.base64EncodedString())
            return
        default:
            return answer(id, "error", "unknown request")
        }
        answer(id, "value", true)
    }
}

let app = NSApplication.shared
app.setActivationPolicy(.accessory)
let host = Host()
app.delegate = host
app.run()
