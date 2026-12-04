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
        app.launchArguments = ["--organization-fixture", "--gallery-selection-transitions"]
            + (large ? ["--large-text"] : [])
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

        guard advanceInventory(in: app, expecting: "1:merged") else { return }
        assertPresence(second, expected: false)
        count(0, in: app)
        selected(first, false)
        guard advanceInventory(in: app, expecting: "2:split") else { return }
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

        guard advanceInventory(in: app, expecting: "3:merged") else { return }
        assertPresence(second, expected: false)
        count(0, in: app)
        first.tap() // An explicit action may select every current physical member.
        count(1, in: app)
        favorite(in: app, expected: "a,b")
        guard advanceInventory(in: app, expecting: "4:split") else { return }
        assertPresence(second)
        count(2, in: app)
        selected(first, true)
        selected(second, true)
        guard advanceInventory(in: app, expecting: "5:revoked") else { return }
        assertPresence(first, expected: false)
        count(0, in: app)
        // With access restored, Refresh requests a preview before the full catalog.
        guard advanceInventory(in: app, expecting: "6:separate", previews: 1) else { return }
        assertPresence(first)
        selected(first, false)
        selected(second, false)
        count(0, in: app)
        let evidence = XCTAttachment(screenshot: app.screenshot())
        evidence.name = "gallery-selection-\(large ? "AX3" : "normal")-revoked-and-restored"
        evidence.lifetime = .keepAlways
        add(evidence)
    }

    @MainActor private func advanceInventory(
        in app: XCUIApplication,
        expecting receipt: String,
        previews: Int = 0
    ) -> Bool {
        let expected = "\(receipt):full=1:preview=\(previews)"
        let button = app.buttons["fixtureAdvanceSelectionInventory"]
        guard button.waitUntilReady(timeout: 10) else {
            XCTFail("The Gallery selection fixture could not start transition \(receipt)")
            return false
        }
        button.tap()
        let witness = app.staticTexts["fixtureNativeContentSize"]
        var received: String?
        let finished = waitUntilUI(timeout: 10) {
            received = witness.value as? String
            return received == expected || received?.hasPrefix("failed:") == true
        }
        guard finished, received == expected else {
            XCTFail("Expected Gallery selection fixture receipt \(expected), got \(received ?? "none")")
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
        XCTAssertTrue(waitUntilUI(timeout: 10) { label.exists && label.label == "\(expected) 件を選択" })
    }

    @MainActor private func selected(_ element: XCUIElement, _ expected: Bool) {
        XCTAssertTrue(waitUntilUI(timeout: 10) { element.exists && element.isSelected == expected })
    }

    @MainActor private func favorite(in app: XCUIApplication, expected: String) {
        let writes = app.staticTexts["fixtureFavoriteWrites"]
        let before = writes.label
        app.buttons["選択した写真の操作"].tap()
        app.buttons["お気に入りに追加"].tap()
        XCTAssertTrue(waitUntilUI(timeout: 10) { writes.exists && writes.label != before })
        let keys = app.staticTexts["fixtureFavoriteKeys"]
        XCTAssertTrue(waitUntilUI(timeout: 10) { keys.exists && keys.label == expected })
    }
}
