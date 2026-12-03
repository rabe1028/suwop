import XCTest

/// Scrolls only within the independently identified native clipping viewport.
@MainActor enum WriteMenuScrollGesture {
    /// Gallery actions may be lazy native-menu cells at AX text sizes. Discover
    /// their actual clipping viewport before using the same bounded scroll path.
    static func revealGalleryItem(
        _ element: XCUIElement,
        in app: XCUIApplication,
        discoverTowardBottom: Bool = false
    ) -> Bool {
        guard let menu = app.collectionViews.allElementsBoundByIndex.last else { return false }
        let collectionFrame = menu.frame
        let clipping = app.otherElements.containing(.collectionView, identifier: nil)
            .allElementsBoundByIndex.map(\.frame).filter {
                !$0.isEmpty && abs($0.minX - collectionFrame.minX) < 1 &&
                    abs($0.minY - collectionFrame.minY) < 1 && abs($0.width - collectionFrame.width) < 1
            }
        guard !clipping.isEmpty else { return false }
        let frame = clipping.reduce(collectionFrame.intersection(app.frame)) { $0.intersection($1) }
        guard !frame.isEmpty, frame.height > 160 else { return false }
        return reveal(
            element,
            in: app,
            menu: menu,
            viewport: frame.insetBy(dx: 0, dy: 12),
            needsHitTarget: true,
            discoverTowardBottom: discoverTowardBottom
        )
    }

    static func reveal(
        _ element: XCUIElement,
        in app: XCUIApplication,
        menu: XCUIElement,
        viewport: CGRect,
        needsHitTarget: Bool,
        discoverTowardBottom: Bool = false
    ) -> Bool {
        let visible = {
            element.exists && !element.frame.isEmpty && viewport.contains(element.frame) &&
                (!needsHitTarget || element.isHittable)
        }
        if visible() {
            return true
        }
        guard discover(
            element, in: app, menu: menu, viewport: viewport, towardBottom: discoverTowardBottom
        ) else { return false }
        // Native menu pans can consume part of a drag before scrolling, or all of it
        // (run 40081451846: an identical drag scrolled once and later moved nothing).
        // Allow bounded continued alignment only while the clipping deficit decreases,
        // re-issuing a fully swallowed pan at most twice. No menu action is retried
        // and full containment remains required.
        var swallowed = 0
        for _ in 0 ..< 12 {
            if visible() {
                return true
            }
            let before = element.frame
            guard before.height <= viewport.height, before.width <= viewport.width else { return false }
            guard menu.exists,
                  step(element, in: app, menu: menu, viewport: viewport, searchDownward: false) else { return false }
            if visible() {
                return true
            }
            guard element.exists, !element.frame.isEmpty else { return false }
            if element.frame == before, swallowed < 2 {
                swallowed += 1
                continue
            }
            guard clippingDeficit(element.frame, in: viewport) < clippingDeficit(before, in: viewport)
            else { return false }
        }
        return visible()
    }

    private static func clippingDeficit(_ target: CGRect, in viewport: CGRect) -> CGFloat {
        max(0, viewport.minY - target.minY) + max(0, target.maxY - viewport.maxY)
    }

    private static func hasGeometry(_ element: XCUIElement) -> Bool {
        element.exists && !element.frame.isEmpty
    }

    private struct MenuButton {
        let frame: CGRect
        let isEnabled: Bool
    }

    private static func buttonGeometry(in menu: XCUIElement) -> [MenuButton] {
        guard let snapshot = try? menu.snapshot() else {
            return menu.buttons.allElementsBoundByIndex.map { MenuButton(frame: $0.frame, isEnabled: $0.isEnabled) }
        }
        var buttons: [MenuButton] = []
        func collectButtons(in element: any XCUIElementSnapshot) {
            for child in element.children {
                if child.elementType == .button {
                    buttons.append(MenuButton(frame: child.frame, isEnabled: child.isEnabled))
                }
                collectButtons(in: child)
            }
        }
        collectButtons(in: snapshot)
        return buttons
    }

