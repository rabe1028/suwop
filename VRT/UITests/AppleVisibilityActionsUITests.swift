import XCTest

final class AppleVisibilityActionsUITests: XCTestCase {
    @MainActor func testHideConfirmationCancellationKeepsPhotoAndCreatesNoHistory() {
        let app = launch()
        startHide(app)
        XCTAssertFalse(app.alerts.staticTexts["PRIVATE-PRODUCT.JPG"].exists)
        app.alerts.buttons["キャンセル"].tap()
        XCTAssertTrue(app.buttons["photo-private-physical-id"].waitUntilPresent(timeout: 10))
        app.openRecord("appleVisibilityHistory")
        XCTAssertTrue(app.staticTexts["このアプリからの操作記録はありません。"].waitUntilPresent(timeout: 10))
    }

    @MainActor private func launch() -> XCUIApplication {
        let app = XCUIApplication()
        app.launch(fixture: ["--visibility-actions-fixture"])
        return app
    }

    @MainActor private func startHide(_ app: XCUIApplication) {
        XCTAssertTrue(app.buttons["selectPhotos"].waitUntilPresent(timeout: 10))
        app.buttons["selectPhotos"].tap()
        let photo = app.buttons["photo-private-physical-id"]
        XCTAssertTrue(photo.waitUntilPresent(timeout: 10))
        XCTAssertTrue(waitUntil(NSPredicate(format: "hittable == true"), on: photo, timeout: 10))
        photo.tap()
        let actions = app.buttons["選択した写真の操作"]
        XCTAssertTrue(actions.isEnabled, "Gallery photo selection must enable the real product action menu.")
        actions.tap()
        app.buttons["hideSelectedApplePhotos"].tap()
        XCTAssertTrue(app.alerts.buttons["Apple Photos で非表示"].waitUntilPresent(timeout: 10))
    }
}
