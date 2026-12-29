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
        XCTAssertFalse(app.buttons["お気に入りに追加"].isEnabled)
        if large {
            for label in ["原本ファイルを共有", "写真を編集", "写真の保存先と情報"] {
                XCTAssertTrue(app.frame.contains(app.buttons[label].frame), label)
            }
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
