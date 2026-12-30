import XCTest

final class SemanticSearchUITests: XCTestCase {
    @MainActor func testSlowModelPreparationDoesNotBlockNameSearchOrGallery() {
        let app = XCUIApplication()
        app.launch(fixture: ["--semantic-fixture", "--semantic-warmup"])
        let searchTab = app.tabBars.buttons["検索"]
        XCTAssertTrue(searchTab.waitUntilPresent(timeout: 10))
        searchTab.tap()
        app.buttons["contentAnalysis"].tap()
        let preparing = app.descendants(matching: .any)["semanticModelPreparing"].firstMatch
        XCTAssertTrue(preparing.waitUntilPresent(timeout: 10))
        XCTAssertFalse(app.buttons["pauseInference"].exists)

        let library = app.tabBars.buttons["ライブラリ"]
        XCTAssertTrue(library.isHittable)
        library.tap()
        XCTAssertTrue(app.navigationBars["ライブラリ"].waitUntilPresent(timeout: 5))

        searchTab.tap()
        XCTAssertTrue(preparing.waitUntilPresent(timeout: 10))
        app.navigationBars.buttons["BackButton"].firstMatch.tap()
        app.searchFields.firstMatch.typeTextWhenFocused("one")
        XCTAssertTrue(app.buttons["photo-one"].waitUntilPresent(timeout: 10))
    }
}
