import XCTest

final class SemanticSearchUITests: XCTestCase {
    @MainActor func testSearchTabSwitchesDimensionWithoutResumingPausedAnalysis() {
        let app = XCUIApplication()
        app.launchArguments = ["--semantic-fixture"]
        app.launch()
        defer { app.terminate() }
        XCTAssertTrue(app.tabBars.buttons["検索"].waitUntilPresent(timeout: 10))
        app.tabBars.buttons["検索"].tap()
        app.segmentedControls.buttons["写真の内容"].tap()
        XCTAssertTrue(app.textFields["semanticQuery"].waitUntilPresent(timeout: 10))
        XCTAssertTrue(app.buttons["解析を開始・再開"].waitUntilPresent(timeout: 5))
        XCTAssertFalse(app.buttons["pauseInference"].exists)
        app.buttons["semanticDimensions"].tap()
        app.buttons["512次元・情報量を優先"].tap()
        XCTAssertTrue(app.buttons["解析を開始"].waitUntilPresent(timeout: 5))
        XCTAssertFalse(app.buttons["semanticSearch"].isEnabled)
        app.buttons["semanticDimensions"].tap()
        app.buttons["256次元・容量を節約"].tap()
        XCTAssertTrue(app.buttons["解析を開始・再開"].waitUntilPresent(timeout: 5))
        XCTAssertFalse(app.buttons["pauseInference"].exists)
    }

    @MainActor func testSlowModelPreparationDoesNotBlockNameSearchOrGallery() {
        let app = XCUIApplication()
        app.launchArguments = ["--semantic-fixture", "--semantic-warmup"]
        app.launch()
        defer { app.terminate() }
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

    @MainActor func testUnreadablePhotoCanBeExcludedAndAnalysisContinues() {
        let app = XCUIApplication()
        app.launchArguments = ["--semantic-fixture", "--semantic-failure"]
        app.launch()
        defer { app.terminate() }
        XCTAssertTrue(app.tabBars.buttons["検索"].waitUntilPresent(timeout: 10))
        app.tabBars.buttons["検索"].tap()
        app.segmentedControls.buttons["写真の内容"].tap()
        let exclude = app.buttons["excludeFailedInference"]
        XCTAssertTrue(exclude.waitUntilPresent(timeout: 10))
        if !exclude.isHittable {
            app.swipeUp()
        }
        exclude.tap()
        XCTAssertTrue(app.staticTexts["skippedInferenceCount"].waitUntilPresent(timeout: 10))
        XCTAssertFalse(exclude.exists)
        XCTAssertTrue(app.buttons["解析を開始・再開"].waitUntilPresent(timeout: 10))
        XCTAssertFalse(app.buttons["pauseInference"].exists)
    }
}
