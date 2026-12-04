import XCTest

@MainActor enum PrivateMediaInitialAuth {
    static let launchArgument = "--prefill-private-media-auth-fixture"

    static func requireLocked(_ app: XCUIApplication) -> Bool {
        let form = app.collectionViews["immichLockedAuthenticationForm"]
        let content = app.collectionViews["immichLockedContentList"]
        guard form.waitUntilPresent(timeout: 15), !content.exists, !app.images["immichLockedRaster"].exists else {
            XCTFail("The actual authentication form must precede disclosure of protected content")
            return false
        }
        return true
    }

    static func requireRequests(_ count: Int, in element: XCUIElement) -> Bool {
        let expected = ["authLogins=\(count)", "authPINs=\(count)"]
        let observed = waitUntilUI(timeout: 10) {
            guard let value = element.value as? String else { return false }
            let fields = value.split(separator: ";")
            return expected.allSatisfy { fields.contains(Substring($0)) }
        }
        XCTAssertTrue(observed, "The fixture server must observe exactly \(count) login and PIN submissions")
        return observed
    }
}
