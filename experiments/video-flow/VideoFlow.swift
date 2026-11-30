extension ImmichVisibilityUITests {
    @MainActor func testFlow() {
        continueAfterFailure = false
        var app = XCUIApplication()
        for (action, state) in videoFlow {
            XCTContext.runActivity(named: "flow." + state) { _ in
                switch action {
                case .launchGallery:
                    app = launch(video: true, largeText: true)
                    let kind = app.staticTexts["visibilityFixtureKind"]
                    guard kind.waitForExistence(timeout: 60) else {
                        XCTFail("Generated gallery fixture did not finish startup: \(app.debugDescription)")
                        return
                    }
                    XCTAssertEqual(kind.label, "kind=VIDEO")
                    XCTAssertTrue(
                        app.buttons["photo-\(sourceID)"].waitForExistence(timeout: 15),
                        "Expected the selected video in the initialized gallery: \(app.debugDescription)"
                    )
                case .openVideo:
                    app.buttons["photo-\(sourceID)"].tap()
                    XCTAssertTrue(app.buttons["写真を編集"].waitForExistence(timeout: 10))
                case .openMenu:
                    app.buttons["写真を編集"].tap()
                    _ = revealVerificationEntry(in: app)
                case .requestVerification:
                    app.buttons["lockDisplayedImmichPhoto"].tap()
                    XCTAssertTrue(app.textFields["immichLockedEmail"].waitForExistence(timeout: 10))
                case .authenticate:
                    authenticate(app)
                    XCTAssertTrue(app.buttons["cancelImmichVisibility"].waitForExistence(timeout: 10))
                    XCTAssertEqual(app.staticTexts["immichVisibilityConfirmationTitle"].label, "ロックへ変更しますか？")
                case .cancelChange:
                    app.buttons["cancelImmichVisibility"].tap()
                    XCTAssertTrue(app.buttons["cancelImmichVisibility"].waitForNonExistence(timeout: 10))
                    XCTAssertTrue(app.buttons["closeImmichLocked"].exists)
                case .closeSheet:
                    app.buttons["closeImmichLocked"].tap()
                    XCTAssertTrue(app.buttons["写真を閉じる"].waitForExistence(timeout: 10))
                case .closeViewer:
                    app.buttons["写真を閉じる"].tap()
                    XCTAssertTrue(app.buttons["photo-\(sourceID)"].waitForExistence(timeout: 10))
                case .verifyCounters:
                    expect("writes=0", element: app.staticTexts["visibilityFixtureWrites"])
                    expect("attempts=0", element: app.staticTexts["visibilityFixtureAttempts"])
                    expect("kind=VIDEO", element: app.staticTexts["visibilityFixtureKind"])
                }
                if action != .verifyCounters && action != .openMenu {
                    attachWriteMenu(app, name: "flow-" + state)
                }
            }
        }
    }
}
