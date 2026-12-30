import XCTest

final class PhotoSearchUITests: XCTestCase, LibraryDriving {
    @MainActor func testSearchFindsPhotosByTheirDate() {
        openLibrary()
        app.tabBars.buttons["検索"].tap()
        let field = app.searchFields.firstMatch
        field.typeTextWhenFocused("2026年11月")
        XCTAssertTrue(app.buttons.matching(NSPredicate(format: "label CONTAINS %@", "2026年11月")).firstMatch
            .waitUntilPresent(timeout: 15))
        XCTAssertFalse(app.buttons.matching(NSPredicate(format: "label CONTAINS %@", "2026年12月")).firstMatch.exists)
    }

    @MainActor func testASelectionBelongsToTheSearchOnScreen() {
        openLibrary()
        app.tabBars.buttons["検索"].tap()
        let field = app.searchFields.firstMatch
        field.typeTextWhenFocused("2026年")
        let month = monthChip("12月")
        reach(month)
        app.buttons["selectPhotos"].firstMatch.tap()
        XCTAssertTrue(app.staticTexts["0 件を選択"].waitUntilPresent(timeout: 10))

        let leading = month.frame.minX
        month.swipeLeft()
        XCTAssertTrue(waitUntilUI(timeout: 5) { !month.exists || month.frame.minX < leading - 40 })
        app.staticTexts["searchMatchCount"].firstMatch.swipeLeft()
        XCTAssertFalse(waitUntilUI(timeout: 1) { selectedCount > 0 }, "A swipe above the photos selects none of them")

        photo(at: 1).tap()
        XCTAssertTrue(waitUntilUI(timeout: 10) { selectedCount == 1 })
        reach(monthChip("9月"))
        monthChip("9月").tap()
        XCTAssertTrue(waitUntilUI(timeout: 10) { selectedCount == 0 })
    }

    @MainActor func testPhotosWithSimilarContentOpenAndCanBeSelected() {
        openLibrary(["--analyzed-content"])
        app.tabBars.buttons["検索"].tap()
        app.searchFields.firstMatch.typeTextWhenFocused("海")
        XCTAssertTrue(app.staticTexts["内容が近い写真"].waitUntilPresent(timeout: 15))
        let closest = app.buttons["related-photo-0"]
        XCTAssertTrue(closest.waitUntilReady(timeout: 10))
        closest.tap()
        XCTAssertTrue(app.images["photoPreview"].waitUntilPresent(timeout: 15))
        XCTAssertEqual(position, "1 / 60")
        app.swipeLeft()
        XCTAssertTrue(waitUntilUI(timeout: 10) { position == "2 / 60" })
        app.buttons["写真を閉じる"].tap()

        XCTAssertTrue(closest.waitUntilReady(timeout: 10))
        app.buttons["selectPhotos"].firstMatch.tap()
        closest.tap()
        XCTAssertTrue(waitUntilUI(timeout: 10) { selectedCount == 1 })
        XCTAssertTrue(waitUntilUI(timeout: 10) { closest.isSelected })
        app.buttons["すべて選択"].firstMatch.tap()
        XCTAssertTrue(waitUntilUI(timeout: 10) { selectedCount == 60 })
    }

    @MainActor func testPhotosWithSimilarContentStayInPlaceAboveTheMatches() {
        openLibrary(["--analyzed-content"])
        app.tabBars.buttons["検索"].tap()
        app.searchFields.firstMatch.typeTextWhenFocused("IMG")
        let closest = app.buttons["related-photo-0"]
        XCTAssertTrue(closest.waitUntilReady(timeout: 15))
        let place = closest.frame
        closest.tap()
        XCTAssertTrue(app.images["photoPreview"].waitUntilPresent(timeout: 15))
        app.swipeLeft()
        XCTAssertTrue(waitUntilUI(timeout: 10) { position == "2 / 60" })
        app.buttons["写真を閉じる"].tap()
        XCTAssertTrue(closest.waitUntilReady(timeout: 10))
        XCTAssertEqual(closest.frame.minY, place.minY, accuracy: 1)
    }

