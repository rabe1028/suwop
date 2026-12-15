import XCTest

final class ImmichVisibilityStackUITests: XCTestCase {
    private let sourceID = "33333333-3333-4333-8333-333333333333"
    private let stackReason = "まとめられた写真の表示先変更には対応していません。"

    @MainActor func testLockedStackedPhotoDisablesBothDestinationsWithoutFurtherPINOrConfirmation() async throws {
        let app = launch()
        guard app.openRecord("immichLockedPhotosHistory") else { return }
        authenticate(app)
        let timeline = app.buttons["showImmichTimeline-\(sourceID)"]
        XCTAssertTrue(timeline.waitUntilPresent(timeout: 10))
        XCTAssertFalse(timeline.isEnabled)
        let archive = app.buttons["showImmichArchive-\(sourceID)"]
        XCTAssertTrue(archive.exists)
        XCTAssertFalse(archive.isEnabled)
        try await assertReason(in: app)
        XCTAssertFalse(app.buttons["confirmImmichVisibility"].exists)
        XCTAssertFalse(app.secureTextFields["immichLockedPIN"].exists)
        app.buttons["closeImmichLocked"].tap()
        expect("logins=1", id: "visibilityFixtureLogins", in: app)
        expect("pins=1", id: "visibilityFixturePINs", in: app)
        assertNoMutation(in: app)
    }

    @MainActor private func launch() -> XCUIApplication {
        let app = XCUIApplication()
        app.launch(fixture: ["--immich-visibility-fixture", "--stacked-source", "--initially-locked"])
        return app
    }

    @MainActor private func authenticate(_ app: XCUIApplication) {
        app.textFields["immichLockedEmail"].typeTextWhenFocused("fixture@example.invalid")
        app.secureTextFields["immichLockedPassword"].typeTextWhenFocused("C1-ONLY-SYNTHETIC-PASSWORD")
        app.secureTextFields["immichLockedPIN"].typeTextWhenFocused("135790")
        let submit = app.buttons["openImmichLocked"]
        for _ in 0 ..< 5 {
            if submit.isHittable {
                break
            }
            app.swipeUp()
        }
        XCTAssertTrue(submit.isEnabled)
        submit.tap()
    }

    @MainActor private func assertReason(in app: XCUIApplication) async throws {
        let matches = app.descendants(matching: .any).matching(NSPredicate(format: "label == %@", stackReason))
        let deadline = ContinuousClock.now.advanced(by: .seconds(5))
        var visible: XCUIElement?
        repeat {
            visible = matches.allElementsBoundByIndex.first {
                $0.exists && !$0.frame.isEmpty && app.frame.intersects($0.frame)
            }
            if visible != nil {
                break
            }
            try await Task.sleep(for: .milliseconds(50))
        } while ContinuousClock.now < deadline
        guard let reason = visible else {
            let attachment = XCTAttachment(screenshot: app.screenshot())
            attachment.name = "Stack-explanation-no-visible-AX-element"
            attachment.lifetime = .keepAlways
            add(attachment)
            XCTFail("The exact explanation must have a visible nonempty frame: " + app.debugDescription)
            return
        }
        XCTAssertTrue(reason.exists)
        XCTAssertFalse(reason.frame.isEmpty)
        XCTAssertTrue(app.frame.intersects(reason.frame))
    }

    @MainActor private func assertNoMutation(in app: XCUIApplication) {
        expect("confirmations=0", id: "visibilityFixtureConfirmations", in: app)
        expect("writes=0", id: "visibilityFixtureWrites", in: app)
        expect("attempts=0", id: "visibilityFixtureAttempts", in: app)
    }

    @MainActor private func expect(_ value: String, id: String, in app: XCUIApplication) {
        XCTAssertTrue(waitUntil(NSPredicate(format: "label == %@", value), on: app.staticTexts[id], timeout: 10))
    }
}
