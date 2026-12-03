import XCTest

final class ImmichVisibilityUITests: XCTestCase {
    let sourceID = "33333333-3333-4333-8333-333333333333"

    @MainActor func testGalleryDisplayedSourceLockThenExplicitArchiveNeverRestoresAlbums() {
        let app = launch()
        startLockFromViewer(app)
        authenticate(app)
        confirm(app, destination: "ロック", lock: true)
        guard returnFromLockedViewerToGallery(app) else { return }
        expect("attempts=1", element: app.staticTexts["visibilityFixtureAttempts"])
        expect("source=locked", element: app.staticTexts["visibilityFixtureSource"])
        XCTAssertFalse(app.buttons["photo-\(sourceID)"].exists)
        openHistory(app)
        authenticate(app)
        let archive = app.buttons["showImmichArchive-\(sourceID)"]
        XCTAssertTrue(archive.waitUntilPresent(timeout: 10))
        archive.tap()
        confirm(app, destination: "アーカイブ", lock: false)
        XCTAssertTrue(app.staticTexts["最後に確認した表示先: アーカイブ"].waitUntilPresent(timeout: 10))
        app.buttons["closeImmichLocked"].tap()
        expect("attempts=2", element: app.staticTexts["visibilityFixtureAttempts"])
        expect("source=archive", element: app.staticTexts["visibilityFixtureSource"])
        app.terminate()
    }

    @MainActor func testTimelineDestinationDoesNotInvokeTheAdjacentArchiveAction() {
        // Start with the selected image already locked. Other cases cover entering the lock and persisting it.
        let app = launch(initiallyLocked: true)
        expect("source=locked", element: app.staticTexts["visibilityFixtureSource"])
        expect("attempts=0", element: app.staticTexts["visibilityFixtureAttempts"])
        openHistory(app)
        authenticate(app)
        let timeline = app.buttons["showImmichTimeline-\(sourceID)"]
        XCTAssertTrue(timeline.waitUntilPresent(timeout: 10))
        XCTAssertTrue(app.buttons["showImmichArchive-\(sourceID)"].exists)
        timeline.tap()
        confirm(app, destination: "タイムライン", lock: false)
        XCTAssertTrue(app.staticTexts["最後に確認した表示先: タイムライン"].waitUntilPresent(timeout: 10))
        app.buttons["closeImmichLocked"].tap()
        expect("attempts=1", element: app.staticTexts["visibilityFixtureAttempts"])
        expect("source=timeline", element: app.staticTexts["visibilityFixtureSource"])
        XCTAssertFalse(app.buttons["confirmImmichVisibility"].exists)
        app.terminate()
    }

    @MainActor func returnFromLockedViewerToGallery(_ app: XCUIApplication, video: Bool = false) -> Bool {
        let entry = app.buttons[(video ? "immichLockedPlay-" : "immichLockedPreview-") + sourceID]
        let refresh = app.buttons["refreshImmichLocked"]
        guard waitUntilUI(timeout: 10, condition: { entry.exists && refresh.exists && refresh.isEnabled }) else {
            XCTFail("The lock must publish the selected original in the active locked-photo list")
            return false
        }
        let sheetClose = app.buttons["closeImmichLocked"]
        sheetClose.tap()
        guard sheetClose.waitUntilAbsent(timeout: 10) else {
            XCTFail("The lock sheet must dismiss before closing the viewer")
            return false
        }
        let viewerClose = app.buttons["写真を閉じる"]
        let options = app.buttons["galleryOptions"]
        let readyToClose = { viewerClose.exists && viewerClose.isEnabled && viewerClose.isHittable }
        let galleryReady = { !viewerClose.exists && options.exists && options.isEnabled && options.isHittable }
        guard waitUntilUI(timeout: 10, condition: { readyToClose() || galleryReady() }) else {
            XCTFail("Expected the viewer or gallery after the lock sheet dismissed")
            return false
        }
        if readyToClose() {
            viewerClose.tap()
            if !waitUntilUI(timeout: 3, condition: galleryReady) {
                // The lock sheet's dismissal can absorb the first close tap.
                // Only retry the viewer close while that same control is still ready.
                if !sheetClose.exists, readyToClose() {
                    viewerClose.tap()
                }
                guard waitUntilUI(timeout: 7, condition: galleryReady) else {
                    attachWriteMenu(app, name: "locked-viewer-did-not-return-to-gallery")
                    XCTFail("The viewer must dismiss before opening the gallery menu")
                    return false
                }
            }
        } else if !galleryReady() {
            XCTFail("The viewer or gallery stopped being ready after the lock sheet dismissed")
            return false
        }
        let writes = app.staticTexts["visibilityFixtureWrites"]
        let source = app.staticTexts["visibilityFixtureSource"]
        let persisted = waitUntilUI(timeout: 10) {
            writes.exists && writes.label == "writes=2" && source.exists && source.label == "source=locked"
        }
        XCTAssertTrue(persisted, "The lock must update the server and persist its outcome")
        return persisted
    }

