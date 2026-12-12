import XCTest

/// Rendered component behavior with immutable synthetic Rust-shaped projections.
/// Actual LibraryModel/Rust/provider integration remains a separate acceptance run.
final class LivePlacementHistoryUITests: XCTestCase {
    @MainActor func testOutsidePINCanExplicitlyStopRead() {
        let app = XCUIApplication()
        app.launch(fixture: ["--live-placement-history-fixture", "--outside-pin", "--hold-read"])
        let discover = app.buttons["discoverOrdinaryLive"]
        XCTAssertTrue(discover.waitUntilPresent(timeout: 10))
        guard discoverCurrentAccount(app, expected: "READ PENDING") else { return }
        let stop = app.buttons["cancelOrdinaryLiveRead"]
        XCTAssertTrue(stop.waitUntilPresent(timeout: 5))
        reveal(stop, app: app)
        XCTAssertTrue(stop.isEnabled)
        XCTAssertTrue(app.staticTexts["ordinaryLiveReadPhase"].exists)
        stop.tap()
        XCTAssertEqual(app.staticTexts["liveHistorySyntheticAction"].label, "STOP synthetic-discovery")
        XCTAssertFalse(app.buttons["playOrdinaryLive-fresh-parent"].exists)
        XCTAssertFalse(stop.exists)
        XCTAssertFalse(app.staticTexts["liveHistoricalOutcome-synthetic-history-0"].exists)
    }

    @MainActor func testAX3HistoryAndOrdinaryActionsRemainReachable() {
        let app = XCUIApplication()
        app.launch(fixture: ["--live-placement-history-fixture", "--large-text"])
        let action = app.staticTexts["liveHistorySyntheticAction"]
        XCTAssertTrue(action.waitUntilPresent(timeout: 10))
        let discover = app.buttons["discoverOrdinaryLive"]
        reveal(discover, app: app)
        XCTAssertFalse(app.buttons["playOrdinaryLive-fresh-parent"].exists)
        guard discoverCurrentAccount(app, expected: "DISCOVERED CURRENT ACCOUNT") else { return }
        let refresh = app.buttons["refreshOrdinaryLive-fresh-parent"]
        let play = app.buttons["playOrdinaryLive-fresh-parent"]
        reveal(refresh, app: app)
        XCTAssertTrue(play.isEnabled)
        refresh.tap()
        XCTAssertEqual(action.label, "REFRESHED")
        reveal(play, app: app)
        XCTAssertTrue(play.isEnabled)
        play.tap()
        XCTAssertEqual(action.label, "PLAY fresh-parent")
        let cleanup = app.buttons["cleanupOrdinaryLive-fresh-parent"]
        reveal(cleanup, app: app)
        cleanup.tap()
        XCTAssertEqual(action.label, "CLEANUP synthetic-read")
        XCTAssertFalse(play.exists)
        let historical = app.staticTexts["liveHistoricalOutcome-synthetic-history-0"]
        reveal(historical, app: app)
        XCTAssertTrue(historical.label.contains("結果不明"))
        XCTAssertFalse(app.switches["selectLiveKeep-synthetic-history-unknown-step"].exists)
        let selected = app.switches["selectLiveKeep-synthetic-history-selected-motion"]
        reveal(selected, app: app)
        turnOn(selected, app: app)
        let keep = app.buttons["keepLivePlacement-synthetic-history"]
        reveal(keep, app: app)
        XCTAssertTrue(keep.isEnabled)
        keep.tap()
        XCTAssertEqual(action.label, "KEEP selected-motion")
        let newIntent = app.buttons["newLivePlacementIntent-synthetic-history"]
        reveal(newIntent, app: app)
        XCTAssertFalse(newIntent.isEnabled)
        let inspect = app.buttons["inspectLivePlacement-synthetic-history"]
        reveal(inspect, app: app, upward: false)
        inspect.tap()
        XCTAssertEqual(action.label, "INSPECTED")
        let current = app.staticTexts["liveCurrentObservation-synthetic-history-0"]
        reveal(current, app: app, upward: false)
        XCTAssertTrue(current.label.contains("現在はロック"))
        XCTAssertTrue(historical.label.contains("結果不明"), "A current observation must never rewrite the old outcome")
        let screenshot = XCTAttachment(screenshot: app.screenshot())
        screenshot.name = "live-history-AX3"
        screenshot.lifetime = .keepAlways
        add(screenshot)
    }

