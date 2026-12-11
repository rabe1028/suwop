import XCTest

final class OrdinarySelectedUITests: XCTestCase {
    @MainActor func testReadOnlyOriginalRendersWithoutGrantingOperations() {
        exerciseReadOnly(large: false)
    }

    @MainActor func testLargeTextReadOnlyOriginalKeepsPreviewAndCloseReachable() {
        exerciseReadOnly(large: true)
    }

    @MainActor private func exerciseReadOnly(large: Bool) {
        let app = XCUIApplication()
        app.launch(fixture: ["--ordinary-selected-fixture"] + (large ? ["--large-text"] : []))
        let tile = app.buttons.matching(NSPredicate(format: "identifier BEGINSWITH 'photo-'")).firstMatch
        XCTAssertTrue(tile.waitUntilPresent(timeout: 15))
        tile.tap()
        XCTAssertTrue(app.staticTexts["ordinarySelectedReadOnly"].waitUntilPresent(timeout: 10))
        XCTAssertTrue(app.images["ordinarySelectedPreview"].waitUntilPresent(timeout: 10))
        XCTAssertFalse(app.buttons["原本ファイルを共有"].isEnabled)
        XCTAssertFalse(app.buttons["写真を編集"].isEnabled)
        XCTAssertFalse(app.buttons["Immich の PIN で変更可否を確認"].exists)
        XCTAssertFalse(app.staticTexts["お気に入りは Apple Photos・Immich の両方に反映します"].exists)
        if large {
            let previous = app.buttons["前の写真"]
            let share = app.buttons["原本ファイルを共有"]
            XCTAssertGreaterThan(
                previous.frame.minY,
                share.frame.maxY,
                "Actual AX3 viewer must use the separate navigation row"
            )
        }
        let close = app.buttons["写真を閉じる"]
        XCTAssertFalse(close.frame.isEmpty)
        XCTAssertTrue(app.frame.contains(close.frame))
        XCTAssertTrue(close.isHittable)
        let screenshot = XCTAttachment(screenshot: app.screenshot())
        screenshot.name = large ? "ordinary-selected-readonly-AX3" : "ordinary-selected-readonly-normal"
        screenshot.lifetime = .keepAlways
        add(screenshot)
        app.buttons["写真を閉じる"].tap()
        XCTAssertTrue(tile.waitUntilPresent(timeout: 10))
    }
}