    @MainActor func testNativeConfirmationCancelLeavesOriginalAndHasNoDurableIntent() {
        let app = launch()
        startLockFromViewer(app)
        authenticate(app)
        let action = app.buttons["confirmImmichVisibility"]
        XCTAssertTrue(action.waitUntilPresent(timeout: 10))
        XCTAssertTrue(app.staticTexts["immichVisibilityDisclosure"].label.contains("すべてのアルバム"))
        let cancel = app.buttons["cancelImmichVisibility"]
        guard cancel.waitUntilReady(timeout: 10) else {
            XCTFail("The native cancel action did not become enabled and hittable")
            return
        }
        cancel.tap()
        XCTAssertTrue(cancel.waitUntilAbsent(timeout: 10))
        app.buttons["closeImmichLocked"].tap()
        app.buttons["写真を閉じる"].tap()
        expect("writes=0", element: app.staticTexts["visibilityFixtureWrites"])
        expect("attempts=0", element: app.staticTexts["visibilityFixtureAttempts"])
        XCTAssertTrue(app.buttons["photo-\(sourceID)"].waitUntilPresent(timeout: 10))
        app.terminate()
    }

    @MainActor func testLostResponseHistoryIsInspectOnlyAndBackgroundHidesVisiblePrivateRaster() {
        let app = launch(lost: true)
        startLockFromViewer(app)
        authenticate(app)
        confirm(app, destination: "ロック", lock: true)
        XCTAssertTrue(app.staticTexts["変更結果を確認できません。再実行せず、現在の状態を確認してください。"]
            .waitUntilPresent(timeout: 10))
        let inspect = app.buttons.matching(NSPredicate(format: "identifier BEGINSWITH %@", "inspectImmichVisibility-"))
            .firstMatch
        XCTAssertTrue(inspect.exists)
        XCTAssertFalse(app.buttons["immichLockedPreview-\(sourceID)"].exists)
        let refresh = app.buttons["refreshImmichLocked"]
        XCTAssertTrue(refresh.exists)
        refresh.tap()
        let ready = XCTNSPredicateExpectation(predicate: NSPredicate(format: "isEnabled == true"), object: refresh)
        XCTAssertEqual(XCTWaiter.wait(for: [ready], timeout: 10), .completed)
        XCTAssertFalse(
            app.buttons["immichLockedPreview-\(sourceID)"].exists,
            "Refresh cannot resolve an Unknown journal"
        )
        inspect.tap()
        XCTAssertTrue(app.staticTexts["最後に確認した表示先: ロック"].waitUntilPresent(timeout: 10))
        let preview = app.buttons["immichLockedPreview-\(sourceID)"]
        XCTAssertTrue(preview.waitUntilPresent(timeout: 10))
        preview.tap()
        XCTAssertTrue(app.images["immichLockedRaster"].waitUntilPresent(timeout: 10))
        XCTAssertFalse(app.buttons["再実行"].exists)
        XCUIDevice.shared.press(.home)
        app.activate()
        XCTAssertTrue(app.buttons["openImmichLocked"].waitUntilPresent(timeout: 10))
        XCTAssertFalse(inspect.exists)
        XCTAssertFalse(app.images["immichLockedRaster"].exists)
        XCTAssertFalse(app.staticTexts["VISIBLE-IMMICH.JPG"].exists)
        app.buttons["closeImmichLocked"].tap()
        if app.buttons["写真を閉じる"].exists {
            app.buttons["写真を閉じる"].tap()
        }
        expect("attempts=1", element: app.staticTexts["visibilityFixtureAttempts"])
        app.terminate()
    }

