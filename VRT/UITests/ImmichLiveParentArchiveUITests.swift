import XCTest

final class ImmichLiveParentArchiveUITests: XCTestCase {
    @MainActor func testLargeTextSelectedParentDisclosureAndActionsRemainReachable() {
        let app = XCUIApplication()
        // Set the override to 0 to run the original entry journey.
        let opensCancellation = ProcessInfo.processInfo.environment["SUWOP_TEST_LIVE_PARENT_CANCEL"] != "0"
        // Closing the viewer and reopening a gallery photo needs UIKit's animated
        // dismissal; without animations the gallery once stayed unhittable.
        app.launch(fixture: [
            "--immich-archive-fixture", "--archive-live-parent", "--ui-test-animations", "--large-text",
        ] + (opensCancellation ? ["--start-at-live-parent-cancellation"] : []))
        if !opensCancellation {
            openChange(in: app, destination: "アーカイブ")
        }
        assertDisclosure(in: app, destination: "アーカイブ")
        app.buttons["cancelImmichArchive"].tap()
        XCTAssertTrue(app.buttons["confirmImmichArchive"].waitUntilAbsent(timeout: 10))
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
        if !confirmation.waitUntilPresent(timeout: 2), action.exists, action.isHittable {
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

    @MainActor private func assertDisclosure(in app: XCUIApplication, destination: String) {
        let text = app.staticTexts["immichArchiveSelectedItemDisclosure"]
        XCTAssertTrue(text.existsOrWait(timeout: 10))
        XCTAssertTrue(text.label.contains("選択した項目の Immich の表示先だけを変更します。"))
        XCTAssertTrue(text.label.contains("関連する写真や動画の表示先は変わりません。"))
        let scroll = app.scrollViews.firstMatch
        let title = app.staticTexts["immichArchiveConfirmationTitle"]
        XCTAssertTrue(title.existsOrWait(timeout: 10))
        let titleFrame = title.frame
        XCTAssertFalse(titleFrame.isEmpty)
        XCTAssertTrue(title.isHittable && app.frame.contains(titleFrame))
        XCTAssertEqual(title.label, destination + "へ変更しますか？")
        let capture = XCTAttachment(screenshot: app.screenshot())
        capture.name = "selected-Live-parent-AX3-titleBeforeScroll"
        capture.lifetime = .keepAlways
        add(capture)
        scroll.swipeUp()
        for id in ["confirmImmichArchive", "cancelImmichArchive"] {
            let button = app.buttons[id]
            XCTAssertTrue(button.isEnabled)
            XCTAssertTrue(button.isHittable)
            XCTAssertTrue(app.frame.contains(button.frame))
        }
        XCTAssertFalse(app.secureTextFields["immichLockedPIN"].exists)
        let image = XCTAttachment(screenshot: app.screenshot())
        image.name = "selected-Live-parent-AX3"
        image.lifetime = .keepAlways
        add(image)
    }

    @MainActor private func expect(_ label: String, id: String, in app: XCUIApplication) {
        let element = app.staticTexts[id]
        if element.exists, element.label == label {
            return
        }
        XCTAssertTrue(waitUntil(NSPredicate(format: "label == %@", label), on: element, timeout: 10))
    }
}
