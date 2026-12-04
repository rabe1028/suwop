import XCTest

final class OrganizationUITests: XCTestCase {
    @MainActor func testActualOrganizationNavigationAndRevocation() {
        navigationAndRevocation(large: false)
    }

    @MainActor func testAX3ActualOrganizationNavigationAndRevocation() {
        navigationAndRevocation(large: true)
    }

    @MainActor func testActualOpenReviewRevocationRejectsOldRaster() {
        openReviewRevocation(large: false)
    }

    @MainActor func testAX3ActualOpenReviewRevocationRejectsOldRaster() {
        openReviewRevocation(large: true)
    }

    @MainActor private func openReviewRevocation(large: Bool) {
        let app = XCUIApplication()
        app.launchArguments = ["--organization-fixture", "--revoke-on-preview", "--start-at-organization-browser"]
            + (large ? ["--large-text"] : [])
        app.launch()
        XCTAssertTrue(app.navigationBars["見つける"].waitUntilPresent(timeout: 30))
        XCTAssertEqual(app.staticTexts["fixtureNativeContentSize"].label, large ? "AX3" : "large")
        let group = app.buttons.matching(NSPredicate(format: "identifier BEGINSWITH %@", "organizationPlace-"))
            .firstMatch
        tapVisible(group, in: app)
        XCTAssertTrue(app.collectionViews["organizationMembers"].waitUntilPresent(timeout: 10))
        reach(app.buttons["organizationMember-a"], in: app)
        tapVisible(app.buttons["organizationMember-a"], in: app)
        XCTAssertTrue(app.staticTexts["このコピーを表示できません"].waitUntilPresent(timeout: 15))
        XCTAssertFalse(app.images["photoPreview"].exists, "A revoked raster cannot fall back to another physical copy")
        attach(app, name: "organization-open-review-revoked-\(large ? "AX3" : "normal")")
        app.terminate()
    }

    @MainActor func testActualPeopleReadFailureHiddenExclusionAndPendingLeave() {
        peopleFlow(large: false)
    }

    @MainActor func testAX3ActualPeopleReadFailureHiddenExclusionAndPendingLeave() {
        peopleFlow(large: true)
    }

