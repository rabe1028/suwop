import XCTest

final class MetadataParityUITests: XCTestCase {
    @MainActor func testDescriptionLocalUndoAndRestart() {
        let app = XCUIApplication()
        app.launch(fixture: ["--metadata-parity-fixture"])
        guard ready(app) else { return }
        let save = app.buttons["saveMetadata"]
        XCTAssertTrue(waitForElement(save, timeout: 5))
        guard selectField("説明", app) else { return }
        let scope = app.staticTexts["metadataDescriptionScope"]
        guard reveal(scope, app) else { return }
        XCTAssertTrue(scope.label.contains("同期しません"))
        let description = app.textViews["metadataDescription"]
        guard reveal(description, app, towardTop: true) else { return }
        description.tap()
        description.typeText("generated caption")
        guard dismissKeyboard(app) else { return }
        guard reveal(scope, app) else { return }
        XCTAssertTrue(scope.label.contains("同期しません"))
        XCTAssertTrue(save.isHittable)
        save.tap()
        let persisted = app.staticTexts["metadataPersistedDescription"]
        XCTAssertTrue(waitForElement(persisted, timeout: 10))
        XCTAssertTrue(waitUntilUI(timeout: 10) { persisted.exists && persisted.label == "saved=generated caption" })
        XCTAssertEqual(app.staticTexts["metadataNativeWrites"].label, "nativeWrites=0")
        app.buttons["restartMetadataFixture"].tap()
        guard ready(app) else { return }
        XCTAssertTrue(waitForElement(save, timeout: 5))
        XCTAssertTrue(waitUntilUI(timeout: 10) { persisted.exists && persisted.label == "saved=generated caption" })
        let undo = app.buttons["undoMetadata"].firstMatch
        guard reveal(undo, app) else { return }
        capture(app, name: "metadata-description-history")
        undo.tap()
        guard waitUntilUI(timeout: 10, condition: { persisted.exists && persisted.label == "restored=" }) else {
            XCTFail("Missing verified undo: \(app.debugDescription)")
            return
        }
        XCTAssertEqual(app.staticTexts["metadataNativeWrites"].label, "nativeWrites=0")
    }

    @MainActor func testDSTGapIsRefusedAndGeneratedPlaceCanBeSaved() {
        let app = XCUIApplication()
        app.launch(fixture: ["--metadata-parity-fixture", "--large-text"])
        guard ready(app) else { return }
        let save = app.buttons["saveMetadata"]
        XCTAssertTrue(waitForElement(save, timeout: 5))
        guard selectField("日時", app) else { return }
        guard replace(app.textFields["metadataDate"], with: "2024-03-10T02:30:00", app) else { return }
        guard dismissKeyboard(app) else { return }
        guard replace(app.textFields["metadataTimeZone"], with: "America/New_York", app) else { return }
        guard dismissKeyboard(app) else { return }
        XCTAssertTrue(save.isHittable)
        save.tap()
        let unavailable = app.staticTexts.matching(NSPredicate(format: "label CONTAINS %@", "存在しない現地日時")).firstMatch
        guard reveal(unavailable, app) else { return }
        XCTAssertEqual(app.staticTexts["metadataNativeWrites"].label, "nativeWrites=0")
        guard selectField("位置情報", app, towardTop: true) else { return }
        guard chooseGeneratedPlace(app) else { return }
        guard verifySelectedCoordinates(app) else { return }
        capture(app, name: "metadata-selected-place-AX3")
        XCTAssertTrue(save.isHittable)
        save.tap()
        let writes = app.staticTexts["metadataNativeWrites"]
        XCTAssertTrue(waitUntilUI(timeout: 10) { writes.exists && writes.label == "nativeWrites=1" })
    }

    @MainActor private func capture(_ app: XCUIApplication, name: String) {
        let attachment = XCTAttachment(screenshot: app.screenshot())
        attachment.name = name
        attachment.lifetime = .keepAlways
        add(attachment)
    }

