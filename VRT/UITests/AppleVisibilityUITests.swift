import notify
import XCTest

final class AppleVisibilityUITests: XCTestCase {
    @MainActor func testOpenInfoRemovesNamesLocationAndResourcesAfterHiddenRefresh() {
        let app = launch()
        let privateNames = app.staticTexts.matching(NSPredicate(format: "label CONTAINS %@", "PRIVATE-"))
        XCTAssertTrue(privateNames.firstMatch.waitUntilPresent(timeout: 10))
        XCTAssertTrue(app.staticTexts.matching(NSPredicate(format: "label CONTAINS %@", "37.12345")).firstMatch.exists)
        app.buttons["visibilityHideFixture"].tap()
        XCTAssertTrue(app.staticTexts["写真を表示できません"].waitUntilPresent(timeout: 10))
        XCTAssertEqual(privateNames.count, 0)
        XCTAssertEqual(app.staticTexts.matching(NSPredicate(format: "label CONTAINS %@", "37.12345")).count, 0)
        XCTAssertFalse(app.buttons["Apple Photos から削除"].exists)
        app.terminate()
    }

    @MainActor func testOpenMetadataSheetClosesAfterItsAppleSourceIsExcluded() {
        let notification = "jp.rabe1028.suwop.vrt.hide." + UUID().uuidString
        let app = launch(hideNotification: notification)
        let metadata = app.buttons["日時・位置情報を変更"]
        XCTAssertTrue(metadata.waitUntilPresent(timeout: 10))
        for _ in 0 ..< 8 {
            if metadata.isHittable {
                break
            }
            app.swipeUp()
        }
        metadata.tap()
        let sheet = app.navigationBars["メタデータ"]
        guard sheet.waitUntilPresent(timeout: 3) else {
            return XCTFail("Metadata sheet must open before the fixture excludes its source")
        }
        XCTAssertEqual(notify_post(notification), 0)
        XCTAssertTrue(app.staticTexts["写真を表示できません"].waitUntilPresent(timeout: 10))
        let dismissed = XCTNSPredicateExpectation(
            predicate: NSPredicate(format: "exists == false"),
            object: app.navigationBars["メタデータ"]
        )
        XCTAssertEqual(XCTWaiter.wait(for: [dismissed], timeout: 3), .completed)
        XCTAssertEqual(app.staticTexts.matching(NSPredicate(format: "label CONTAINS %@", "PRIVATE-")).count, 0)
        XCTAssertFalse(app.textFields["metadataDate"].exists)
        app.terminate()
    }

    @MainActor private func launch(hideNotification: String? = nil) -> XCUIApplication {
        let app = XCUIApplication()
        app.launchEnvironment["SUWOP_TEST_HIDE_NOTIFICATION"] = hideNotification
        app.launchArguments = ["--visibility-fixture"]
        app.launch()
        return app
    }
}
