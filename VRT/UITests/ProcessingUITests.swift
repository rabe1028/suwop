import XCTest

final class ProcessingUITests: XCTestCase {
    @MainActor func testProgressDoesNotMoveViewerControls() {
        verifyLayout(largeText: false)
    }

    @MainActor func testLongProgressRemainsReadableAtAX3() {
        verifyLayout(largeText: true)
    }

    @MainActor private func verifyLayout(largeText: Bool) {
        let app = XCUIApplication()
        app.launchArguments = ["--processing-fixture"] + (largeText ? ["--large-text"] : [])
        app.launch()
        defer { app.terminate() }
        let share = app.buttons["原本ファイルを共有"]
        XCTAssertTrue(share.waitForExistence(timeout: 20))
        let previous = app.buttons["前の写真"]
        let shareFrame = share.frame
        let previousFrame = previous.frame
        let status = app.staticTexts["photoOperationStatus"]
        XCTAssertTrue(status.waitForExistence(timeout: 5))
        XCTAssertTrue(status.label.contains("1/2"))
        XCTAssertTrue(status.isHittable)
        XCTAssertTrue(app.buttons["stopPhotoOperation"].isHittable)
        XCTAssertTrue(app.frame.contains(status.frame))
        XCTAssertFalse(share.isEnabled)

        app.buttons["finishProcessingFixture"].tap()
        XCTAssertTrue(status.waitForNonExistence(timeout: 5))
        XCTAssertTrue(share.isEnabled)
        XCTAssertEqual(share.frame, shareFrame, "Share moved when progress ended")
        XCTAssertEqual(previous.frame, previousFrame, "Navigation moved when progress ended")
    }
}