    @MainActor func testLiveSourceHasVisibleUnsupportedReasonAndCannotOpenMutation() {
        let app = launch(live: true)
        let photo = app.buttons["photo-\(sourceID)"]
        XCTAssertTrue(photo.waitUntilPresent(timeout: 10))
        photo.tap()
        app.buttons["写真を編集"].tap()
        let lock = app.buttons["lockDisplayedImmichPhoto"]
        XCTAssertTrue(lock.exists)
        XCTAssertFalse(lock.isEnabled)
        // SwiftUI Menu AX explanations are native menu elements, not necessarily StaticText.
        let reasons = app.descendants(matching: .any).matching(NSPredicate(
            format: "label == %@", "Live Photo の写真だけの表示先は変更できません。写真と付随動画は組で確認する必要があります。"
        ))
        let visibleReason = NSPredicate { _, _ in
            reasons.allElementsBoundByIndex.contains {
                $0.exists && !$0.frame.isEmpty && app.frame.intersects($0.frame)
            }
        }
        let ready = XCTNSPredicateExpectation(predicate: visibleReason, object: nil)
        guard XCTWaiter.wait(for: [ready], timeout: 5) == .completed,
              let reason = reasons.allElementsBoundByIndex.first(where: {
                  $0.exists && !$0.frame.isEmpty && app.frame.intersects($0.frame)
              })
        else {
            let attachment = XCTAttachment(screenshot: app.screenshot())
            attachment.name = "Live-explanation-no-visible-AX-element"
            attachment.lifetime = .keepAlways
            add(attachment)
            XCTFail("The exact explanation must have a visible nonempty frame: " + app.debugDescription)
            app.terminate()
            return
        }
        XCTAssertTrue(reason.exists)
        XCTAssertFalse(reason.frame.isEmpty)
        XCTAssertTrue(app.frame.intersects(reason.frame))
        XCTAssertFalse(app.buttons["confirmImmichVisibility"].exists)
        app.terminate()
    }

    @MainActor func testActualAX3NativeDisclosureAndBothActionsRemainReachable() {
        // Seed the first sheet to exercise Cancel without repeating viewer navigation and PIN entry.
        let app = launch(largeText: true, startAtLockConfirmation: true)
        let action = app.buttons["confirmImmichVisibility"]
        let cancel = app.buttons["cancelImmichVisibility"]
        guard cancel.waitUntilReady(timeout: 10) else {
            XCTFail("The seeded AX3 cancellation action did not become hittable")
            return
        }
        assertReachable(cancel, in: app)
        cancel.tap()
        XCTAssertTrue(action.waitUntilAbsent(timeout: 10))
        let close = app.buttons["closeImmichLocked"]
        close.tap()
        XCTAssertTrue(close.waitUntilAbsent(timeout: 10))
        expect("writes=0", element: app.staticTexts["visibilityFixtureWrites"])
        expect("attempts=0", element: app.staticTexts["visibilityFixtureAttempts"])
        expect("source=timeline", element: app.staticTexts["visibilityFixtureSource"])

        startLockFromViewer(app)
        authenticate(app)
        guard action.waitUntilPresent(timeout: 10) else {
            XCTFail("Viewer authentication did not present the AX3 confirmation")
            return
        }
        assertAX3Disclosure(in: app, action: action, cancel: cancel)
        guard action.waitUntilReady(timeout: 10) else {
            XCTFail("The AX3 confirmation action did not become enabled and hittable")
            return
        }
        action.tap()
        XCTAssertTrue(action.waitUntilAbsent(timeout: 10))
        guard returnFromLockedViewerToGallery(app) else { return }
        expect("attempts=1", element: app.staticTexts["visibilityFixtureAttempts"])
        expect("source=locked", element: app.staticTexts["visibilityFixtureSource"])
        app.terminate()
    }

    @MainActor func testInteractiveConfirmationDismissalDoesNotCreateIntentOrMutation() {
        let app = launch()
        startLockFromViewer(app)
        authenticate(app)
        let action = app.buttons["confirmImmichVisibility"]
        XCTAssertTrue(action.waitUntilReady(timeout: 10))
        let title = app.staticTexts["immichVisibilityConfirmationTitle"]
        let start = title.coordinate(withNormalizedOffset: CGVector(dx: 0.5, dy: 0.5))
        let bottom = app.coordinate(withNormalizedOffset: CGVector(dx: 0.5, dy: 0.9))
        start.press(forDuration: 0.1, thenDragTo: bottom)
        XCTAssertTrue(action.waitUntilAbsent(timeout: 10))
        app.buttons["closeImmichLocked"].tap()
        app.buttons["写真を閉じる"].tap()
        expect("writes=0", element: app.staticTexts["visibilityFixtureWrites"])
        expect("attempts=0", element: app.staticTexts["visibilityFixtureAttempts"])
        XCTAssertTrue(app.buttons["photo-\(sourceID)"].waitUntilPresent(timeout: 10))
        app.terminate()
    }