    @MainActor private func peopleFlow(large: Bool) {
        let app = XCUIApplication()
        app.launchArguments = ["--organization-people-fixture"]
            + (large ? ["--large-text", "--start-at-organization-browser"] : [])
        app.launch()
        // The AX3 navigation case and the reopen below both exercise the real entry.
        if large {
            XCTAssertTrue(app.navigationBars["見つける"].waitUntilPresent(timeout: 30))
        } else {
            XCTAssertTrue(app.buttons["photo-11111111-1111-4111-8111-111111111111"].waitUntilPresent(timeout: 30))
            app.tabBars.buttons["コレクション"].tap()
            openOrganizationBrowser(in: app)
        }
        XCTAssertEqual(app.staticTexts["fixtureNativeContentSize"].label, large ? "AX3" : "large")
        let load = app.buttons["organizationLoadPeople"]
        XCTAssertTrue(load.waitUntilPresent(timeout: 10))
        XCTAssertEqual(
            app.staticTexts["fixturePeopleReads"].label,
            "0",
            "Opening organization cannot implicitly read server people"
        )
        enabledTap(load, in: app)
        let person = app.buttons["organizationPerson-22222222-2222-4222-8222-222222222222"]
        XCTAssertTrue(person.waitUntilPresent(timeout: 15))
        XCTAssertFalse(app.staticTexts.matching(NSPredicate(format: "label CONTAINS %@", "HIDDEN SERVER PERSON"))
            .firstMatch.exists)
        XCTAssertFalse(app.staticTexts.matching(NSPredicate(format: "label CONTAINS %@", "PROTECTED ONLY PERSON"))
            .firstMatch.exists)
        revealForCapture(person, in: app)
        attach(app, name: "organization-people-success-\(large ? "AX3" : "normal")")
        tapVisible(person, in: app)
        let member = app.buttons["organizationMember-11111111-1111-4111-8111-111111111111"]
        reach(member, in: app)
        tapVisible(member, in: app)
        let closeReview = app.buttons["写真を閉じる"]
        XCTAssertTrue(closeReview.waitUntilPresent(timeout: 10))
        XCTAssertFalse(app.buttons["previewSource"].exists)
        guard dismissReview(closeReview, in: app) else { return }
        let memberBack = app.navigationBars.buttons.matching(
            NSPredicate(format: "identifier == %@ AND label == %@", "BackButton", "見つける")
        ).firstMatch
        guard tapWhenReady(memberBack, in: app, name: "People member-list back button") else { return }
        guard member.waitUntilAbsent(timeout: 10) else {
            failTransition("The People member list did not return to the browser", in: app)
            return
        }

        guard fixtureAction("fixturePeopleFailure", in: app) else { return }
        enabledTap(load, in: app)
        XCTAssertTrue(app.staticTexts["organizationPeopleError"].waitUntilPresent(timeout: 15))
        XCTAssertFalse(person.exists)
        revealForCapture(app.staticTexts["organizationPeopleError"], in: app)
        attach(app, name: "organization-people-error-\(large ? "AX3" : "normal")")
        guard rejectHeldPeopleReply(load: load, person: person, in: app) else { return }
        let reads = app.staticTexts["fixturePeopleReads"]
        attach(app, name: "organization-people-old-reply-rejected-\(large ? "AX3" : "normal")")
        guard readPeopleAfterReopening(load, reads: reads, in: app) else { return }
        guard person.waitUntilPresent(timeout: 15) else {
            failTransition("The new People read did not display the expected person", in: app)
            return
        }
        tapVisible(person, in: app)
        XCTAssertTrue(member.waitUntilPresent(timeout: 10))
        guard fixtureAction("fixturePeopleRevoke", in: app) else { return }
        XCTAssertTrue(app.staticTexts["このグループを表示できません"].waitUntilPresent(timeout: 15))
        XCTAssertFalse(app.staticTexts["GENERATED VISIBLE PERSON"].exists)
        XCTAssertFalse(member.exists)
        attach(app, name: "organization-people-revoked-\(large ? "AX3" : "normal")")
        XCTAssertEqual(reads.label, "4", "Reopening requires exactly one new People read")
        app.terminate()
    }

    @MainActor private func rejectHeldPeopleReply(
        load: XCUIElement, person: XCUIElement, in app: XCUIApplication
    ) -> Bool {
        guard fixtureAction("fixturePeopleHold", in: app) else { return false }
        reach(load, in: app)
        enabledTap(load, in: app)
        let pageState = app.staticTexts["fixturePeoplePage"]
        guard waitUntilUI(timeout: 10, condition: { pageState.exists && pageState.label == "held" }) else {
            failTransition("The People request did not enter the held state", in: app)
            return false
        }
        app.navigationBars.buttons.firstMatch.tap()
        XCTAssertTrue(app.navigationBars["見つける"].waitUntilAbsent(timeout: 10))
        openOrganizationBrowser(in: app)
        XCTAssertTrue(load.waitUntilPresent(timeout: 10))
        XCTAssertFalse(person.exists)
        guard fixtureAction("fixturePeopleRelease", in: app) else { return false }
        guard waitUntilUI(timeout: 10, condition: { load.exists && load.isEnabled }) else {
            failTransition("People Load did not become enabled after the held reply", in: app)
            return false
        }
        XCTAssertFalse(person.exists, "A held reply from the closed screen must not reinstall names after reopening")
        XCTAssertEqual(app.staticTexts["fixturePeopleReads"].label, "3")
        return true
    }

    @MainActor private func enabledTap(_ element: XCUIElement, in app: XCUIApplication) {
        guard waitUntilUI(timeout: 10, condition: { element.exists && element.isEnabled }) else {
            failTransition("People Load did not become enabled", in: app)
            return
        }
        tapVisible(element, in: app)
    }

    @MainActor private func dismissReview(_ close: XCUIElement, in app: XCUIApplication) -> Bool {
        // A toolbar tap can be swallowed while the sheet is settling. Repeat only
        // dismissal of the same review, and require it to be gone before navigating.
        for _ in 0 ..< 2 {
            if !close.exists {
                return true
            }
            guard tapWhenReady(close, in: app, name: "PhotoViewer close button") else { return false }
            if close.waitUntilAbsent(timeout: 3) {
                return true
            }
        }
        failTransition("PhotoViewer did not dismiss after tapping close", in: app)
        return false
    }

