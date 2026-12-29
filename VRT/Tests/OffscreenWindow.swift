import AppKit
import SwiftUI
import XCTest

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
        try window.sendEvent(XCTUnwrap(NSEvent.mouseEvent(
            with: type,
            location: CGPoint(x: point.x, y: height - point.y),
            modifierFlags: [],
            timestamp: ProcessInfo.processInfo.systemUptime,
            windowNumber: window.windowNumber,
            context: nil,
            eventNumber: 0,
            clickCount: count,
            pressure: type == .leftMouseUp ? 0 : 1
        )))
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
