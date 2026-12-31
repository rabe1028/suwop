import XCTest

final class PhotoBrowsingUITests: XCTestCase, LibraryDriving {
    @MainActor func testViewerTurnsEnlargesAndReturnsToTheGridBySwiping() {
        openLibrary()
        photo(at: 4).tap()
        let picture = app.images["photoPreview"]
        XCTAssertTrue(picture.waitUntilPresent(timeout: 15))
        XCTAssertEqual(position, "5 / 600")

        app.swipeLeft()
        XCTAssertTrue(waitUntilUI(timeout: 10) { position == "6 / 600" })
        app.swipeRight()
        XCTAssertTrue(waitUntilUI(timeout: 10) { position == "5 / 600" })
        for _ in 0 ..< 5 {
            app.swipeLeft(velocity: .fast)
            app.swipeRight(velocity: .fast)
        }
        XCTAssertTrue(app.buttons["写真を閉じる"].exists, "A quick return is not a request to close")
        XCTAssertTrue(waitUntilUI(timeout: 10) { position == "5 / 600" })

        XCTAssertTrue(picture.waitUntilPresent(timeout: 10))
        let fitting = picture.frame.width
        picture.doubleTap()
        XCTAssertTrue(waitUntilUI(timeout: 10) { picture.frame.width > fitting * 1.5 })
        XCTAssertTrue(app.buttons["写真を閉じる"].waitUntilAbsent(timeout: 5), "Controls leave an enlarged photo alone")
        app.swipeDown()
        app.swipeDown()
        XCTAssertFalse(picture.waitUntilAbsent(timeout: 2), "Dragging an enlarged photo moves it")
        picture.doubleTap()
        XCTAssertTrue(waitUntilUI(timeout: 10) { abs(picture.frame.width - fitting) < 2 })

        XCTAssertTrue(app.buttons["写真を閉じる"].waitUntilPresent(timeout: 5))
        app.swipeDown()
        XCTAssertTrue(picture.waitUntilAbsent(timeout: 10))
        XCTAssertTrue(photo(at: 4).waitUntilReady(timeout: 10))
    }

    @MainActor func testPinchingChangesHowManyPhotosFit() {
        openLibrary()
        let standard = photo(at: 0).frame.width
        photo(at: 4).pinch(withScale: 2, velocity: 4)
        XCTAssertTrue(waitUntilUI(timeout: 10) { photo(at: 0).exists && photo(at: 0).frame.width > standard * 1.3 })
        photo(at: 2).pinch(withScale: 0.4, velocity: -4)
        XCTAssertTrue(waitUntilUI(timeout: 10) { photo(at: 0).exists && photo(at: 0).frame.width < standard * 1.3 })
    }

    @MainActor func testMonthOpensItsOwnPhotosAfterScrolling() {
        openLibrary()
        app.buttons["月"].firstMatch.tap()
        let year = app.staticTexts["2025年"].firstMatch
        for _ in 0 ..< 6 where !(year.exists && year.isHittable) {
            app.swipeUp()
        }
        app.swipeUp()
        let cards = app.buttons.matching(NSPredicate(format: "label BEGINSWITH %@", "8月"))
        XCTAssertTrue(waitUntilUI(timeout: 10) { cards.allElementsBoundByIndex.last?.isHittable == true })
        cards.allElementsBoundByIndex.last?.tap()
        let day = app.staticTexts.matching(NSPredicate(format: "label BEGINSWITH %@", "2025年8月")).firstMatch
        XCTAssertTrue(day.waitUntilPresent(timeout: 15))
        XCTAssertTrue(waitUntilUI(timeout: 10) { day.frame.minY < app.frame.height / 3 })
        app.buttons["月"].firstMatch.tap()
        XCTAssertTrue(waitUntilUI(timeout: 10) { year.exists && year.isHittable }, "The months go on from the day")
        app.buttons["すべて"].firstMatch.tap()
        let photos = app.buttons.matching(NSPredicate(format: "identifier BEGINSWITH %@", "photo-photo-"))
        XCTAssertTrue(waitUntilUI(timeout: 10) { photos.firstMatch.exists && !photo(at: 0).exists })
    }

