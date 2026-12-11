import XCTest

extension XCUIElement {
    /// Stops while the target is still farther than one fling: a fast fling cannot be aimed,
    /// so the caller's ordinary swipes bring the target into view.
    @MainActor func flingToward(_ target: XCUIElement) {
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
