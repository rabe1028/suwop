import XCTest

final class ImmichLiveParentArchiveUITests: XCTestCase {
    @MainActor func testSelectedLiveParentCancelsThenRoundtripsWithoutChangingRelatedAssets() {
        exerciseParent(largeText: false)
    }

    @MainActor func testLargeTextSelectedParentDisclosureAndActionsRemainReachable() {
        exerciseParent(largeText: true)
    }

    @MainActor private func exerciseParent(largeText: Bool) {
        let app = XCUIApplication()
        // Set the override to 0 to run the original entry journey.
        let opensCancellation = largeText
            && ProcessInfo.processInfo.environment["SUWOP_TEST_LIVE_PARENT_CANCEL"] != "0"
        // Closing the viewer and reopening a gallery photo needs UIKit's animated
        // dismissal; without animations the gallery once stayed unhittable.
        app.launchArguments = ["--immich-archive-fixture", "--archive-live-parent", "--ui-test-animations"]
            + (largeText ? ["--large-text"] : [])
            + (opensCancellation ? ["--start-at-live-parent-cancellation"] : [])
        app.launch()
        if !opensCancellation {
            openChange(in: app, destination: "アーカイブ")
        }
        assertDisclosure(in: app, destination: "アーカイブ", largeText: largeText, captureTitle: largeText)
        app.buttons["cancelImmichArchive"].tap()
        XCTAssertTrue(app.buttons["confirmImmichArchive"].waitForNonExistence(timeout: 10))
        let closeViewer = app.buttons["写真を閉じる"]
        guard closeViewer.waitUntilReady(timeout: 10) else {
            XCTFail("Cancelling the prompt must return to a closable photo viewer")
            return
        }
        closeViewer.tap()
        XCTAssertTrue(closeViewer.waitUntilAbsent(timeout: 10))
        let busy = app.staticTexts["archiveFixtureBusy"]
        guard waitUntilUI(timeout: 10, condition: { busy.exists && busy.label == "busy=0" }) else {
            XCTFail("Cancelling the confirmation must finish before checking the archive state")
            return
        }
        expect("attempts=0", id: "archiveFixtureAttempts", in: app)
        expect("writes=0", id: "archiveFixtureWrites", in: app)
        expect("source=timeline", id: "archiveFixtureSource", in: app)
        for (destination, count) in [("アーカイブ", 1), ("タイムライン", 2)] {
            openChange(in: app, destination: destination)
            assertDisclosure(in: app, destination: destination, largeText: largeText)
            let action = app.buttons["confirmImmichArchive"]
            XCTAssertEqual(action.label, destination + "へ変更")
            action.tap()
            XCTAssertTrue(action.waitForNonExistence(timeout: 10))
            app.buttons["写真を閉じる"].tap()
            expect("attempts=\(count)", id: "archiveFixtureAttempts", in: app)
            expect("related=unchanged,reads=0", id: "archiveFixtureRelated", in: app)
            expect("original=intact", id: "archiveFixtureOriginal", in: app)
            expect("albums=2", id: "archiveFixtureAlbums", in: app)
            expect("auth=0", id: "archiveFixtureAuthentication", in: app)
            app.buttons["表示と操作"].tap()
            let refresh = app.buttons["一覧を更新"]
            guard WriteMenuScrollGesture.revealGalleryItem(refresh, in: app), refresh.isEnabled else {
                XCTFail("The exact gallery refresh menu action must be visible and enabled: " + app.debugDescription)
                return
            }
            refresh.tap()
            expect("scans=\(count + 1)", id: "archiveFixtureScans", in: app)
        }
        app.terminate()
    }

    @MainActor private func openChange(in app: XCUIApplication, destination: String) {
        let source = app.buttons["photo-33333333-3333-4333-8333-333333333333"]
        XCTAssertTrue(source.existsOrWait(timeout: 10))
        source.tap()
        app.buttons["写真を編集"].tap()
        let lock = app.buttons["lockDisplayedImmichPhoto"]
        reveal(lock, in: app)
        XCTAssertFalse(lock.isEnabled, "Parent placement must not grant PIN visibility actions")
        let action = app.buttons["changeDisplayedImmichArchive"]
        reveal(action, in: app)
        XCTAssertTrue(action.label.contains(destination))
        XCTAssertTrue(action.isHittable)
        action.tap()
        let confirmation = app.buttons["confirmImmichArchive"]
        // Native scrolling menus can consume the first tap to stop scrolling.
        // Retry only opening the prompt, while the original menu remains present;
        // never retry the confirmation or a submitted mutation.
        if !confirmation.waitForExistence(timeout: 2), action.exists, action.isHittable {
            action.tap()
        }
        XCTAssertTrue(confirmation.existsOrWait(timeout: 10))
    }

    @MainActor private func reveal(_ element: XCUIElement, in app: XCUIApplication) {
        let menu = app.collectionViews.firstMatch
        for _ in 0 ..< 4 {
            if element.exists, !element.frame.isEmpty, app.frame.contains(element.frame) {
                return
            }
            menu.swipeDown()
        }
        for _ in 0 ..< 4 {
            if element.exists, !element.frame.isEmpty, app.frame.contains(element.frame) {
                return
            }
            menu.swipeUp()
        }
        XCTAssertTrue(element.exists)
        XCTAssertFalse(element.frame.isEmpty)
        XCTAssertTrue(app.frame.contains(element.frame))
    }

    @MainActor private func assertDisclosure(
        in app: XCUIApplication, destination: String, largeText: Bool, captureTitle: Bool = false
    ) {
        let text = app.staticTexts["immichArchiveSelectedItemDisclosure"]
        XCTAssertTrue(text.existsOrWait(timeout: 10))
        XCTAssertTrue(text.label.contains("選択した項目の Immich の表示先だけを変更します。"))
        XCTAssertTrue(text.label.contains("関連する写真や動画の表示先は変わりません。"))
        if largeText {
            let scroll = app.scrollViews.firstMatch
            let title = app.staticTexts["immichArchiveConfirmationTitle"]
            XCTAssertTrue(title.existsOrWait(timeout: 10))
            let titleFrame = title.frame
            XCTAssertFalse(titleFrame.isEmpty)
            XCTAssertTrue(title.isHittable && app.frame.contains(titleFrame))
            XCTAssertEqual(title.label, destination + "へ変更しますか？")
            if captureTitle {
                let image = XCTAttachment(screenshot: app.screenshot())
                image.name = "selected-Live-parent-AX3-titleBeforeScroll"
                image.lifetime = .keepAlways
                add(image)
            }
            scroll.swipeUp()
        }
        for id in ["confirmImmichArchive", "cancelImmichArchive"] {
            let button = app.buttons[id]
            XCTAssertTrue(button.isEnabled)
            XCTAssertTrue(button.isHittable)
            XCTAssertTrue(app.frame.contains(button.frame))
        }
        XCTAssertFalse(app.secureTextFields["immichLockedPIN"].exists)
        let image = XCTAttachment(screenshot: app.screenshot())
        image.name = largeText ? "selected-Live-parent-AX3" : "selected-Live-parent-normal"
        image.lifetime = .keepAlways
        add(image)
    }

    @MainActor private func expect(_ label: String, id: String, in app: XCUIApplication) {
        let element = app.staticTexts[id]
        if element.exists, element.label == label {
            return
        }
        let ready = XCTNSPredicateExpectation(
            predicate: NSPredicate(format: "label == %@", label),
            object: element
        )
        XCTAssertEqual(XCTWaiter.wait(for: [ready], timeout: 10), .completed)
    }
}