    @MainActor private func tapWhenReady(_ element: XCUIElement, in app: XCUIApplication, name: String) -> Bool {
        guard element.waitUntilReady(timeout: 10) else {
            failTransition("\(name) did not become hittable", in: app)
            return false
        }
        element.tap()
        return true
    }

    @MainActor private func failTransition(_ message: String, in app: XCUIApplication) {
        attach(app, name: "organization-blocked-transition")
        let hierarchy = XCTAttachment(string: app.debugDescription)
        hierarchy.name = "organization-blocked-transition-hierarchy"
        hierarchy.lifetime = .keepAlways
        add(hierarchy)
        XCTFail(message)
    }

    @MainActor private func fixtureAction(_ identifier: String, in app: XCUIApplication) -> Bool {
        guard tapWhenReady(
            app.buttons["organizationFixtureActions"], in: app, name: "Organization fixture menu"
        ) else { return false }
        return tapWhenReady(app.buttons[identifier], in: app, name: identifier)
    }

    @MainActor private func navigationAndRevocation(large: Bool) {
        let app = XCUIApplication()
        app.launchArguments = ["--organization-fixture", "--organization-merged"] + (large ? ["--large-text"] : [])
        app.launch()
        defer { app.terminate() }
        XCTAssertTrue(app.buttons["photo-a"].waitUntilPresent(timeout: 30))
        XCTAssertEqual(app.staticTexts["fixtureNativeContentSize"].label, large ? "AX3" : "large")
        app.tabBars.buttons["コレクション"].tap()
        reach(app.buttons["organizationCollection"], in: app)
        attach(app, name: "organization-collections-entry-\(large ? "AX3" : "normal")")
        openOrganizationBrowser(in: app)
        let routes = ["organizationPlace-", "organizationRecollection-", "organizationDuplicate-"]
        for (index, route) in routes.enumerated() {
            let group = app.buttons.matching(NSPredicate(format: "identifier BEGINSWITH %@", route)).firstMatch
            tapVisible(group, in: app)
            let member = app.buttons["organizationMember-a"]
            XCTAssertTrue(
                app.collectionViews["organizationMembers"].waitUntilPresent(timeout: 10),
                "Group tap must open its physical member list"
            )
            if route == "organizationPlace-" {
                let map = app.descendants(matching: .any)["organizationPlaceMap"].firstMatch
                XCTAssertTrue(map.waitUntilPresent(timeout: 10))
                XCTAssertTrue(map.label.contains("35.12"))
                XCTAssertTrue(map.label.contains("139.12"))
                attach(app, name: "organization-place-map-\(large ? "AX3" : "normal")")
            }
            reach(member, in: app)
            attach(app, name: "\(route)\(large ? "AX3" : "normal")-members")
            tapVisible(member, in: app)
            let closeReview = app.buttons["写真を閉じる"]
            XCTAssertTrue(closeReview.waitUntilPresent(timeout: 10))
            XCTAssertFalse(app.buttons["previewSource"].exists, "Review cannot switch to a different physical source")
            XCTAssertFalse(app.buttons["写真の保存先と情報"].exists, "Review must not expose mutation-capable info")
            attach(app, name: "\(route)\(large ? "AX3" : "normal")-review")
            guard dismissReview(closeReview, in: app) else { return }
            XCTAssertTrue(member.waitUntilPresent(timeout: 10))
            guard fixtureAction("fixtureRevoke", in: app) else { return }
            XCTAssertTrue(app.staticTexts["このグループを表示できません"].waitUntilPresent(timeout: 10))
            XCTAssertFalse(app.descendants(matching: .any)["organizationPlaceMap"].firstMatch.exists)
            XCTAssertFalse(app.buttons["organizationMember-a"].exists)
            XCTAssertFalse(app.staticTexts.matching(NSPredicate(format: "label CONTAINS %@", "ALPHA-PRIVATE"))
                .firstMatch.exists)
            XCTAssertFalse(app.navigationBars.staticTexts.matching(NSPredicate(format: "label CONTAINS %@", "緯度"))
                .firstMatch.exists)
            attach(app, name: "\(route)\(large ? "AX3" : "normal")-revoked")
            if index + 1 < routes.count, !restoreOrganizationBrowser(in: app) {
                return
            }
        }
    }