    @MainActor func testBackgroundDuringConfirmationCancelsNativeSheetAndDoesNotCreateIntent() {
        let app = launch()
        startLockFromViewer(app)
        authenticate(app)
        let action = app.buttons["confirmImmichVisibility"]
        XCTAssertTrue(action.waitUntilReady(timeout: 10))
        XCUIDevice.shared.press(.home)
        app.activate()
        XCTAssertTrue(app.buttons["openImmichLocked"].waitUntilPresent(timeout: 10))
        XCTAssertFalse(action.exists)
        XCTAssertFalse(app.staticTexts["immichVisibilityDisclosure"].exists)
        app.buttons["closeImmichLocked"].tap()
        app.buttons["写真を閉じる"].tap()
        expect("writes=0", element: app.staticTexts["visibilityFixtureWrites"])
        expect("attempts=0", element: app.staticTexts["visibilityFixtureAttempts"])
        XCTAssertTrue(app.buttons["photo-\(sourceID)"].waitUntilPresent(timeout: 10))
        app.terminate()
    }

    @MainActor func assertReachable(_ element: XCUIElement, in app: XCUIApplication) {
        XCTAssertTrue(element.isHittable)
        XCTAssertGreaterThan(element.frame.width, 0)
        XCTAssertGreaterThan(element.frame.height, 0)
        XCTAssertTrue(app.frame.contains(element.frame), "Native action must remain inside the screen")
    }

    @MainActor func launch(
        lost: Bool = false,
        video: Bool = false,
        live: Bool = false,
        largeText: Bool = false,
        selectedLinked: Bool = false,
        unsupportedServer: Bool = false,
        initiallyLocked: Bool = false,
        startAtLockConfirmation: Bool = false,
        startAtLockedHistory: Bool = false
    ) -> XCUIApplication {
        let app = XCUIApplication()
        app.launchArguments = ["--immich-visibility-fixture"]
            + (lost ? ["--lost-visibility-response"] : []) + (live ? ["--unsupported-live"] : [])
            + (video ? ["--selected-video-source"] : [])
            + (selectedLinked ? ["--selected-linked-after-mutation"] : [])
            + (unsupportedServer ? ["--unsupported-write-server"] : [])
            + (initiallyLocked ? ["--initially-locked"] : [])
            + (startAtLockConfirmation ? ["--start-at-lock-confirmation"] : [])
            + (startAtLockedHistory ? ["--start-at-locked-history"] : [])
            + (largeText ? ["--large-text"] : [])
        app.launch()
        return app
    }

    @MainActor func startLockFromViewer(_ app: XCUIApplication) {
        let photo = app.buttons["photo-\(sourceID)"]
        XCTAssertTrue(photo.waitUntilPresent(timeout: 10))
        photo.tap()
        XCTAssertTrue(app.buttons["写真を編集"].waitUntilPresent(timeout: 10))
        app.buttons["写真を編集"].tap()
        revealVerificationEntry(in: app).tap()
        XCTAssertTrue(app.textFields["immichLockedEmail"].waitUntilPresent(timeout: 10))
    }

    @MainActor func openHistory(_ app: XCUIApplication) {
        guard app.openRecord("immichLockedPhotosHistory") else { return }
        XCTAssertTrue(app.textFields["immichLockedEmail"].waitUntilPresent(timeout: 10))
    }

    @MainActor func expect(_ value: String, element: XCUIElement) {
        if element.exists, element.label == value {
            return
        }
        let expected = XCTNSPredicateExpectation(predicate: NSPredicate(format: "label == %@", value), object: element)
        XCTAssertEqual(XCTWaiter.wait(for: [expected], timeout: 10), .completed)
    }
}

