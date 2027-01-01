// Copyright (c) 2026 Nassim MOUALEK
// SPDX-License-Identifier: MIT OR Apache-2.0

// What hand-check.sh does to the window from outside it, as a person and
// as a screen reader do: real events posted to the system (CGEvent), the
// elements read through the accessibility client's interface (AXUIElement,
// what VoiceOver uses), a window of another program that takes drops, and
// the notch of the screen. Points are the screen's, from its top left.
//
//   hand trusted                     whether this terminal may do all that
//   hand find PID LABEL              the middle of the element: X Y
//   hand tree PID                    every element: role, label, value
//   hand press PID LABEL             the element's own action, as VoiceOver's
//   hand click X Y                   a click
//   hand type TEXT                   typed keys, one character each
//   hand drag X0 Y0 X1 Y1            a press, the way, and the release
//   hand target X Y W H FILE         a window that writes what is dropped
//   hand full PID on|off             the window's full screen
//   hand notch                       the height the notch takes, 0 for none

import AppKit
import ApplicationServices

let args = Array(CommandLine.arguments.dropFirst())
func die(_ why: String) -> Never {
    FileHandle.standardError.write(Data("hand: \(why)\n".utf8))
    exit(1)
}
func number(_ i: Int) -> Double {
    guard i < args.count, let n = Double(args[i]) else { die("argument \(i) is a number") }
    return n
}

func attribute(_ e: AXUIElement, _ name: String) -> AnyObject? {
    var v: AnyObject?
    return AXUIElementCopyAttributeValue(e, name as CFString, &v) == .success ? v : nil
}
func text(_ e: AXUIElement, _ name: String) -> String { attribute(e, name) as? String ?? "" }
func label(_ e: AXUIElement) -> String {
    let d = text(e, kAXDescriptionAttribute)
    return d != "" ? d : text(e, kAXTitleAttribute)
}
func children(_ e: AXUIElement) -> [AXUIElement] { attribute(e, kAXChildrenAttribute) as? [AXUIElement] ?? [] }
func application(_ i: Int) -> AXUIElement {
    guard i < args.count, let pid = Int32(args[i]) else { die("a process id is missing") }
    return AXUIElementCreateApplication(pid)
}
func window(_ i: Int) -> AXUIElement {
    guard let w = (attribute(application(i), kAXWindowsAttribute) as? [AXUIElement])?.first else { die("no window") }
    return w
}
func all(_ e: AXUIElement) -> [AXUIElement] { [e] + children(e).flatMap(all) }
func named(_ pid: Int, _ name: String) -> AXUIElement {
    // The elements inside a labelled one may carry its text: the first is it.
    guard let e = all(window(pid)).first(where: { label($0) == name }) else { die("no element \(name)") }
    return e
}
func middle(_ e: AXUIElement) -> CGPoint {
    var p = CGPoint.zero, s = CGSize.zero
    guard let pv = attribute(e, kAXPositionAttribute), let sv = attribute(e, kAXSizeAttribute) else { die("no place") }
    AXValueGetValue(pv as! AXValue, .cgPoint, &p)
    AXValueGetValue(sv as! AXValue, .cgSize, &s)
    return CGPoint(x: p.x + s.width / 2, y: p.y + s.height / 2)
}

func mouse(_ type: CGEventType, _ p: CGPoint) {
    CGEvent(mouseEventSource: nil, mouseType: type, mouseCursorPosition: p, mouseButton: .left)?.post(tap: .cghidEventTap)
    usleep(30_000)
}

final class Target: NSView {
    var file = ""
    func note(_ line: String) {
        let old = (try? String(contentsOfFile: file, encoding: .utf8)) ?? ""
        try? (old + line + "\n").write(toFile: file, atomically: true, encoding: .utf8)
    }
    override func draw(_ r: NSRect) { NSColor.systemTeal.setFill(); r.fill() }
    override func draggingEntered(_ i: NSDraggingInfo) -> NSDragOperation { .copy }
    override func performDragOperation(_ i: NSDraggingInfo) -> Bool {
        let board = i.draggingPasteboard
        for u in board.readObjects(forClasses: [NSURL.self], options: [.urlReadingFileURLsOnly: true]) as? [URL] ?? [] {
            note("file \(u.path)")
        }
        if let s = board.string(forType: .string) { note("text \(s)") }
        return true
    }
}

switch args.first {
case "trusted":
    exit(AXIsProcessTrusted() ? 0 : 1)
case "find":
    let p = middle(named(1, args[2]))
    print(Int(p.x), Int(p.y))
case "tree":
    for e in all(window(1)) {
        print(text(e, kAXRoleAttribute), "|", label(e), "|", attribute(e, kAXValueAttribute).map { "\($0)" } ?? "")
    }
case "press":
    if AXUIElementPerformAction(named(1, args[2]), kAXPressAction as CFString) != .success { die("the action failed") }
case "click":
    let p = CGPoint(x: number(1), y: number(2))
    mouse(.mouseMoved, p)
    mouse(.leftMouseDown, p)
    mouse(.leftMouseUp, p)
case "type":
    for c in args[1] {
        let units = Array(String(c).utf16)
        for down in [true, false] {
            let e = CGEvent(keyboardEventSource: nil, virtualKey: 0, keyDown: down)
            e?.keyboardSetUnicodeString(stringLength: units.count, unicodeString: units)
            e?.post(tap: .cghidEventTap)
            usleep(20_000)
        }
    }
case "drag":
    let a = CGPoint(x: number(1), y: number(2)), b = CGPoint(x: number(3), y: number(4))
    mouse(.mouseMoved, a)
    mouse(.leftMouseDown, a)
    for i in 1...20 {
        let t = Double(i) / 20
        mouse(.leftMouseDragged, CGPoint(x: a.x + (b.x - a.x) * t, y: a.y + (b.y - a.y) * t))
    }
    usleep(300_000)
    mouse(.leftMouseUp, b)
case "target":
    let app = NSApplication.shared
    app.setActivationPolicy(.accessory)
    let height = NSScreen.screens[0].frame.height
    let frame = NSRect(x: number(1), y: height - number(2) - number(4), width: number(3), height: number(4))
    let w = NSWindow(contentRect: frame, styleMask: .borderless, backing: .buffered, defer: false)
    let v = Target(frame: NSRect(origin: .zero, size: frame.size))
    v.file = args[5]
    v.registerForDraggedTypes([.fileURL, .string])
    w.contentView = v
    w.level = .floating
    w.orderFrontRegardless()
    Timer.scheduledTimer(withTimeInterval: 60, repeats: false) { _ in exit(0) }
    app.run()
case "full":
    let on = args[2] == "on" ? kCFBooleanTrue : kCFBooleanFalse
    if AXUIElementSetAttributeValue(window(1), "AXFullScreen" as CFString, on!) != .success { die("no full screen") }
case "notch":
    if #available(macOS 12, *) { print(Int(NSScreen.main?.safeAreaInsets.top ?? 0)) } else { print(0) }
default:
    die("one of trusted, find, tree, press, click, type, drag, target, full, notch")
}
