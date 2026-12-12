import XCTest

final class ProtectedPhotosUITests: XCTestCase {
    @MainActor func testBackgroundRelocksAnActuallyVisibleProtectedRaster() {
        let app = XCUIApplication()
        app.launch(fixture: ["--protected-fixture"])
        let authenticate = app.buttons["authenticateProtectedPhotos"]
        XCTAssertTrue(authenticate.waitUntilPresent(timeout: 10))
        authenticate.tap()
        let preview = app.buttons["protectedPreview-44444444-4444-4444-8444-444444444444"]
        XCTAssertTrue(preview.waitUntilPresent(timeout: 10))
        preview.tap()
        XCTAssertTrue(app.images["protectedRaster"].waitUntilPresent(timeout: 10))
        XCUIDevice.shared.press(.home)
        app.activate()
        XCTAssertTrue(app.buttons["authenticateProtectedPhotos"].waitUntilPresent(timeout: 10))
        XCTAssertFalse(app.staticTexts["PRIVATE-PROTECTED.JPG"].exists)
        XCTAssertFalse(app.images["protectedRaster"].exists)
    }
}