    @MainActor private func discoverCurrentAccount(_ app: XCUIApplication, expected: String) -> Bool {
        let button = app.buttons["discoverOrdinaryLive"]
        let action = app.staticTexts["liveHistorySyntheticAction"]
        var previous = CGRect.zero
        let stable = waitUntilUI(timeout: 5) {
            guard button.exists, button.isEnabled, button.isHittable,
                  button.label == "読み取れる Live Photo を確認"
            else {
                previous = .zero
                return false
            }
            let frame = button.frame
            let viewport = app.collectionViews.firstMatch.frame.intersection(app.frame)
            guard !frame.isEmpty, viewport.contains(frame), frame.maxY < action.frame.minY else {
                previous = .zero
                return false
            }
            defer { previous = frame }
            return frame == previous
        }
        guard stable else {
            discoveryFailure(app, button: button, name: "live-discovery-unstable-button")
            return false
        }
        let target = button.frame
        app.coordinate(withNormalizedOffset: .zero).withOffset(CGVector(
            dx: target.midX - app.frame.minX, dy: target.midY - app.frame.minY
        )).tap()
        guard waitUntil(NSPredicate(format: "label == %@", expected), on: action, timeout: 5) else {
            discoveryFailure(app, button: button, name: "live-discovery-unacknowledged")
            return false
        }
        return true
    }

    @MainActor private func discoveryFailure(_ app: XCUIApplication, button: XCUIElement, name: String) {
        let geometry = XCTAttachment(string: "button=\(button.frame) list=\(app.collectionViews.firstMatch.frame)"
            + " app=\(app.frame)\n" + app.debugDescription)
        geometry.name = name + "-geometry-and-hierarchy"
        geometry.lifetime = .keepAlways
        add(geometry)
        let image = XCTAttachment(screenshot: app.screenshot())
        image.name = name
        image.lifetime = .keepAlways
        add(image)
        XCTFail("Live discovery must have a stable visible button and acknowledge its single tap")
    }

    /// Same as EditCopyUITests: the switch is the trailing control; the row's center is its label.
    @MainActor private func turnOn(_ element: XCUIElement, app: XCUIApplication) {
        let inset = app.staticTexts["liveHistorySyntheticAction"]
        // Not isHittable alone: it holds while the row's top shows, and the tap below lands on the row's
        // middle, where the fixture's bottom inset takes it.
        if element.frame.maxY > inset.frame.minY - 24 {
            scroll(app, by: inset.frame.minY - 24 - element.frame.maxY)
        }
        XCTAssertLessThan(element.frame.maxY, inset.frame.minY)
        for _ in 0 ..< 2 {
            if String(describing: element.value ?? "") == "1" {
                return
            }
            element.coordinate(withNormalizedOffset: CGVector(dx: 0.88, dy: 0.5)).tap()
            if waitUntil(NSPredicate(format: "value == %@", "1"), on: element, timeout: 5) {
                return
            }
        }
        XCTAssertEqual(String(describing: element.value ?? ""), "1")
    }

    @MainActor private func scroll(_ app: XCUIApplication, by distance: CGFloat) {
        let start = app.coordinate(withNormalizedOffset: CGVector(dx: 0.1, dy: 0.5))
        start.press(
            forDuration: 0.1,
            thenDragTo: start.withOffset(CGVector(dx: 0, dy: distance)),
            withVelocity: .slow,
            thenHoldForDuration: 0.5
        )
    }

    @MainActor private func reveal(_ element: XCUIElement, app: XCUIApplication, upward: Bool = true) {
        for _ in 0 ..< 30 {
            if element.isHittable {
                return
            }
            if upward {
                app.swipeUp()
            } else {
                app.swipeDown()
            }
        }
        XCTAssertTrue(element.isHittable)
    }
}