    @MainActor func testAnotherTabLeavesTheLibraryAtItsPlace() {
        openLibrary()
        app.swipeUp()
        app.swipeUp()
        let day = app.staticTexts.matching(NSPredicate(format: "label MATCHES %@", "20[0-9]+年[0-9]+月[0-9]+日"))
            .firstMatch
        XCTAssertTrue(day.waitUntilPresent(timeout: 10))
        let shown = day.label
        app.tabBars.buttons["コレクション"].tap()
        XCTAssertTrue(app.navigationBars["コレクション"].waitUntilPresent(timeout: 10))
        app.tabBars.buttons["ライブラリ"].tap()
        XCTAssertTrue(waitUntilUI(timeout: 10) { day.exists && day.label == shown })
    }

    @MainActor func testTimelineLeadsToTheDaysOfAMonth() throws {
        openLibrary(["--timeline-stays"])
        app.buttons["日"].firstMatch.tap()
        XCTAssertTrue(photo(at: 0).waitUntilReady(timeout: 15))
        let timeline = app.descendants(matching: .any)["写真の位置"].firstMatch
        XCTAssertTrue(timeline.waitUntilPresent(timeout: 10))
        let top = timeline.coordinate(withNormalizedOffset: CGVector(dx: 1, dy: 0))
        photo(at: 3).swipeUp(velocity: .slow)
        top.withOffset(CGVector(dx: -22, dy: 40)).press(
            forDuration: 0.05,
            thenDragTo: app.coordinate(withNormalizedOffset: CGVector(dx: 0.94, dy: 0.6)),
            withVelocity: .default,
            thenHoldForDuration: 0.5
        )
        let month = try XCTUnwrap(timeline.value as? String)
        XCTAssertFalse(month.hasPrefix("2026年12月"))
        let day = app.staticTexts.matching(NSPredicate(format: "label BEGINSWITH %@", month)).firstMatch
        XCTAssertTrue(waitUntilUI(timeout: 10) { day.exists && day.isHittable })
        XCTAssertFalse(photo(at: 0).exists)
    }

    @MainActor func testOneTapSelectsEveryPhotoOfADay() {
        openLibrary()
        app.buttons["日"].firstMatch.tap()
        XCTAssertTrue(photo(at: 0).waitUntilReady(timeout: 15))
        app.buttons["選択"].firstMatch.tap()
        let day = app.buttons["この日を選択"].firstMatch
        XCTAssertTrue(day.waitUntilReady(timeout: 10))
        day.tap()
        XCTAssertTrue(waitUntilUI(timeout: 10) { photo(at: 0).isSelected })
        day.tap()
        XCTAssertTrue(waitUntilUI(timeout: 10) { !photo(at: 0).isSelected })
        day.tap()
        XCTAssertTrue(waitUntilUI(timeout: 10) { selectedCount > 1 })
        let wholeDay = selectedCount
        app.buttons["galleryFilter"].firstMatch.tap()
        app.buttons["お気に入り"].firstMatch.tap()
        XCTAssertTrue(waitUntilUI(timeout: 10) { selectedCount < wholeDay }, "Photos behind a filter are not selected")
        XCTAssertTrue(waitUntilUI(timeout: 10) { photo(at: 0).isSelected }, "A favorite stays selected")
        XCTAssertFalse(photo(at: 1).exists)
    }

    @MainActor func testAFilterWithoutPhotosIsLeftWithOneTap() {
        openLibrary()
        app.buttons["galleryFilter"].firstMatch.tap()
        app.buttons["編集済み"].firstMatch.tap()
        XCTAssertTrue(app.staticTexts["写真が見つかりません"].waitUntilPresent(timeout: 10))
        let screen = XCTAttachment(screenshot: app.screenshot())
        screen.lifetime = .keepAlways
        add(screen)
        app.buttons["絞り込みを解除"].tap()
        XCTAssertTrue(photo(at: 0).waitUntilReady(timeout: 10))
        XCTAssertFalse(app.buttons["絞り込みを解除"].exists)
    }