    @MainActor private func verifySelectedCoordinates(_ app: XCUIApplication) -> Bool {
        let latitude = app.textFields["metadataLatitude"]
        let longitude = app.textFields["metadataLongitude"]
        guard reveal(latitude, app) else { return false }
        XCTAssertEqual(latitude.value as? String, "35.6812")
        guard reveal(longitude, app) else { return false }
        XCTAssertEqual(longitude.value as? String, "139.7671")
        return true
    }

    @MainActor private func chooseGeneratedPlace(_ app: XCUIApplication) -> Bool {
        let choosePlace = app.buttons["metadataChoosePlace"]
        guard reveal(choosePlace, app) else { return false }
        choosePlace.tap()
        let query = app.textFields["metadataPlaceQuery"]
        XCTAssertTrue(waitForElement(query, timeout: 5))
        query.tap()
        query.typeText("generated place")
        let search = app.buttons["metadataPlaceSearch"]
        XCTAssertTrue(waitForElement(search, timeout: 5))
        XCTAssertTrue(search.isHittable)
        search.tap()
        let place = app.buttons["生成した場所"]
        XCTAssertTrue(waitForElement(place, timeout: 5))
        place.tap()
        let usePlace = app.buttons["metadataUsePlace"]
        XCTAssertTrue(waitForElement(usePlace, timeout: 5))
        XCTAssertTrue(usePlace.isEnabled)
        usePlace.tap()
        XCTAssertTrue(query.waitUntilAbsent(timeout: 5))
        return true
    }

    @MainActor private func ready(_ app: XCUIApplication) -> Bool {
        let ready = app.staticTexts["metadataFixtureReady"]
        guard waitForElement(ready, timeout: 20) else {
            let failure = app.staticTexts["metadataFixtureFailure"]
            XCTFail("Metadata Core initialization failed: \(failure.exists ? failure.label : app.debugDescription)")
            return false
        }
        return true
    }

    @MainActor private func replace(_ field: XCUIElement, with text: String, _ app: XCUIApplication) -> Bool {
        let focused = NSPredicate(format: "hasKeyboardFocus == true")
        for _ in 0 ..< 2 {
            guard reveal(field, app) else { return false }
            if !focused.evaluate(with: field) {
                field.tap()
                guard waitUntil(focused, on: field, timeout: 5) else {
                    XCTFail("Metadata field did not acquire keyboard focus: \(field.identifier)")
                    return false
                }
            }
            // Retry just the local edit if the simulator missed Select All while the keyboard settled.
            app.typeKey("a", modifierFlags: .command)
            app.typeText(text)
            if field.value as? String == text {
                return true
            }
        }
        XCTAssertEqual(field.value as? String, text)
        return false
    }

    @MainActor private func selectField(_ title: String, _ app: XCUIApplication, towardTop: Bool = false) -> Bool {
        let field = app.segmentedControls["metadataField"].buttons[title]
        // Retry the same segment selection if the Form consumes the first touch while settling.
        for timeout: TimeInterval in [2, 5] {
            guard reveal(field, app, towardTop: towardTop) else { return false }
            guard field.waitUntilReady(timeout: 5) else {
                XCTFail("Metadata field is not ready for selection: \(title)")
                return false
            }
            if field.isSelected {
                return true
            }
            field.tap()
            if waitUntilUI(timeout: timeout, condition: { field.exists && field.isSelected }) {
                return true
            }
        }
        capture(app, name: "metadata-field-selection-stalled")
        XCTFail("Metadata field selection did not settle: \(title)")
        return false
    }

