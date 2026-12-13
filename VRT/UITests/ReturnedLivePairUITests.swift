import XCTest

final class ReturnedLivePairUITests: XCTestCase {
    @MainActor func testActualPINRevocationRemovesOpenDraft() {
        let app = XCUIApplication()
        app.launch(fixture: ["--returned-live-pair-fixture"])
        let open = app.buttons["returnedPairOpenPIN"]
        XCTAssertTrue(open.waitUntilPresent(timeout: 30))
        XCTAssertTrue(waitUntil(NSPredicate(format: "enabled == true"), on: open, timeout: 30))
        open.tap()
        let draft = app.buttons.matching(NSPredicate(format: "identifier BEGINSWITH %@", "newLivePlacementIntent-"))
            .matching(NSPredicate(format: "enabled == true")).firstMatch
        reveal(draft, in: app)
        draft.tap()
        let confirm = app.buttons["confirmLivePlacementDraft"]
        XCTAssertTrue(confirm.waitUntilPresent(timeout: 10))
        XCTAssertTrue(app.buttons["liveDraftDestination-0"].exists)
        capture(app, name: "returned-pair-live-session-draft")
        XCUIDevice.shared.press(.home)
        app.activate()
        XCTAssertTrue(confirm.waitUntilAbsent(timeout: 15))
        XCTAssertFalse(app.buttons["liveDraftDestination-0"].exists)
        XCTAssertFalse(
            app.staticTexts.matching(NSPredicate(format: "identifier BEGINSWITH %@", "liveHistoricalOutcome-"))
                .firstMatch.exists,
            "Revoked PIN history must not retain its rows"
        )
        app.buttons["closeImmichLocked"].tap()
        let effects = app.staticTexts["returnedPairEffects"]
        if effects.waitUntilPresent(timeout: 10) {
            XCTAssertTrue(effects.label.contains("prepares=2"), "Revoked draft must never issue a new prepare")
        } else {
            XCTFail("Actual session evidence disappeared after revoke")
        }
        let evidence = app.staticTexts["returnedPairRevokedEvidence"]
        XCTAssertEqual(evidence.label, "journal=2;pending=false;confirmations=2")
        capture(app, name: "returned-pair-draft-revoked")
    }

    @MainActor private func reveal(_ element: XCUIElement, in app: XCUIApplication) {
        for _ in 0 ..< 15 {
            if element.isHittable {
                return
            }
            app.swipeUp()
        }
        XCTAssertTrue(element.isHittable)
    }

    @MainActor private func capture(_ app: XCUIApplication, name: String) {
        let attachment = XCTAttachment(screenshot: app.screenshot())
        attachment.name = name + "-standard"
        attachment.lifetime = .keepAlways
        add(attachment)
    }
}