extension ImmichVisibilityUITests {
    @MainActor private func assertAX3Disclosure(in app: XCUIApplication, action: XCUIElement, cancel: XCUIElement) {
        let disclosure = app.staticTexts["immichVisibilityDisclosure"]
        XCTAssertTrue(disclosure.exists)
        XCTAssertTrue(disclosure.label.contains("すべてのアルバム"))
        XCTAssertTrue(disclosure.label.contains("再表示しても所属は自動で戻りません"))
        let continuing = app.staticTexts["immichVisibilityContinuingAccess"]
        XCTAssertTrue(continuing.exists)
        XCTAssertTrue(continuing.label.contains("既存の共有リンクからこの原本を表示・ダウンロードできる場合があります"))
        XCTAssertTrue(continuing.label.contains("共有リンク以外からもこの原本を閲覧できることがあります"))
        XCTAssertTrue(continuing.label.contains("関連項目の表示先は変更しません"))
        for _ in 0 ..< 4 {
            if action.isHittable, cancel.isHittable {
                break
            }
            app.swipeUp()
        }
        assertReachable(action, in: app)
        assertReachable(cancel, in: app)
        let screenshot = XCTAttachment(screenshot: app.screenshot())
        screenshot.name = "C2-AX3-actual-native-confirmation"
        screenshot.lifetime = .keepAlways
        add(screenshot)
        let copies = app.staticTexts["ほかの保存先のコピーは変更しません。"]
        let scroll = app.scrollViews.firstMatch
        XCTAssertTrue(scroll.exists)
        for _ in 0 ..< 4 {
            if copies.exists, copies.frame.maxY <= action.frame.minY - 24 {
                break
            }
            // AX frames include insets; begin in the body above the footer and its buttons.
            let origin = app.coordinate(withNormalizedOffset: .zero)
            let start = origin.withOffset(CGVector(dx: app.frame.width / 2, dy: action.frame.minY - 40))
            let end = origin.withOffset(CGVector(dx: app.frame.width / 2, dy: max(160, scroll.frame.minY + 60)))
            start.press(forDuration: 0.1, thenDragTo: end)
        }
        XCTAssertTrue(copies.exists)
        XCTAssertFalse(copies.frame.isEmpty)
        XCTAssertTrue(app.frame.contains(copies.frame))
        XCTAssertLessThanOrEqual(
            copies.frame.maxY,
            action.frame.minY - 24,
            "All other-copy text must fit above the opaque footer, not merely in the AX scroll frame"
        )
        assertReachable(action, in: app)
        assertReachable(cancel, in: app)
        let scrolled = XCTAttachment(screenshot: app.screenshot())
        scrolled.name = "C2-AX3-actual-native-confirmation-scrolled"
        scrolled.lifetime = .keepAlways
        add(scrolled)
    }

    @MainActor func testUnsupportedWriteServerDisablesOrdinaryLockBeforeAnyPIN() {
        let app = launch(unsupportedServer: true)
        let photo = app.buttons["photo-\(sourceID)"]
        XCTAssertTrue(photo.waitUntilPresent(timeout: 10))
        photo.tap()
        XCTAssertTrue(app.buttons["写真を編集"].waitUntilPresent(timeout: 10))
        app.buttons["写真を編集"].tap()
        let lock = app.buttons["lockDisplayedImmichPhoto"]
        XCTAssertTrue(lock.waitUntilPresent(timeout: 5))
        XCTAssertFalse(lock.isEnabled)
        let guidance = app.descendants(matching: .any).matching(NSPredicate(
            format: "label == %@", "このサーバーではロック写真の表示先を変更できません。閲覧や現在の状態の確認は引き続き利用できます。"
        ))
        let visible = XCTNSPredicateExpectation(predicate: NSPredicate { _, _ in
            guidance.allElementsBoundByIndex.contains {
                $0.exists && !$0.frame.isEmpty && app.frame.intersects($0.frame)
            }
        }, object: nil)
        XCTAssertEqual(XCTWaiter.wait(for: [visible], timeout: 5), .completed)
        XCTAssertFalse(app.textFields["immichLockedEmail"].exists)
        app.coordinate(withNormalizedOffset: CGVector(dx: 0.1, dy: 0.2)).tap()
        app.buttons["写真を閉じる"].tap()
        expect("logins=0", element: app.staticTexts["visibilityFixtureLogins"])
        expect("attempts=0", element: app.staticTexts["visibilityFixtureAttempts"])
        app.terminate()
    }

    @MainActor func testUnsupportedWriteServerKeepsPINReadingAndLockedPreviewAvailable() {
        exerciseUnsupportedServerReading(largeText: false)
    }