    @MainActor func testTheMenusTellTheCurrentChoices() {
        openLibrary()
        let size = photo(at: 0).frame.width
        choose("大きく表示", from: "写真の大きさ", in: "galleryOptions")
        XCTAssertTrue(waitUntilUI(timeout: 10) { photo(at: 0).frame.width > size })
        app.buttons["galleryOptions"].tap()
        app.buttons["写真の大きさ"].firstMatch.tap()
        XCTAssertTrue(app.buttons["大きく表示"].firstMatch.waitUntilReady(timeout: 5))
        XCTAssertTrue(app.buttons["大きく表示"].firstMatch.isSelected)
        XCTAssertFalse(app.buttons["標準"].firstMatch.isSelected)
        app.buttons["標準"].firstMatch.tap()
        XCTAssertTrue(waitUntilUI(timeout: 10) { photo(at: 0).frame.width == size })

        choose("Apple Photos", from: "保存先", in: "galleryFilter")
        XCTAssertTrue(waitUntilUI(timeout: 10) { app.buttons["galleryFilter"].label == "Apple Photos" })
        choose("すべての保存先", from: "保存先", in: "galleryFilter")
        XCTAssertTrue(waitUntilUI(timeout: 10) { app.buttons["galleryFilter"].label == "絞り込み" })
    }

    @MainActor private func choose(_ choice: String, from group: String, in menu: String) {
        XCTAssertTrue(app.buttons[menu].waitUntilReady(timeout: 10), menu)
        app.buttons[menu].tap()
        XCTAssertTrue(app.buttons[group].firstMatch.waitUntilReady(timeout: 5), group)
        app.buttons[group].firstMatch.tap()
        XCTAssertTrue(app.buttons[choice].firstMatch.waitUntilReady(timeout: 5), choice)
        app.buttons[choice].firstMatch.tap()
    }

    @MainActor func testTheLibraryPlaysAsASlideshow() {
        openLibrary()
        app.buttons["galleryOptions"].tap()
        app.buttons["スライドショー"].firstMatch.tap()
        let end = app.buttons["スライドショーを終了"]
        if !end.waitUntilPresent(timeout: 10) {
            app.tap()
        }
        XCTAssertTrue(end.waitUntilReady(timeout: 10))
        end.tap()
        XCTAssertTrue(photo(at: 0).waitUntilReady(timeout: 10))
    }

    @MainActor func testHeldDragSelectsPhotosPastTheScreen() {
        openLibrary()
        app.buttons["選択"].firstMatch.tap()
        XCTAssertTrue(app.staticTexts["0 件を選択"].waitUntilPresent(timeout: 10))
        let start = photo(at: 12).coordinate(withNormalizedOffset: CGVector(dx: 0.1, dy: 0.5))
        let end = app.coordinate(withNormalizedOffset: CGVector(dx: 0.97, dy: 0.96))
        start.press(forDuration: 0.6, thenDragTo: end, withVelocity: 500, thenHoldForDuration: 3)
        XCTAssertGreaterThan(selectedCount, 30)
    }

    @MainActor func testViewerReturnsToThePhotoItShowsLast() {
        openLibrary()
        photo(at: 0).tap()
        let picture = app.images["photoPreview"]
        XCTAssertTrue(picture.waitUntilPresent(timeout: 15))
        let filmstrip = app.otherElements["viewerFilmstrip"].firstMatch
        filmstrip.swipeRight(velocity: .fast)
        XCTAssertFalse(picture.waitUntilAbsent(timeout: 1), "The start of the strip is not a request to close")
        for _ in 0 ..< 3 {
            filmstrip.swipeLeft(velocity: .fast)
        }
        XCTAssertTrue(waitUntilUI(timeout: 10) { place > 40 })
        XCTAssertTrue(waitUntilUI(timeout: 10) { settled })
        let last = place - 1
        app.buttons["写真を閉じる"].tap()
        XCTAssertTrue(photo(at: last).waitUntilReady(timeout: 10))
    }

