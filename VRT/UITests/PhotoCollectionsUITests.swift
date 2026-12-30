import XCTest

final class PhotoCollectionsUITests: XCTestCase, LibraryDriving {
    @MainActor func testAnAlbumShowsItsPhotosAndKeepsThePlace() {
        openAlbum("京都旅行")
        openPhoto(photo(at: 5))
        XCTAssertEqual(position, "2 / 40")
        app.swipeLeft()
        XCTAssertTrue(waitUntilUI(timeout: 10) { position == "3 / 40" })
        let filmstrip = app.otherElements["viewerFilmstrip"].firstMatch
        filmstrip.swipeLeft(velocity: .fast)
        XCTAssertTrue(waitUntilUI(timeout: 10) { place > 25 })
        XCTAssertTrue(waitUntilUI(timeout: 10) { settled })
        let last = (place - 1) * 5
        closePhoto()
        XCTAssertTrue(photo(at: last).waitUntilReady(timeout: 10))
        app.navigationBars.buttons["BackButton"].firstMatch.tap()
        XCTAssertTrue(app.navigationBars["コレクション"].waitUntilPresent(timeout: 10))
    }

    @MainActor func testChosenPhotosJoinAndLeaveAnAlbum() {
        openAlbum("京都旅行")
        app.buttons["アルバムの操作"].firstMatch.tap()
        app.buttons["写真を追加"].firstMatch.tap()
        XCTAssertTrue(app.navigationBars["写真を追加"].waitUntilPresent(timeout: 10))
        XCTAssertTrue(photo(at: 1).waitUntilReady(timeout: 10))
        photo(at: 1).tap()
        photo(at: 2).tap()
        XCTAssertTrue(app.staticTexts["2 枚を選択"].waitUntilPresent(timeout: 10))
        app.navigationBars["写真を追加"].buttons["追加"].tap()
        XCTAssertTrue(app.staticTexts["Apple Photos・42 枚"].waitUntilPresent(timeout: 15))

        XCTAssertTrue(app.navigationBars["京都旅行"].buttons["選択"].waitUntilReady(timeout: 10))
        for _ in 0 ..< 6 where !photo(at: 1).exists {
            app.swipeUp()
        }
        XCTAssertTrue(photo(at: 1).exists, "New photos follow those already in the album")
        app.navigationBars["京都旅行"].buttons["選択"].tap()
        photo(at: 1).tap()
        let removal = app.buttons["1 枚をアルバムから解除"]
        XCTAssertTrue(removal.waitUntilReady(timeout: 10))
        removal.tap()
        XCTAssertTrue(app.staticTexts["Apple Photos・41 枚"].waitUntilPresent(timeout: 15))
        XCTAssertTrue(photo(at: 1).waitUntilAbsent(timeout: 10))
        XCTAssertTrue(photo(at: 2).exists)
    }

    @MainActor func testEveryAlbumIsListedAndANewOneCanBeMade() {
        openCollections()
        app.buttons["allAlbums"].firstMatch.tap()
        XCTAssertTrue(app.navigationBars["アルバム"].waitUntilPresent(timeout: 10))
        for title in ["京都旅行", "夏の思い出", "家族", "料理", "山歩き"] {
            XCTAssertTrue(album(title).waitUntilPresent(timeout: 10), title)
        }
        app.navigationBars.buttons["BackButton"].firstMatch.tap()
        XCTAssertTrue(app.buttons["createAlbum"].firstMatch.waitUntilReady(timeout: 10))
        app.buttons["createAlbum"].firstMatch.tap()
        app.textFields["albumTitle"].firstMatch.typeTextWhenFocused("新しい旅")
        app.buttons["作成"].firstMatch.tap()
        app.buttons["allAlbums"].firstMatch.tap()
        XCTAssertTrue(album("新しい旅").waitUntilPresent(timeout: 15))
    }

    @MainActor func testAKindOfMediaListsItsPhotos() {
        openCollections()
        let videos = app.buttons.matching(NSPredicate(format: "label BEGINSWITH %@", "ビデオ")).firstMatch
        for _ in 0 ..< 3 where !videos.isHittable {
            app.swipeUp()
        }
        videos.tap()
        XCTAssertTrue(app.navigationBars["ビデオ"].waitUntilPresent(timeout: 10))
        XCTAssertTrue(app.staticTexts["55 枚"].waitUntilPresent(timeout: 10))
        openPhoto(photo(at: 15))
        XCTAssertEqual(position, "2 / 55")
        closePhoto()
        app.navigationBars["ビデオ"].buttons["selectPhotos"].tap()
        app.buttons["すべて選択"].firstMatch.tap()
        XCTAssertTrue(waitUntilUI(timeout: 10) { selectedCount == 55 })
        app.navigationBars["ビデオ"].buttons["selectPhotos"].tap()
        XCTAssertTrue(app.staticTexts["gallerySelectionCount"].waitUntilAbsent(timeout: 10))
    }

    @MainActor private func openCollections() {
        openLibrary()
        app.tabBars.buttons["コレクション"].tap()
        XCTAssertTrue(album("京都旅行").waitUntilReady(timeout: 15))
    }

    @MainActor private func openAlbum(_ title: String) {
        openCollections()
        album(title).tap()
        XCTAssertTrue(app.navigationBars[title].waitUntilPresent(timeout: 10))
        XCTAssertTrue(photo(at: 5).waitUntilReady(timeout: 10))
    }

    @MainActor private func album(_ title: String) -> XCUIElement {
        app.buttons.matching(NSPredicate(format: "label CONTAINS %@", title)).firstMatch
    }
}