    @MainActor func testAX3UnsupportedWriteServerKeepsPreviewAndCloseReachableAfterScrolling() {
        exerciseUnsupportedServerReading(largeText: true)
    }

    @MainActor private func exerciseUnsupportedServerReading(largeText: Bool) {
        let app = launch(
            largeText: largeText, unsupportedServer: true, initiallyLocked: true, startAtLockedHistory: largeText
        )
        if !largeText {
            openHistory(app)
        }
        authenticate(app)
        let archive = app.buttons["showImmichArchive-\(sourceID)"]
        XCTAssertTrue(archive.waitUntilPresent(timeout: 10))
        XCTAssertFalse(archive.isEnabled)
        XCTAssertFalse(app.buttons["showImmichTimeline-\(sourceID)"].isEnabled)
        XCTAssertTrue(app.staticTexts["immichVisibilityWriteAvailability-\(sourceID)"].exists)
        if largeText {
            attachWriteMenu(app, name: "unsupported-write-AX3-before-scroll")
        }
        let preview = app.buttons["immichLockedPreview-\(sourceID)"]
        for _ in 0 ..< 5 {
            if preview.exists, preview.isHittable, app.frame.contains(preview.frame) {
                break
            }
            app.collectionViews.firstMatch.swipeUp()
        }
        assertReachable(preview, in: app)
        assertReachable(app.buttons["closeImmichLocked"], in: app)
        if largeText {
            attachWriteMenu(app, name: "unsupported-write-AX3-preview-action")
        }
        let enabled = XCTNSPredicateExpectation(predicate: NSPredicate(format: "enabled == true"), object: preview)
        XCTAssertEqual(XCTWaiter.wait(for: [enabled], timeout: 10), .completed)
        preview.tap()
        let raster = app.images["immichLockedRaster"]
        let visible = revealUnsupportedServerRaster(raster, in: app)
        XCTAssertTrue(visible, "The authenticated raster must be visible inside the screen")
        assertReachable(app.buttons["closeImmichLocked"], in: app)
        if largeText {
            attachWriteMenu(app, name: "unsupported-write-AX3-visible-raster")
        }
        app.buttons["closeImmichLocked"].tap()
        expect("attempts=0", element: app.staticTexts["visibilityFixtureAttempts"])
        expect("pins=1", element: app.staticTexts["visibilityFixturePINs"])
        app.terminate()
    }

    @MainActor private func revealVerificationEntry(in app: XCUIApplication) -> XCUIElement {
        let verification = app.buttons["lockDisplayedImmichPhoto"]
        revealWriteMenuItem(verification, in: app, needsHitTarget: true)
        XCTAssertEqual(verification.label, "Immich の PIN で変更可否を確認")
        XCTAssertTrue(verification.isEnabled)
        let guidance = app.descendants(matching: .any).matching(NSPredicate(
            format: "label == %@", "Immich の PIN で認証して、表示先を変更できるか確認してください。"
        )).firstMatch
        revealWriteMenuItem(guidance, in: app, needsHitTarget: false)
        XCTAssertFalse(guidance.frame.isEmpty)
        XCTAssertTrue(app.frame.contains(guidance.frame))
        if app.launchArguments.contains("--large-text") {
            attachWriteMenu(app, name: "write-contract-AX3-verification-guidance")
        }
        revealWriteMenuItem(verification, in: app, needsHitTarget: true)
        XCTAssertTrue(verification.isHittable)
        XCTAssertFalse(app.textFields["immichLockedEmail"].exists)
        XCTAssertFalse(app.buttons["confirmImmichVisibility"].exists)
        XCTAssertFalse(app.buttons["confirmImmichArchive"].exists)
        if app.launchArguments.contains("--large-text") {
            attachWriteMenu(app, name: "write-contract-AX3-verification-action")
        }
        return verification
    }

