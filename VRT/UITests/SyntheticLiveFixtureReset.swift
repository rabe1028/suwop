import XCTest

enum SyntheticLiveFixtureReset {
    @MainActor static func reopen(_ app: XCUIApplication) -> Bool {
        let reset = app.buttons["resetSyntheticLiveFixture"]
        guard reset.waitUntilReady(timeout: 10) else {
            XCTFail("The completed synthetic fixture must be resettable without relaunching")
            return false
        }
        reset.tap()
        return true
    }
}
