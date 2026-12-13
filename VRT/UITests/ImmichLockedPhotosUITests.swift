import XCTest

final class ImmichLockedPhotosUITests: XCTestCase {
    private let email = "fixture@example.invalid"
    private let password = "C1-ONLY-SYNTHETIC-PASSWORD"
    private let pin = "135790"

    @MainActor func testBackgroundRelocksOpenedServerSessionAndDoesNotReuseItsRaster() {
        let app = launch()
        guard openFromGallery(app) else { return }
        submit(app)
        let preview = app.buttons["immichLockedPreview-33333333-3333-4333-8333-333333333333"]
        XCTAssertTrue(preview.existsOrWait(timeout: 10))
        preview.tap()
        XCTAssertTrue(app.images["immichLockedRaster"].existsOrWait(timeout: 10))
        XCUIDevice.shared.press(.home)
        app.activate()
        XCTAssertTrue(app.buttons["openImmichLocked"].existsOrWait(timeout: 10))
        assertPrivateContentAbsent(app)
        XCTAssertFalse(app.buttons["openImmichLocked"].isEnabled)
    }

    @MainActor func testWrongPINPublishesNoContentAndClearsAllSubmittedFields() {
        let app = launch()
        guard openFromGallery(app) else { return }
        submit(app, pin: "000000")
        XCTAssertTrue(app.staticTexts["ロックされた写真を確認できません。接続・パスワード認証・PIN を確認してください。"]
            .existsOrWait(timeout: 10))
        let login = app.buttons["openImmichLocked"]
        XCTAssertTrue(login.existsOrWait(timeout: 10))
        XCTAssertFalse(login.isEnabled)
        // Not a flow check: a snapshot reports no value for an empty field, only the live element does.
        XCTAssertEqual(app.textFields["immichLockedEmail"].value as? String, "メールアドレス")
        XCTAssertEqual(app.secureTextFields["immichLockedPassword"].value as? String, "パスワード")
        XCTAssertEqual(app.secureTextFields["immichLockedPIN"].value as? String, "Immich の PIN")
        assertPrivateContentAbsent(app)
        app.buttons["closeImmichLocked"].tap()
        expectLabel("writes=0", element: app.staticTexts["lockedFixtureWrites"])
        expectLabel("reads=0", element: app.staticTexts["lockedFixtureReads"])
    }

    @MainActor private func launch() -> XCUIApplication {
        let app = XCUIApplication()
        app.launch(fixture: ["--immich-locked-fixture"])
        return app
    }

    @MainActor private func openFromGallery(_ app: XCUIApplication) -> Bool {
        guard app.openRecord("immichLockedPhotosHistory") else { return false }
        let opened = app.textFields["immichLockedEmail"].existsOrWait(timeout: 10)
        XCTAssertTrue(opened)
        return opened
    }

    @MainActor private func submit(_ app: XCUIApplication, pin: String? = nil) {
        app.textFields["immichLockedEmail"].typeTextWhenFocused(email)
        app.secureTextFields["immichLockedPassword"].typeTextWhenFocused(password)
        app.secureTextFields["immichLockedPIN"].typeTextWhenFocused(pin ?? self.pin)
        let login = app.buttons["openImmichLocked"]
        for _ in 0 ..< 5 {
            if login.isHittable {
                break
            }
            app.swipeUp()
        }
        XCTAssertTrue(login.isEnabled)
        login.tap()
    }

    @MainActor private func assertPrivateContentAbsent(_ app: XCUIApplication) {
        XCTAssertEqual(app.staticTexts.matching(NSPredicate(format: "label CONTAINS %@", "PRIVATE-LOCKED")).count, 0)
        XCTAssertFalse(app.staticTexts["APP-PROTECTED-MUST-NOT-APPEAR.JPG"].exists)
        XCTAssertFalse(app.images["immichLockedRaster"].exists)
    }

    @MainActor private func expectLabel(_ value: String, element: XCUIElement) {
        XCTAssertTrue(waitUntil(NSPredicate(format: "label == %@", value), on: element, timeout: 10))
    }
}