    @MainActor private func revealWriteMenuItem(
        _ element: XCUIElement, in app: XCUIApplication, needsHitTarget: Bool
    ) {
        guard let menu = app.collectionViews.allElementsBoundByIndex.last else {
            XCTFail("The native menu must expose a scrolling collection: " + app.debugDescription)
            return
        }
        let collectionFrame = menu.frame
        let clippingFrames = app.otherElements.containing(.collectionView, identifier: nil)
            .allElementsBoundByIndex.map(\.frame).filter {
                !$0.isEmpty && abs($0.minX - collectionFrame.minX) < 1 &&
                    abs($0.minY - collectionFrame.minY) < 1 && abs($0.width - collectionFrame.width) < 1
            }
        guard !clippingFrames.isEmpty else {
            XCTFail("The native menu's clipping container must be identified through public ancestry")
            return
        }
        let frame = clippingFrames.reduce(collectionFrame.intersection(app.frame)) { $0.intersection($1) }
        guard !frame.isEmpty, frame.height > 160 else {
            XCTFail("The native menu must have a usable onscreen clipping viewport")
            return
        }
        let viewport = frame.insetBy(dx: 0, dy: 12)
        let reached = WriteMenuScrollGesture.reveal(
            element, in: app, menu: menu, viewport: viewport, needsHitTarget: needsHitTarget
        )
        attachWriteMenuGeometry(
            app,
            collection: collectionFrame,
            viewport: viewport,
            target: element.exists ? element.frame : .zero,
            action: needsHitTarget
        )
        if !reached {
            attachWriteMenu(app, name: "write-contract-menu-target-not-reached")
        }
        XCTAssertTrue(reached, "The exact native menu item must be visible before label inspection or tapping")
    }

    @MainActor private func attachWriteMenuGeometry(
        _ app: XCUIApplication, collection: CGRect, viewport: CGRect, target: CGRect, action: Bool
    ) {
        guard app.launchArguments.contains("--large-text") else { return }
        let attachment = XCTAttachment(string: "collection=\(collection)\nviewport=\(viewport)\ntarget=\(target)")
        attachment.name = action ? "write-contract-AX3-action-rects" : "write-contract-AX3-guidance-rects"
        attachment.lifetime = .keepAlways
        add(attachment)
    }

    @MainActor private func attachWriteMenu(_ app: XCUIApplication, name: String) {
        let attachment = XCTAttachment(screenshot: app.screenshot())
        attachment.name = name
        attachment.lifetime = .keepAlways
        add(attachment)
    }
}

extension ImmichVisibilityUITests {
    @MainActor private func revealUnsupportedServerRaster(_ raster: XCUIElement, in app: XCUIApplication) -> Bool {
        let isVisible = {
            guard raster.exists else { return false }
            let frame = raster.frame
            return !frame.isEmpty && app.frame.contains(frame)
        }
        if isVisible() {
            return true
        }
        // The preview button can be below the raster at either text size. Give the
        // loading row time to become a visible raster before swiping at the top.
        _ = app.descendants(matching: .any)["写真を確認しています"].waitForNonExistence(timeout: 10)
        let list = app.collectionViews["immichLockedContentList"]
        for _ in 0 ..< 5 {
            if isVisible() {
                return true
            }
            guard list.exists else { break }
            list.swipeDown()
        }
        return waitUntilUI(timeout: 10, condition: isVisible)
    }

    @MainActor func confirm(_ app: XCUIApplication, destination: String, lock: Bool) {
        let action = app.buttons["confirmImmichVisibility"]
        guard action.waitUntilReady(timeout: 10) else {
            XCTFail("The native confirmation action did not become enabled and hittable")
            return
        }
        XCTAssertEqual(app.staticTexts["immichVisibilityConfirmationTitle"].label, destination + "へ変更しますか？")
        let disclosure = app.staticTexts["immichVisibilityDisclosure"]
        XCTAssertTrue(disclosure.exists)
        XCTAssertTrue(disclosure.label.contains("自動で戻りません"))
        if lock {
            XCTAssertTrue(disclosure.label.contains("すべてのアルバム"))
            XCTAssertTrue(app.staticTexts["immichVisibilityContinuingAccess"].label
                .contains("既存の共有リンクからこの原本を表示・ダウンロードできる場合があります"))
            XCTAssertTrue(app.staticTexts["immichVisibilityContinuingAccess"].label
                .contains("共有リンク以外からもこの原本を閲覧できることがあります"))
            XCTAssertTrue(app.staticTexts["immichVisibilityContinuingAccess"].label.contains("関連項目の表示先は変更しません"))
        } else {
            XCTAssertFalse(app.staticTexts["immichVisibilityContinuingAccess"].exists)
        }
        XCTAssertEqual(action.label, destination + "へ変更")
        action.tap()
        XCTAssertTrue(action.waitUntilAbsent(timeout: 10))
    }
}