    @MainActor func testSimilarPhotosReturnToTheOneShownLast() {
        openLibrary(["--analyzed-content"])
        app.tabBars.buttons["検索"].tap()
        app.searchFields.firstMatch.typeTextWhenFocused("海")
        let closest = app.buttons["related-photo-0"]
        XCTAssertTrue(closest.waitUntilReady(timeout: 15))
        closest.tap()
        XCTAssertTrue(app.images["photoPreview"].waitUntilPresent(timeout: 15))
        for _ in 0 ..< 3 {
            app.otherElements["viewerFilmstrip"].firstMatch.swipeLeft(velocity: .fast)
        }
        XCTAssertTrue(waitUntilUI(timeout: 10) { place > 25 })
        XCTAssertTrue(waitUntilUI(timeout: 10) { settled })
        let last = (0 ..< 600).sorted { ($0 * 37 % 101, $0) < ($1 * 37 % 101, $1) }[place - 1]
        app.buttons["写真を閉じる"].tap()
        XCTAssertTrue(app.buttons["related-photo-\(last)"].waitUntilReady(timeout: 10))
        XCTAssertFalse(app.keyboards.firstMatch.exists, "The results are not covered again")
        app.buttons["selectPhotos"].firstMatch.tap()
        XCTAssertTrue(app.staticTexts["gallerySelectionCount"].waitUntilPresent(timeout: 10))
        RunLoop.current.run(until: Date(timeIntervalSinceNow: 1))
        XCTAssertTrue(app.buttons["related-photo-\(last)"].isHittable, "Nothing pulls the photos back to the top")
    }

    /// The choices are in one row that is wider than the screen.
    @MainActor private func reach(_ chip: XCUIElement) {
        XCTAssertTrue(chip.waitUntilPresent(timeout: 15))
        for _ in 0 ..< 8 where !app.frame.contains(chip.frame) {
            let distance: CGFloat = chip.frame.minX < 0 ? 160 : -160
            let start = app.coordinate(withNormalizedOffset: .zero)
                .withOffset(CGVector(dx: app.frame.midX - distance / 2, dy: chip.frame.midY))
            start.press(forDuration: 0.05, thenDragTo: start.withOffset(CGVector(dx: distance, dy: 0)))
        }
        XCTAssertTrue(chip.waitUntilReady(timeout: 10))
    }

    @MainActor private func monthChip(_ month: String) -> XCUIElement {
        app.buttons.matching(NSPredicate(format: "label BEGINSWITH %@", month)).firstMatch
    }

    @MainActor func testSuggestionsAndFormerSearchesAreOneTapAway() {
        openLibrary()
        openSearch()
        let favorites = app.buttons.matching(NSPredicate(format: "label CONTAINS %@", "お気に入り")).firstMatch
        XCTAssertTrue(favorites.waitUntilReady(timeout: 15))
        favorites.tap()
        XCTAssertTrue(matches("47").waitUntilPresent(timeout: 10))
        openPhoto(photo(at: 13))
        XCTAssertEqual(position, "2 / 47")
        closePhoto()

        app.searchFields.firstMatch.buttons.firstMatch.tap()
        let former = app.buttons.matching(NSPredicate(format: "label == %@", "お気に入り")).firstMatch
        XCTAssertTrue(app.staticTexts["最近の検索"].waitUntilPresent(timeout: 10))
        former.tap()
        XCTAssertTrue(matches("47").waitUntilPresent(timeout: 10))
        app.searchFields.firstMatch.buttons.firstMatch.tap()
        app.buttons["最近の検索を消去"].tap()
        XCTAssertTrue(app.staticTexts["最近の検索"].waitUntilAbsent(timeout: 10))
    }

