import XCTest

final class SemanticSearchUITests: XCTestCase {
    @MainActor func testSlowModelPreparationDoesNotBlockNameSearchOrGallery() {
        let app = XCUIApplication()
        app.launch(fixture: ["--semantic-fixture", "--semantic-warmup"])
        let searchTab = app.tabBars.buttons["検索"]
        XCTAssertTrue(searchTab.waitUntilPresent(timeout: 10))
        searchTab.tap()
        app.segmentedControls.buttons["写真の内容"].tap()
        let preparing = app.descendants(matching: .any)["semanticModelPreparing"].firstMatch
        XCTAssertTrue(preparing.waitUntilPresent(timeout: 10))
        XCTAssertFalse(app.buttons["pauseInference"].exists)
        XCTAssertTrue(app.textFields["semanticQuery"].isEnabled)

        let library = app.tabBars.buttons["ライブラリ"]
        XCTAssertTrue(library.isHittable)
        library.tap()
        XCTAssertTrue(app.navigationBars["ライブラリ"].waitUntilPresent(timeout: 5))

        searchTab.tap()
        XCTAssertTrue(preparing.waitUntilPresent(timeout: 10))
        app.segmentedControls.buttons["名前・日付"].tap()
        let nameSearch = app.textFields["photoSearch"]
        XCTAssertTrue(nameSearch.waitUntilPresent(timeout: 5))
        nameSearch.tap()
        nameSearch.typeText("one")
        XCTAssertEqual(nameSearch.value as? String, "one")
    }
}
