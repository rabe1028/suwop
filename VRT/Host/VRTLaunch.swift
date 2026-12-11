import Foundation

/// UI tests replace a running host's fixture by opening `suwop-vrt://launch?nonce=…&argument=…`
/// instead of relaunching it, which costs several seconds of automation-session setup.
@MainActor enum VRTLaunch {
    static let scheme = "suwop-vrt"
    static let markerIdentifier = "vrtLaunchNonce"
    private(set) static var arguments = CommandLine.arguments
    private(set) static var nonce = "initial"

    static func replace(from url: URL) -> Bool {
        guard url.scheme == scheme, url.host() == "launch",
              let items = URLComponents(url: url, resolvingAgainstBaseURL: false)?.queryItems,
              let nonce = items.first(where: { $0.name == "nonce" })?.value
        else { return false }
        arguments = [CommandLine.arguments[0]] + items.filter { $0.name == "argument" }.compactMap(\.value)
        self.nonce = nonce
        return true
    }

    static func value(after flag: String) -> String? {
        guard let index = arguments.firstIndex(of: flag), arguments.indices.contains(index + 1) else { return nil }
        return arguments[index + 1]
    }
}