    @MainActor func testOneTapHidesTheControlsOfAPhoto() {
        openLibrary()
        openPhoto(photo(at: 4))
        let picture = app.images["photoPreview"]
        picture.tap()
        XCTAssertTrue(app.buttons["写真を閉じる"].waitUntilAbsent(timeout: 5))
        app.swipeLeft()
        XCTAssertTrue(picture.waitUntilPresent(timeout: 10))
        XCTAssertFalse(app.buttons["写真を閉じる"].exists, "Turning to another photo does not bring the controls back")
        picture.tap()
        XCTAssertTrue(app.buttons["写真を閉じる"].waitUntilReady(timeout: 5))
        XCTAssertEqual(position, "6 / 600")
    }

    @MainActor func testTheInformationLeadsToPhotosTakenNearby() {
        openLibrary(["--places"])
        openPhoto(photo(at: 0))
        app.buttons["写真の保存先と情報"].tap()
        let nearby = app.buttons["photoInfoNearby"]
        XCTAssertTrue(app.descendants(matching: .any)["photoInfoMap"].waitUntilPresent(timeout: 10))
        for _ in 0 ..< 4 where !nearby.isHittable {
            app.swipeUp()
        }
        XCTAssertTrue(nearby.waitUntilReady(timeout: 10))
        nearby.tap()
        XCTAssertTrue(app.navigationBars["近くの写真"].waitUntilPresent(timeout: 10))
        XCTAssertTrue(app.staticTexts["3 枚"].waitUntilPresent(timeout: 10), "The photo of another city is not near")
        let picture = XCTAttachment(screenshot: app.screenshot())
        picture.name = "nearby"
        picture.lifetime = .keepAlways
        add(picture)
        app.buttons["nearbyPhotoMap"].firstMatch.tap()
        XCTAssertTrue(app.navigationBars["近くの写真"].waitUntilAbsent(timeout: 10))
    }

    @MainActor func testAHeldPhotoOffersItsActions() {
        openLibrary()
        XCTAssertFalse(photo(at: 1).label.contains("お気に入り"))
        photo(at: 1).press(forDuration: 1)
        let favorite = app.buttons["お気に入りに追加"].firstMatch
        XCTAssertTrue(favorite.waitUntilReady(timeout: 10))
        favorite.tap()
        XCTAssertTrue(waitUntilUI(timeout: 15) { photo(at: 1).label.contains("お気に入り") })
        XCTAssertTrue(waitUntilUI(timeout: 10) { photo(at: 2).isHittable })
        photo(at: 2).press(forDuration: 1)
        let select = app.buttons["写真を選択"].firstMatch
        XCTAssertTrue(select.waitUntilReady(timeout: 10))
        select.tap()
        XCTAssertTrue(waitUntilUI(timeout: 10) { photo(at: 2).isSelected })
        XCTAssertEqual(selectedCount, 1)
    }

    @MainActor func testAYearLeadsToItsMonths() {
        openLibrary()
        app.buttons["年"].firstMatch.tap()
        let year = app.buttons.matching(NSPredicate(format: "label BEGINSWITH %@", "2025年")).firstMatch
        XCTAssertTrue(year.waitUntilReady(timeout: 10))
        year.tap()
        let heading = app.staticTexts["2025年"].firstMatch
        XCTAssertTrue(waitUntilUI(timeout: 10) { heading.exists && heading.isHittable })
        XCTAssertTrue(app.buttons.matching(NSPredicate(format: "label BEGINSWITH %@", "12月")).firstMatch.exists)
    }
}