    @MainActor private func restoreOrganizationBrowser(in app: XCUIApplication) -> Bool {
        let list = app.collectionViews["organizationMembers"]
        let back = app.navigationBars.buttons.matching(
            NSPredicate(format: "identifier == %@ AND label == %@", "BackButton", "見つける")
        ).firstMatch
        guard tapWhenReady(back, in: app, name: "Organization browser back button") else { return false }
        guard list.waitUntilAbsent(timeout: 10) else {
            failTransition("The Organization member list did not return to the browser", in: app)
            return false
        }
        guard waitForOrganizationReady(in: app), fixtureAction("fixtureMerge", in: app) else { return false }
        return waitForOrganizationReady(in: app)
    }

    @MainActor private func waitForOrganizationReady(in app: XCUIApplication) -> Bool {
        let status = app.staticTexts["fixtureStatus"]
        guard waitUntilUI(timeout: 10, condition: { status.exists && status.label == "ready" }) else {
            failTransition("The Organization fixture did not finish refreshing", in: app)
            return false
        }
        return true
    }

    @MainActor private func reachableArea(_ element: XCUIElement, in app: XCUIApplication) -> CGRect {
        let appFrame = app.frame
        let upperEdge = app.navigationBars.firstMatch.frame.maxY + 8
        let lowerEdge = app.tabBars.firstMatch.frame.minY - 8
        let viewport = reachableViewport(in: app, appFrame: appFrame, upperEdge: upperEdge, lowerEdge: lowerEdge)
        return element.frame.intersection(viewport)
    }

    @MainActor private func reachableViewport(
        in app: XCUIApplication, appFrame: CGRect, upperEdge: CGFloat, lowerEdge: CGFloat
    ) -> CGRect {
        let list = app.collectionViews.firstMatch
        var viewport = list.exists ? list.frame.intersection(appFrame) : appFrame
        let bottom = min(viewport.maxY, lowerEdge)
        viewport.origin.y = max(viewport.minY, upperEdge)
        viewport.size.height = max(0, bottom - viewport.minY)
        return viewport.insetBy(dx: 8, dy: 0)
    }

    @MainActor private func reach(_ element: XCUIElement, in app: XCUIApplication) {
        for _ in 0 ..< 24 {
            let appFrame = app.frame
            let upperEdge = app.navigationBars.firstMatch.frame.maxY + 8
            let lowerEdge = app.tabBars.firstMatch.frame.minY - 8
            let targetExists = element.exists
            let target = targetExists ? element.frame : .zero
            let visible = targetExists ? target.intersection(reachableViewport(
                in: app, appFrame: appFrame, upperEdge: upperEdge, lowerEdge: lowerEdge
            )) : .zero
            if visible.width >= 24, visible.height >= 24, element.isHittable {
                return
            }
            let movingUp = target.isEmpty || target.maxY > lowerEdge
            let missing = movingUp ? target.minY - lowerEdge + 32 : upperEdge - target.maxY + 32
            // Search farther while the lazy row has no frame. Once it has a frame,
            // use its distance from the visible area to position it precisely.
            let distance = target.isEmpty ? 120 : min(max(24, missing), 120)
            let startY = movingUp ? lowerEdge - 24 : upperEdge + 24
            let origin = app.coordinate(withNormalizedOffset: .zero)
            origin.withOffset(CGVector(dx: appFrame.width / 2, dy: startY - appFrame.minY)).press(
                forDuration: 0.1,
                thenDragTo: origin.withOffset(CGVector(
                    dx: appFrame.width / 2,
                    dy: startY + (movingUp ? -distance : distance) - appFrame.minY
                ))
            )
        }
        let diagnostic = XCTAttachment(string: "target=\(element.frame) visible=\(reachableArea(element, in: app))"
            + " list=\(app.collectionViews.firstMatch.frame) app=\(app.frame)"
            + " navigation=\(app.navigationBars.firstMatch.frame) tabs=\(app.tabBars.firstMatch.frame)")
        diagnostic.lifetime = .keepAlways
        add(diagnostic)
        attach(app, name: "organization-unreachable-control")
        XCTFail("Organization control has no reachable visible area")
    }

