import XCTest

extension XCUIApplication {
    /// Starts a fixture in the host an earlier test left in the foreground. The host rebuilds
    /// its whole view tree for the new arguments; a relaunch would spend seconds on a new
    /// automation session. Falls back to a real launch when the host cannot be reused.
    @MainActor func launch(fixture arguments: [String]) {
        launchArguments = arguments
        let nonce = UUID().uuidString
        var components = URLComponents()
        components.scheme = "suwop-vrt"
        components.host = "launch"
        components.queryItems = [URLQueryItem(name: "nonce", value: nonce)]
            + arguments.map { URLQueryItem(name: "argument", value: $0) }
        guard state == .runningForeground, let url = components.url else { return launch() }
        XCUIDevice.shared.system.open(url)
        activate()
        let marker = staticTexts.matching(identifier: "vrtLaunchNonce")
            .matching(NSPredicate(format: "label == %@", nonce)).firstMatch
        if !marker.waitUntilPresent(timeout: 5) {
            launch()
        }
    }
}
