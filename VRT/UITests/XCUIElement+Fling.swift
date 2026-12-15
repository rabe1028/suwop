import XCTest

extension XCUIElement {
    /// A fast swipe can pass a short disclosure entirely at AX3. After the
    /// long flings, steer toward the current frame and stop inertia on release.
    @MainActor func scrollBatch(to target: XCUIElement) {
        flingToward(target)
        for _ in 0 ..< 40 {
            if target.isHittable {
                return
            }
            let viewport = frame
            guard viewport.height > 0 else { return }
            let distance = (target.frame.midY - viewport.midY) / viewport.height
            let offset = min(0.34, max(-0.34, distance / 2))
            let start = coordinate(withNormalizedOffset: CGVector(dx: 0.5, dy: 0.5 + offset))
            let end = coordinate(withNormalizedOffset: CGVector(dx: 0.5, dy: 0.5 - offset))
            start.press(forDuration: 0.05, thenDragTo: end, withVelocity: .fast, thenHoldForDuration: 0.2)
        }
    }

    @MainActor private func flingToward(_ target: XCUIElement) {
        let start = coordinate(withNormalizedOffset: CGVector(dx: 0.5, dy: 0.8))
        let end = coordinate(withNormalizedOffset: CGVector(dx: 0.5, dy: 0.2))
        var travel = frame.height
        for _ in 0 ..< 10 {
            let before = target.frame.minY - frame.maxY
            guard before > travel * 1.2 else { return }
            start.press(
                forDuration: 0.05,
                thenDragTo: end,
                withVelocity: XCUIGestureVelocity(rawValue: 10000),
                thenHoldForDuration: 0
            )
            travel = max(travel, before - (target.frame.minY - frame.maxY))
        }
    }
}
