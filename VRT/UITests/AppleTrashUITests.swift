import XCTest

final class AppleTrashUITests: XCTestCase {
    @MainActor func testPendingVisibilityActionIsReachableAtAccessibilityTextSize() {
        let app = XCUIApplication()
        app.launchArguments = ["--trash-fixture", "--pending", "--large-text"]
        app.launch()
        XCTAssertTrue(app.buttons["閉じる"].waitForExistence(timeout: 10))
        let action = app.buttons["appleTrashInspect-33333333-3333-4333-8333-333333333333"]
        for _ in 0 ..< 15 {
            if action.isHittable {
                break
            }
            app.swipeUp()
        }
        XCTAssertTrue(action.exists)
        XCTAssertTrue(action.isHittable)
        app.terminate()
    }

    @MainActor func testAppleOnlyPhotoInfoExposesDestinationSpecificDeletionAndDisablesWhenBusy() {
        let app = XCUIApplication()
        app.launchArguments = ["--trash-fixture", "--cycle-trash-states"]
        app.launch()
        defer { app.terminate() }
        assertDeletion(in: app, busy: false, multiple: false)
        app.buttons["trashFixtureBusy"].tap()
        assertDeletion(in: app, busy: true, multiple: false)
        app.buttons["trashFixtureMultiple"].tap()
        assertDeletion(in: app, busy: false, multiple: true)
    }

    @MainActor private func assertDeletion(in app: XCUIApplication, busy: Bool, multiple: Bool) {
        let deletion = app.buttons[multiple ? "Apple 側のすべての 2 件を削除" : "Apple Photos から削除"]
        XCTAssertTrue(deletion.waitForExistence(timeout: 10))
        XCTAssertTrue(waitUntilUI(timeout: 10) { deletion.isEnabled == !busy })
        XCTAssertFalse(app.buttons["Immich のゴミ箱に移す"].exists)
    }
}