    private static func discover(
        _ element: XCUIElement,
        in app: XCUIApplication,
        menu: XCUIElement,
        viewport: CGRect,
        towardBottom: Bool
    ) -> Bool {
        var attempts: [String] = []
        for downward in [!towardBottom, towardBottom] {
            var stationary = 0
            for _ in 0 ..< 8 {
                if hasGeometry(element) {
                    return true
                }
                guard menu.exists else { return false }
                let before = buttonGeometry(in: menu).map(\.frame)
                guard step(element, in: app, menu: menu, viewport: viewport, searchDownward: downward) else {
                    attempts.append("downward=\(downward) viewport=\(viewport) before=\(before) no usable pan start")
                    // A clipped menu can have a start point in only one direction.
                    break
                }
                if hasGeometry(element) {
                    return true
                }
                let after = buttonGeometry(in: menu).map(\.frame)
                attempts.append("downward=\(downward) viewport=\(viewport) before=\(before) after=\(after)")
                // A native menu can swallow a pan before its scrolling recognizer engages.
                // Confirm a boundary with at most two further stationary pans, within
                // the existing eight-attempt budget; a progressing pan resets the count.
                stationary = after == before ? stationary + 1 : 0
                if stationary > 2 {
                    break
                }
            }
        }
        if !hasGeometry(element) {
            XCTContext.runActivity(named: "Native menu discovery failed") { activity in
                let geometry = XCTAttachment(string: attempts.joined(separator: "\n"))
                geometry.lifetime = .keepAlways
                activity.add(geometry)
                let screenshot = XCTAttachment(screenshot: app.screenshot())
                screenshot.lifetime = .keepAlways
                activity.add(screenshot)
            }
        }
        return hasGeometry(element)
    }

    private static func step(
        _ element: XCUIElement,
        in app: XCUIApplication,
        menu: XCUIElement,
        viewport: CGRect,
        searchDownward: Bool
    ) -> Bool {
        let target = element.exists ? element.frame : .zero
        let downward: Bool
        let distance: CGFloat
        if !target.isEmpty {
            if target.minY < viewport.minY {
                downward = true
                distance = viewport.minY - target.minY
            } else if target.maxY > viewport.maxY {
                downward = false
                distance = target.maxY - viewport.maxY
            } else {
                // A fully contained but unhittable action is not a scrolling problem.
                return false
            }
        } else {
            // Lazy menu cells have no geometry. Search a bounded small sweep,
            // then reverse; switch to exact target geometry as soon as it exists.
            downward = searchDownward
            distance = viewport.height / 3
        }
        let padding = target.isEmpty ? 12 : min(12, max(0, (viewport.height - target.height) / 2))
        let movement = min(viewport.height * 2 / 3, max(24, distance + padding))
        let origin = app.coordinate(withNormalizedOffset: .zero)
        // Start opposite the scroll direction so the whole sweep stays inside
        // the clipping viewport instead of limiting every pan to half its height.
        let preferredY = downward ? viewport.minY + viewport.height / 6 : viewport.maxY - viewport.height / 6
        // Disabled native menu rows can swallow a pan started on their label.
        // Start on an enabled visible row, with room for a drag in this direction.
        // This is positioning only: no menu action is tapped or retried.
        let starts = buttonGeometry(in: menu).filter(\.isEnabled).map(\.frame)
            .filter { !$0.isEmpty && viewport.contains(CGPoint(x: viewport.midX, y: $0.midY)) }
            .map(\.midY).filter { downward ? $0 < viewport.maxY - 44 : $0 > viewport.minY + 44 }
        guard let startY = starts.min(by: { abs($0 - preferredY) < abs($1 - preferredY) }) else { return false }
        let available = downward ? viewport.maxY - startY : startY - viewport.minY
        let start = origin.withOffset(CGVector(dx: viewport.midX, dy: startY))
        let end = origin.withOffset(CGVector(
            dx: viewport.midX,
            dy: startY + (downward ? min(movement, available) : -min(movement, available))
        ))
        start.press(forDuration: 0.1, thenDragTo: end, withVelocity: .slow, thenHoldForDuration: 0.2)
        return true
    }
}