    @MainActor func testSearchNarrowsByKindAndLeadsToAlbums() {
        openLibrary()
        openSearch(for: "京都")
        let album = app.buttons.matching(NSPredicate(format: "label BEGINSWITH %@", "京都旅行")).firstMatch
        XCTAssertTrue(album.waitUntilReady(timeout: 15))
        XCTAssertTrue(matches("40").waitUntilPresent(timeout: 10))
        let videos = app.buttons
            .matching(NSPredicate(format: "label BEGINSWITH %@ AND NOT label CONTAINS %@", "ビデオ", "、")).firstMatch
        reach(videos)
        videos.tap()
        XCTAssertTrue(matches("40").waitUntilAbsent(timeout: 10))
        XCTAssertTrue(videos.waitUntilAbsent(timeout: 10), "A chosen kind moves into the search field")
        reach(album)
        album.tap()
        XCTAssertTrue(app.navigationBars["京都旅行"].waitUntilPresent(timeout: 10))
        XCTAssertTrue(photo(at: 5).waitUntilReady(timeout: 10))
        app.navigationBars.buttons["BackButton"].firstMatch.tap()
        XCTAssertTrue(app.navigationBars["検索"].waitUntilPresent(timeout: 10))
        XCTAssertTrue(matches("40").waitUntilAbsent(timeout: 10), "The chosen kind still applies")
    }

    @MainActor func testASavedSearchOpensFromCollectionsUntilItIsDeleted() {
        openLibrary()
        let collections = app.tabBars.buttons["コレクション"]
        collections.tap()
        XCTAssertTrue(app.navigationBars["コレクション"].waitUntilPresent(timeout: 10))
        openSearch(for: "京都")
        XCTAssertTrue(matches("40").waitUntilPresent(timeout: 15))
        app.typeText("\n")
        XCTAssertTrue(app.keyboards.firstMatch.waitUntilAbsent(timeout: 10))
        app.buttons["saveSearch"].firstMatch.tap()
        let editor = app.navigationBars["検索を保存"]
        XCTAssertTrue(editor.buttons["保存"].waitUntilReady(timeout: 10))
        editor.buttons["保存"].tap()
        XCTAssertTrue(editor.waitUntilAbsent(timeout: 10))

        collections.tap()
        XCTAssertTrue(app.navigationBars["コレクション"].waitUntilPresent(timeout: 10))
        let saved = app.buttons["savedSearch"].firstMatch
        for _ in 0 ..< 6 where !(saved.exists && saved.isHittable) {
            app.swipeUp()
        }
        saved.tap()
        XCTAssertTrue(app.navigationBars["京都"].waitUntilPresent(timeout: 10))
        XCTAssertTrue(app.staticTexts["40 枚"].waitUntilPresent(timeout: 10))

        app.buttons["savedSearchActions"].firstMatch.tap()
        app.buttons["検索を削除"].firstMatch.tap()
        XCTAssertTrue(app.staticTexts["保存した検索を削除しますか？"].waitUntilPresent(timeout: 10))
        app.buttons["検索を削除"].firstMatch.tap()
        XCTAssertTrue(app.navigationBars["コレクション"].waitUntilPresent(timeout: 10))
        XCTAssertTrue(saved.waitUntilAbsent(timeout: 10))
    }

    @MainActor func testACandidateReplacesTheWordThatLedToIt() {
        openLibrary()
        openSearch(for: "京")
        let candidate = app.buttons
            .matching(NSPredicate(format: "label == %@", "候補：アルバム 京都旅行、40 枚")).firstMatch
        XCTAssertTrue(candidate.waitUntilReady(timeout: 15))
        candidate.tap()
        XCTAssertTrue(matches("40").waitUntilPresent(timeout: 10))
        XCTAssertTrue(candidate.waitUntilAbsent(timeout: 10), "A chosen album moves into the search field")
        openPhoto(photo(at: 5))
        XCTAssertEqual(position, "2 / 40")
        closePhoto()
    }

    @MainActor private func matches(_ count: String) -> XCUIElement {
        app.staticTexts.matching(identifier: "searchMatchCount")
            .matching(NSPredicate(format: "label == %@", "一致した写真 \(count) 枚")).firstMatch
    }
}
