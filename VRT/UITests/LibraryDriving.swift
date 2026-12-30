import XCTest

/// Drives the real gallery over drawn photos.
protocol LibraryDriving: XCTestCase {}

extension LibraryDriving {
    @MainActor var selectedCount: Int {
        Int(app.staticTexts["gallerySelectionCount"].firstMatch.label.split(separator: " ")[0]) ?? 0
    }

    @MainActor var place: Int {
        position.flatMap { Int($0.split(separator: " ")[0]) } ?? 0
    }

    @MainActor var settled: Bool {
        let before = place
        RunLoop.current.run(until: Date(timeIntervalSinceNow: 0.5))
        return before == place
    }

    @MainActor var app: XCUIApplication {
        XCUIApplication()
    }

    @MainActor var position: String? {
        app.otherElements["viewerFilmstrip"].firstMatch.value as? String
    }

    @MainActor func photo(at index: Int) -> XCUIElement {
        app.buttons["photo-photo-\(index)"].firstMatch
    }

    @MainActor func openLibrary(_ arguments: [String] = []) {
        continueAfterFailure = false
        app.launch(fixture: ["--library-fixture", "--ui-test-animations"] + arguments)
        XCTAssertTrue(photo(at: 0).waitUntilReady(timeout: 60))
    }

    @MainActor func openPhoto(_ photo: XCUIElement) {
        photo.tap()
        XCTAssertTrue(app.images["photoPreview"].waitUntilPresent(timeout: 15))
    }

    @MainActor func closePhoto() {
        app.buttons["写真を閉じる"].tap()
        XCTAssertTrue(app.images["photoPreview"].waitUntilAbsent(timeout: 10))
    }

    @MainActor func openSearch(for text: String? = nil) {
        app.tabBars.buttons["検索"].tap()
        if let text {
            app.searchFields.firstMatch.typeTextWhenFocused(text)
        }
    }
}
