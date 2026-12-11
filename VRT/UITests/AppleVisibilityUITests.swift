import notify
import XCTest

final class AppleVisibilityUITests: XCTestCase {
    @MainActor func testOpenMetadataSheetClosesAfterItsAppleSourceIsExcluded() {
        let notification = "jp.rabe1028.suwop.vrt.hide." + UUID().uuidString
        let app = XCUIApplication()
        app.launch(fixture: ["--visibility-fixture", "--hide-notification", notification])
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
        XCTAssertTrue(app.navigationBars["メタデータ"].waitUntilAbsent(timeout: 3))
        XCTAssertEqual(app.staticTexts.matching(NSPredicate(format: "label CONTAINS %@", "PRIVATE-")).count, 0)
        XCTAssertFalse(app.textFields["metadataDate"].exists)
    }
}