    @MainActor private func reveal(_ element: XCUIElement, _ app: XCUIApplication, towardTop: Bool = false) -> Bool {
        // AX captures identify the SwiftUI Form as this collection view. Scroll
        // its gutter rather than the whole fixture or the nested TextEditor.
        let form = app.collectionViews.firstMatch
        guard waitForElement(form, timeout: 5) else { XCTFail("Metadata Form is missing")
            return false
        }
        for _ in 0 ..< 10 {
            let viewport = formViewport(form, app)
            guard !viewport.isEmpty else { XCTFail("Metadata Form has no visible viewport")
                return false
            }
            let target = realizedFrame(element)
            if !target.isEmpty, viewport.contains(target), element.isHittable {
                return true
            }
            // isHittable can be true for a cell scrolled beneath the translucent
            // navigation bar. Position the entire target below the bar first.
            let downward = target.isEmpty ? towardTop : target.minY < viewport.minY
            let hidden = downward ? viewport.minY - target.minY : target.maxY - viewport.maxY
            let distance = target.isEmpty ? viewport.height / 2 : min(viewport.height / 2, max(52, hidden + 24))
            let y = downward ? viewport.minY + 24 : viewport.maxY - 24
            // Stay clear of the scroll indicator at the trailing edge.
            let origin = form.coordinate(withNormalizedOffset: .zero)
            let startY = y - form.frame.minY
            let start = origin.withOffset(CGVector(dx: 8, dy: startY))
            let end = origin.withOffset(CGVector(dx: 8, dy: downward ? startY + distance : startY - distance))
            start.press(forDuration: 0.1, thenDragTo: end, withVelocity: .slow, thenHoldForDuration: 0.2)
            if element.waitUntilPresent(timeout: 0.3) {
                let settled = realizedFrame(element)
                if !settled.isEmpty, formViewport(form, app).contains(settled), element.isHittable {
                    return true
                }
            }
        }
        XCTFail("Metadata Form did not reveal \(element): \(app.debugDescription)")
        return false
    }

    /// A Form can recycle a row between the existence check and frame lookup
    /// during a keyboard transition. A failed snapshot means we need to scroll.
    @MainActor private func realizedFrame(_ element: XCUIElement) -> CGRect {
        guard element.exists else { return .zero }
        return (try? element.snapshot().frame) ?? .zero
    }

    @MainActor private func formViewport(_ form: XCUIElement, _ app: XCUIApplication) -> CGRect {
        let frame = form.frame.intersection(app.frame)
        let bars = app.navigationBars.allElementsBoundByIndex.map(\.frame).filter { $0.intersects(frame) }
        let top = max(frame.minY, bars.map(\.maxY).max() ?? frame.minY)
        let keyboard = realizedFrame(app.keyboards.firstMatch)
        let bottom = !keyboard.isEmpty && keyboard.intersects(frame) ? keyboard.minY : frame.maxY
        guard bottom > top else { return .zero }
        return CGRect(x: frame.minX, y: top, width: frame.width, height: bottom - top).insetBy(dx: 12, dy: 12)
    }

    @MainActor private func waitForElement(_ element: XCUIElement, timeout: TimeInterval) -> Bool {
        element.exists || element.waitUntilPresent(timeout: timeout)
    }

    @MainActor private func dismissKeyboard(_ app: XCUIApplication) -> Bool {
        // A hardware keyboard can leave an offscreen keyboard in the AX tree.
        let keyboard = app.keyboards.firstMatch
        guard keyboard.exists else { return true }
        let form = app.collectionViews.firstMatch
        guard waitForElement(form, timeout: 5) else { XCTFail("Metadata Form is missing")
            return false
        }
        let start = form.coordinate(withNormalizedOffset: CGVector(dx: 0.02, dy: 0.4))
        let end = form.coordinate(withNormalizedOffset: CGVector(dx: 0.02, dy: 0.65))
        start.press(forDuration: 0.1, thenDragTo: end, withVelocity: .slow, thenHoldForDuration: 0.2)
        guard waitUntilUI(timeout: 5, condition: {
            let frame = self.realizedFrame(keyboard)
            return frame.isEmpty || !frame.intersects(app.frame)
        }) else {
            XCTFail("Metadata keyboard remained after Form dismissal gesture: \(app.debugDescription)")
            return false
        }
        return true
    }
}
