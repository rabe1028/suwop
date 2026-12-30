import XCTest

final class ProcessingUITests: XCTestCase {
    @MainActor func testLongProgressRemainsReadableAtAX3() {
        verifyLayout(largeText: true)
    }

    @MainActor private func verifyLayout(largeText: Bool) {
        let app = XCUIApplication()
        app.launch(fixture: ["--processing-fixture"] + (largeText ? ["--large-text"] : []))
        let share = app.buttons["原本ファイルを共有"]
        XCTAssertTrue(share.waitUntilPresent(timeout: 20))
        let information = app.buttons["写真の保存先と情報"]
        let shareFrame = share.frame
        let informationFrame = information.frame
        let status = app.staticTexts["photoOperationStatus"]
        XCTAssertTrue(status.waitUntilPresent(timeout: 5))
        XCTAssertTrue(status.label.contains("1/2"))
        XCTAssertTrue(status.isHittable)
        XCTAssertTrue(app.buttons["stopPhotoOperation"].isHittable)
        XCTAssertTrue(app.frame.contains(status.frame))
        XCTAssertFalse(share.isEnabled)

        app.buttons["finishProcessingFixture"].tap()
        XCTAssertTrue(status.waitUntilAbsent(timeout: 5))
        XCTAssertTrue(share.isEnabled)
        XCTAssertEqual(share.frame, shareFrame, "Share moved when progress ended")
        XCTAssertEqual(information.frame, informationFrame, "The header moved when progress ended")
    }
}
