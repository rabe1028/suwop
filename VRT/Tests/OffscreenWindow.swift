import AppKit
import SwiftUI
import XCTest

/// AppKit makes no event of a pinch, so this one answers what SwiftUI asks of it.
private final class PinchEvent: NSEvent {
    private var part = NSEvent.Phase.began
    private var amount: CGFloat = 0
    private var place = CGPoint.zero
    private weak var target: NSWindow?
    private let time = ProcessInfo.processInfo.systemUptime

    convenience init(_ part: NSEvent.Phase, _ amount: CGFloat, at place: CGPoint, in target: NSWindow) {
        self.init()
        self.part = part
        self.amount = amount
        self.place = place
        self.target = target
    }

    override var type: NSEvent.EventType {
        .magnify
    }

    override var phase: NSEvent.Phase {
        part
    }

    override var magnification: CGFloat {
        amount
    }

    override var locationInWindow: NSPoint {
        place
    }

    override var window: NSWindow? {
        target
    }

    override var windowNumber: Int {
        target?.windowNumber ?? 0
    }

    override var timestamp: TimeInterval {
        time
    }

    override var modifierFlags: NSEvent.ModifierFlags {
        []
    }
}

/// Takes clicks and drags like a window on the screen, but where nobody sees it.
@MainActor final class OffscreenWindow {
    private let window: NSWindow
    private let height: CGFloat

    init(_ view: some View, size: CGSize = CGSize(width: 300, height: 300)) {
        height = size.height
        window = NSWindow(
            contentRect: CGRect(origin: .zero, size: size), styleMask: .borderless, backing: .buffered, defer: false
        )
        window.isReleasedWhenClosed = false
        window.contentView = NSHostingView(rootView: view)
        window.setFrameOrigin(CGPoint(x: -6000, y: -6000))
        window.orderBack(nil)
    }

    func close() {
        window.close()
    }

    /// Points are counted from the top, like in SwiftUI.
    func send(_ type: NSEvent.EventType, at point: CGPoint, count: Int = 1) throws {
        try window.sendEvent(mouse(type, at: point, count: count))
    }

    func pinch(_ part: NSEvent.Phase, by amount: CGFloat = 0, at point: CGPoint) {
        window.sendEvent(PinchEvent(part, amount, at: CGPoint(x: point.x, y: height - point.y), in: window))
    }

    func menu(at point: CGPoint) throws -> [String] {
        let click = try mouse(.rightMouseDown, at: point, count: 1)
        var view = window.contentView?.hitTest(click.locationInWindow)
        while let here = view {
            if let menu = here.menu(for: click) {
                return menu.items.map(\.title)
            }
            view = here.superview
        }
        return []
    }

    private func mouse(_ type: NSEvent.EventType, at point: CGPoint, count: Int) throws -> NSEvent {
        try XCTUnwrap(NSEvent.mouseEvent(
            with: type,
            location: CGPoint(x: point.x, y: height - point.y),
            modifierFlags: [],
            timestamp: ProcessInfo.processInfo.systemUptime,
            windowNumber: window.windowNumber,
            context: nil,
            eventNumber: 0,
            clickCount: count,
            pressure: type == .leftMouseUp ? 0 : 1
        ))
    }

    func draws() throws -> Bool {
        let view = try XCTUnwrap(window.contentView)
        let bitmap = try XCTUnwrap(view.bitmapImageRepForCachingDisplay(in: view.bounds))
        view.cacheDisplay(in: view.bounds, to: bitmap)
        return (0 ..< bitmap.pixelsHigh).contains { y in
            (0 ..< bitmap.pixelsWide).contains { x in (bitmap.colorAt(x: x, y: y)?.alphaComponent ?? 0) > 0.05 }
        }
    }
}
