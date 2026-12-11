import XCTest

final class AppleTrashUITests: XCTestCase {
    @MainActor func testPendingVisibilityActionIsReachableAtAccessibilityTextSize() {
        let app = XCUIApplication()
        app.launch(fixture: ["--trash-fixture", "--pending", "--large-text"])
        XCTAssertTrue(app.buttons["閉じる"].waitUntilPresent(timeout: 10))
        let action = app.buttons["appleTrashInspect-33333333-3333-4333-8333-333333333333"]
        for _ in 0 ..< 15 {
            if action.isHittable {
                break
            }
            app.swipeUp()
        }
        XCTAssertTrue(action.exists)
        XCTAssertTrue(action.isHittable)
    }
}
