import Foundation
import XCTest

@MainActor struct PhotoAuthorizationSettingsUI {
    enum Access: String {
        case denied
        case authorized

        var labels: [String] {
            switch self {
            case .denied: ["None", "なし", "許可しない"]
            case .authorized: ["Full Access", "フルアクセス", "すべての写真"]
            }
        }
    }

    let bundleID: String
    let fixtureName: String
    let attachPicker: @MainActor (String, XCUIApplication) -> Void

    func select(_ access: Access, in settings: XCUIApplication) throws {
        try tapSettingsRow(settings, labels: access.labels, title: "Photos Settings: \(access.rawValue)")
        if access == .authorized {
            try confirmFullSettingsRegrant()
        }
    }

    func openFixturePhotosSettings(_ settings: XCUIApplication, app: XCUIApplication) throws {
        let fixtureHeader = settings.navigationBars.matching(settingsLabels([fixtureName])).firstMatch
        let photos = ["Photos", "写真"]
        let photosHeader = settings.navigationBars.matching(settingsLabels(photos)).firstMatch
        let backToFixture = photosHeader.buttons.matching(
            NSPredicate(format: "identifier == %@ AND label == %@", "BackButton", fixtureName)
        ).firstMatch
        app.buttons["Open App Settings"].tap()
        if !fixtureHeader.waitForExistence(timeout: 8) {
            if backToFixture.exists {
                attachPicker("Settings reopened the fixture’s Photos page", settings)
                return
            }
            attachPicker("Settings opened at root", settings)
            try openFixtureFromAppsList(settings, fixtureHeader: fixtureHeader)
        }
        guard fixtureHeader.exists else {
            throw PhotoAuthorizationFailure("Could not establish that Settings belongs to the test fixture app.")
        }
        attachPicker("Settings for \(fixtureName)", settings)
        try tapSettingsRow(settings, labels: photos, title: "Fixture Photos Settings")
        guard backToFixture.waitForExistence(timeout: 5) else {
            attachPicker("Fixture Photos Settings screen missing", settings)
            throw PhotoAuthorizationFailure("Could not establish the fixture app’s Photos Settings screen.")
        }
    }

    /// iOS 27 opens the Settings root for the app link and fills its Apps list some time after it appears.
    private func openFixtureFromAppsList(_ settings: XCUIApplication, fixtureHeader: XCUIElement) throws {
        let appsLabels = ["Apps", "アプリ"]
        let appsHeader = settings.navigationBars.matching(settingsLabels(appsLabels)).firstMatch
        // iOS 27.2 presents an app as a button, alongside the XCTest runner.
        // Match the exact bundle before opening this fixture’s permissions.
        let fixtureRow = settings.buttons.matching(identifier: bundleID).firstMatch
        for attempt in 1 ... 3 {
            if !appsHeader.exists {
                try tapSettingsRow(settings, labels: appsLabels, title: "Settings Apps row", maximumSwipes: 6)
            }
            guard appsHeader.waitForExistence(timeout: 5) else { continue }
            for _ in 0 ... 8 {
                if fixtureRow.waitForExistence(timeout: 2), fixtureRow.isHittable {
                    break
                }
                settings.swipeUp()
            }
            if fixtureRow.exists, fixtureRow.isHittable {
                fixtureRow.tap()
                if fixtureHeader.waitForExistence(timeout: 5) {
                    return
                }
            }
            attachPicker("Settings Apps list attempt \(attempt) without the fixture", settings)
            settings.navigationBars.buttons.matching(identifier: "BackButton").firstMatch.tap()
        }
    }

    /// iOS 27 nests each staged-alert action inside a second button with the same label and frame.
    private func distinctFrames(_ query: XCUIElementQuery) -> Int {
        Set(query.allElementsBoundByIndex.map { "\($0.frame)" }).count
    }

    private func settingsLabels(_ labels: [String]) -> NSPredicate {
        NSPredicate(format: "label IN %@ OR identifier IN %@", labels, labels)
    }

    private func tapSettingsRow(
        _ settings: XCUIApplication, labels: [String], title: String, maximumSwipes: Int = 0
    ) throws {
        let predicate = settingsLabels(labels)
        for attempt in 0 ... maximumSwipes {
            for query in [settings.buttons, settings.cells, settings.staticTexts] {
                let match = query.matching(predicate)
                if maximumSwipes == 0, !match.firstMatch.waitForExistence(timeout: 2) {
                    continue
                }
                let row = match.allElementsBoundByIndex.filter(\.isHittable)
                if row.count == 1, let element = row.first {
                    element.tap()
                    return
                }
            }
            if attempt < maximumSwipes {
                settings.swipeUp()
            }
        }
        attachPicker(title, settings)
        throw PhotoAuthorizationFailure("Could not identify a unique Settings row for \(labels).")
    }

    private func confirmFullSettingsRegrant() throws {
        let springboard = XCUIApplication(bundleIdentifier: "com.apple.springboard")
        let title = NSPredicate(
            format: "label CONTAINS %@ AND (label CONTAINS %@ OR " +
                "(label CONTAINS[c] %@ AND label CONTAINS[c] %@))",
            fixtureName,
            "写真ライブラリへのフルアクセスを許可しますか",
            "full access",
            "photo library"
        )
        let alerts = springboard.alerts.matching(title)
        let alert = alerts.firstMatch
        guard alert.waitForExistence(timeout: 6), alerts.count == 1 else {
            attachPicker("Unexpected Settings Full regrant prompt", springboard)
            throw PhotoAuthorizationFailure("Expected a single Full-access confirmation for the fixture app.")
        }
        let approvals = alert.buttons.matching(settingsLabels(["Allow Full Access", "フルアクセスを許可"]))
        let cancel = alert.buttons.matching(settingsLabels(["Cancel", "キャンセル"]))
        attachPicker("System Full regrant confirmation for \(fixtureName)", springboard)
        guard distinctFrames(approvals) == 1, approvals.firstMatch.isHittable, distinctFrames(cancel) == 1 else {
            throw PhotoAuthorizationFailure("The fixture’s Full-access confirmation has unexpected actions.")
        }
        approvals.firstMatch.tap()
        XCTAssertTrue(alert.waitForNonExistence(timeout: 5))
    }
}
