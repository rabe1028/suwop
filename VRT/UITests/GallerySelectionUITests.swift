import XCTest

final class GallerySelectionUITests: XCTestCase {
    @MainActor func testActualGallerySelectionAcrossCatalogTransitions() {
        selectionTransitions(large: false)
    }

    @MainActor func testAX3ActualGallerySelectionAcrossCatalogTransitions() {
        selectionTransitions(large: true)
    }

    @MainActor private func selectionTransitions(large: Bool) {
        let app = XCUIApplication()
        app.launchArguments = ["--organization-fixture"] + (large ? ["--large-text"] : [])
        app.launch()
        defer { app.terminate() }
        let first = app.buttons["photo-a"]
        let second = app.buttons["photo-b"]
        assertPresence(first, timeout: 30)
        XCTAssertEqual(app.staticTexts["fixtureNativeContentSize"].label, large ? "AX3" : "large")
        app.buttons["selectPhotos"].tap()
        first.tap()
        count(1, in: app)
        selected(first, true)

        guard fixtureAction("fixtureMerge", in: app) else { return }
        assertPresence(second, expected: false)
        count(0, in: app)
        selected(first, false)
        guard fixtureAction("fixtureSplit", in: app) else { return }
        assertPresence(second)
        count(0, in: app)
        selected(first, false)
        selected(second, false)

        first.tap()
        count(1, in: app)
        favorite(in: app, expected: "a")
        // A view filter and row reordering must not enlarge or discard physical selection.
        app.buttons["galleryFilter"].tap()
        app.buttons["お気に入り"].firstMatch.tap()
        assertPresence(second, expected: false)
        count(1, in: app)
        selected(first, true)
        app.buttons["galleryFilter"].tap()
        app.buttons["すべて"].firstMatch.tap()
        assertPresence(second)
        app.buttons["galleryOptions"].tap()
        app.buttons["名前順"].tap()
        count(1, in: app)
        selected(first, true)
        selected(second, false)
        favorite(in: app, expected: "a")

        guard fixtureAction("fixtureMerge", in: app) else { return }
        assertPresence(second, expected: false)
        count(0, in: app)
        first.tap() // An explicit action may select every current physical member.
        count(1, in: app)
        favorite(in: app, expected: "a,b")
        guard fixtureAction("fixtureSplit", in: app) else { return }
        assertPresence(second)
        count(2, in: app)
        selected(first, true)
        selected(second, true)
        guard fixtureAction("fixtureRevoke", in: app) else { return }
        assertPresence(first, expected: false)
        count(0, in: app)
        guard fixtureAction("fixtureRestore", in: app) else { return }
        assertPresence(first)
        selected(first, false)
        selected(second, false)
        count(0, in: app)
        let evidence = XCTAttachment(screenshot: app.screenshot())
        evidence.name = "gallery-selection-\(large ? "AX3" : "normal")-revoked-and-restored"
        evidence.lifetime = .keepAlways
        add(evidence)
    }

    @MainActor private func fixtureAction(_ identifier: String, in app: XCUIApplication) -> Bool {
        let menu = app.buttons["organizationFixtureActions"]
        let button = app.buttons[identifier]
        guard menu.waitUntilReady(timeout: 10) else {
            XCTFail("The organization fixture menu did not become hittable")
            return false
        }
        menu.tap()
        var previousFrame: CGRect?
        let ready = waitUntilUI(timeout: 10) {
            guard button.exists, button.isEnabled, button.isHittable else {
                previousFrame = nil
                return false
            }
            let frame = button.frame
            defer { previousFrame = frame }
            return !frame.isEmpty && previousFrame == frame
        }
        guard ready else {
            XCTFail("The organization fixture action \(identifier) did not settle")
            return false
        }
        button.tap()
        guard button.waitUntilAbsent(timeout: 10) else {
            XCTFail("The organization fixture menu did not dismiss after tapping \(identifier)")
            return false
        }
        return true
    }

    @MainActor private func assertPresence(
        _ element: XCUIElement,
        expected: Bool = true,
        timeout: TimeInterval = 10,
        file: StaticString = #filePath,
        line: UInt = #line
    ) {
        let deadline = ProcessInfo.processInfo.systemUptime + timeout
        repeat {
            if element.exists == expected {
                return
            }
            let remaining = deadline - ProcessInfo.processInfo.systemUptime
            if remaining <= 0 {
                break
            }
            Thread.sleep(forTimeInterval: min(0.1, remaining))
        } while true
        XCTFail("Expected \(element) existence to be \(expected)", file: file, line: line)
    }

    @MainActor private func count(_ expected: Int, in app: XCUIApplication) {
        let label = app.staticTexts["gallerySelectionCount"]
        let predicate = NSPredicate(format: "label == %@", "\(expected) 件を選択")
        expectation(for: predicate, evaluatedWith: label)
        waitForExpectations(timeout: 10)
    }

    @MainActor private func selected(_ element: XCUIElement, _ expected: Bool) {
        expectation(for: NSPredicate(format: "selected == %@", NSNumber(value: expected)), evaluatedWith: element)
        waitForExpectations(timeout: 10)
    }

    @MainActor private func favorite(in app: XCUIApplication, expected: String) {
        let writes = app.staticTexts["fixtureFavoriteWrites"]
        let before = writes.label
        app.buttons["選択した写真の操作"].tap()
        app.buttons["お気に入りに追加"].tap()
        expectation(for: NSPredicate(format: "label != %@", before), evaluatedWith: writes)
        waitForExpectations(timeout: 10)
        expectation(
            for: NSPredicate(format: "label == %@", expected),
            evaluatedWith: app.staticTexts["fixtureFavoriteKeys"]
        )
        waitForExpectations(timeout: 10)
    }
}