    /// A tap during the first AX3 layout pass can be absorbed, so only the navigation tap is repeated.
    @MainActor private func openOrganizationBrowser(in app: XCUIApplication) {
        let entry = app.buttons["organizationCollection"]
        let collections = app.navigationBars["コレクション"]
        let browser = app.navigationBars["見つける"]
        for _ in 0 ..< 2 where !browser.exists && collections.exists {
            tapVisible(entry, in: app)
            _ = browser.waitUntilPresent(timeout: 5)
        }
        XCTAssertTrue(browser.exists, "Collections entry must open the organization browser")
    }

    @MainActor private func tapVisible(_ element: XCUIElement, in app: XCUIApplication) {
        reach(element, in: app)
        let visible = reachableArea(element, in: app)
        guard visible.width >= 24, visible.height >= 24, element.isHittable else {
            attach(app, name: "organization-control-moved-before-tap")
            XCTFail("Organization control lost its reachable visible area before tapping")
            return
        }
        let appFrame = app.frame
        let origin = app.coordinate(withNormalizedOffset: .zero)
        origin.withOffset(CGVector(
            dx: visible.midX - appFrame.minX, dy: visible.midY - appFrame.minY
        )).tap()
    }

    @MainActor private func attach(_ app: XCUIApplication, name: String) {
        let attachment = XCTAttachment(screenshot: app.screenshot())
        attachment.name = name
        attachment.lifetime = .keepAlways
        add(attachment)
    }
}

extension OrganizationUITests {
    @MainActor private func readPeopleAfterReopening(
        _ load: XCUIElement, reads: XCUIElement, in app: XCUIApplication
    ) -> Bool {
        reach(load, in: app)
        guard load.waitUntilReady(timeout: 10) else {
            failTransition("The People Load button did not become ready after reopening", in: app)
            return false
        }
        guard reads.label == "3" else {
            failTransition("Reopening started a People read before the Load action", in: app)
            return false
        }
        load.tap()
        // The first tap after reopening can be swallowed. Repeat this read-only action
        // only while the fixture shows no new request and the same button is ready.
        let observedRead = waitUntilUI(timeout: 3, condition: { reads.label != "3" })
        if !observedRead, load.waitUntilReady(timeout: 10), reads.label == "3" {
            load.tap()
            _ = waitUntilUI(timeout: 3, condition: { reads.label != "3" })
        }
        guard reads.label == "4" else {
            failTransition("Reopening did not accept exactly one new People read", in: app)
            return false
        }
        return true
    }
}

private extension OrganizationUITests {
    @MainActor func revealForCapture(_ element: XCUIElement, in app: XCUIApplication) {
        XCTAssertTrue(element.waitUntilPresent(timeout: 10))
        for _ in 0 ..< 12 {
            let upperEdge = app.navigationBars.firstMatch.frame.maxY + 8
            let lowerEdge = app.tabBars.firstMatch.frame.minY - 8
            let target = element.frame
            if target.minY >= upperEdge && target.maxY <= lowerEdge && element.isHittable {
                return
            }
            let movingUp = target.maxY > lowerEdge
            let missing = movingUp ? target.maxY - lowerEdge : upperEdge - target.minY
            let distance = min(max(24, missing), 120)
            let startY = movingUp ? lowerEdge - 24 : upperEdge + 24
            let endY = startY + (movingUp ? -distance : distance)
            let appTop = app.frame.minY
            let origin = app.coordinate(withNormalizedOffset: CGVector(dx: 0.5, dy: 0))
            origin.withOffset(CGVector(dx: 0, dy: startY - appTop)).press(
                forDuration: 0.1,
                thenDragTo: origin.withOffset(CGVector(dx: 0, dy: endY - appTop)),
                withVelocity: .slow,
                thenHoldForDuration: 0.2
            )
        }
        XCTAssertGreaterThanOrEqual(element.frame.minY, app.navigationBars.firstMatch.frame.maxY + 8)
        XCTAssertLessThanOrEqual(element.frame.maxY, app.tabBars.firstMatch.frame.minY - 8)
        XCTAssertTrue(element.isHittable)
    }
}
